# 地址栏与搜索

> 读者：下一个会话的 AI。行为与数字来自源码；行号为 2026-12-02 的工作区。
> 范围：地址栏、URL 判定、建议流水线、bang、搜索引擎、即时答案与远程补全、`!history` / `!bookmarks`、书签导入导出。
> 不在本规格：SQLite 表与 FTS5 细节见 `data-and-privacy.md`；下载/查找/阅读视图见 `page-capabilities.md`。

## 1. 打开与提交

- `⌘L` / `⌘K` 或点击当前标签进入编辑模式：地址栏替换标签条，填入当前 URL 并全选；空白标签启动时自动进入该模式（`crates/app/src/shell.rs:286-289,339-348`、`crates/app/src/editor.rs:319-370`）。
- 占位符 `Search or enter address`；栏右侧有书签星（已收藏 `★`、未收藏 `☆`，非 http(s) 页面不显示），点击切换当前页书签（`crates/app/src/chrome.rs` 的 `Mode::Search` 分支）。
- 编辑真实网页时，页面区盖一层半透明占位层（浅色白、深色黑）；点击页面拦截并退出编辑。空白标签的新标签页不遮盖（`crates/app/src/render.rs:50-75`）。
- Enter 提交：优先打开建议列表选中项；否则按 URL 规则解析后导航（`crates/app/src/editor.rs:37-51,103`）。
- `⌘Enter`：非 URL 的输入补全为 `.com` 后提交（`crates/app/src/editor.rs:14-29`）。

## 2. URL 判定（对齐 Min `urlParser.js`）

`crates/app/src/suggestions/url.rs`：

- 保留 `view-source:` 等显式 scheme；带 scheme 的 `http(s)` 直接当 URL。
- 公共后缀（PSL crate）、`localhost`、IPv4/IPv6、带端口的主机视为 URL。
- 裸 `http://` 仅当域名在 Min 的 HTTPS 升级名单内才升级为 `https://`，其余保持；无 scheme 的域名默认 `http://`，由站点自行重定向。
- 其余（含空格、未知 TLD）作为搜索词交给当前搜索引擎；空输入得到 `about:blank`（`crates/app/src/suggestions/url.rs:21-45`）。
- `view-source:` 的内层文本沿用当前搜索引擎（设置成 Google 时，`view-source:niagara falls` 用 Google 搜索）。

## 3. 建议流水线

顺序固定、按 URL 去重、填满即停（`crates/app/src/search_suggest.rs:46-74`、`crates/app/src/suggestions/mod.rs:50-78`）：

1. 计算器
2. 历史（FTS5 前缀，bm25）
3. 书签（LIKE）
4. 常用站点（仅空查询，按 `visit_count`）
5. 已打开标签
6. 内置 bang / 自定义 bang
7. DuckDuckGo 即时答案卡片（只在 DDG 引擎下）；键盘导航时它占 index 0，其后每个结果后移一位，Enter 打开答案链接
8. 远程补全（只在本地结果 ≤3 时）
9. 搜索行

- 条数：空查询 5 条、非空查询 6 条（`crates/app/src/search_suggest.rs:55`）。
- 去重键：计算器用 `title`，其它用 `url`；空键与 `about:blank` 直接丢弃（`crates/app/src/suggestions/mod.rs:54-61`）。
- 行内图标：站点类结果（历史/书签/常用站点/已开标签）左侧 16 px 站点图标（favicon，缺失时首字母色块），搜索行 `⌕`，bang 行 `!`（`crates/app/src/search_panel.rs` 的 `suggestion_icon`）。
- 评价：历史 FTS 排序为 URL 前缀优先 → bm25 → visit_count → id；LIKE 回退为 URL 前缀 → 标题前缀 → 其它（`crates/storage/src/history.rs:46-80`）。

## 4. 计算器

- 输入长度 3–100 字符才尝试；支持 `+ - * / % ^`、括号、一元负号、`pi`/`e`，`^` 右结合（`crates/app/src/suggestions/calculator.rs:12-162`）。
- 结果保留 10 位小数后裁零；除零/非有限/尾随字符返回无结果（不弹错误行）。
- 行内左侧 `=`，右侧 `Click to copy`；点击写剪贴板后变 `Copied!`，点击不导航（`crates/app/src/search_panel.rs:145-167`）。

## 5. Bang

- 内置 7 条：`!w`、`!wiki`、`!gh`、`!npm`、`!crates`、`!yt`、`!mdn`（`crates/app/src/suggestions/bangs.rs:44-80`）。
- 命令 12 条（任务、书签、历史类），其中 `!task` / `!movetotask` / `!closetask` / `!nametask` / `!bookmark` 接受参数（`crates/app/src/suggestions/bangs.rs:118-220`）。
- 自定义 bang：短语不以 `!` 开头、无空白、`redirect` 必须含 `%s`，否则静默拒绝（`crates/app/src/suggestions/bangs.rs:247-270`）。存 `meta.custom_bangs`，设置面板只列前 8 条。
- 使用计数：每次运行/填充 +1；某值 >100 时全表 ×0.8 并丢弃 <2 的条目（`crates/app/src/editor.rs:107-123`）。
- `!` 补全：输入含空白即停止补全；前缀匹配大小写不敏感；按计数降序；最多 8 条（`crates/app/src/suggestions/bangs.rs:328-387`、`crates/app/src/search_panel.rs:441`）。面板可见时 ↑/↓ 在行间移动并高亮，Enter 执行选中行（填充短语或直接运行命令）。
- 不认识的 bang 落回普通 URL/搜索提交（`crates/app/src/suggestions/bangs.rs:419-443`）。

## 6. 搜索引擎与网络

- 可选 DuckDuckGo（默认）、Google、Bing、Baidu；`meta.search_engine` 存 id，非法值回落 DDG（`crates/app/src/search_engine.rs:6-42`、`crates/app/src/shell.rs:127-131`）。
- 即时答案：仅 DDG；输入 >3 字符、非 URL、非 `!`、非私密标签；180 ms 去抖，代际号丢弃过期响应（`crates/app/src/instant.rs:21-56`）。标题裁到 120 字符、描述 400 字符（`crates/app/src/instant.rs:144-155`）。
- 远程补全：仅 DDG；非空、非 `!`、非私密；150 ms 去抖；本地结果 ≤3 时补最多 3 行；请求超时 JSON 4 s / 二进制 6 s、响应上限 512 KiB、UA `Min-Next/0.1`（`crates/app/src/remote.rs:21-166`）。
- 网络直连用 `ureq`，**不读 macOS 系统代理、不带 CEF cookies**（`crates/app/src/remote.rs:73-99`）。
- 两处注释与实现不一致：`instant.rs` 文件头写 150 ms、代码 180 ms；`suggestions/mod.rs` 头部注释的插件顺序已过期。

## 7. `!history` / `!bookmarks`

- 入口：`⇧⌘H` / `⇧⌘B`、命令面板、菜单；地址栏写入 `!history ` / `!bookmarks ` 前缀（`crates/app/src/search_panel.rs:38-52`）。
- ↑/↓ 在行之间移动（跳过日期标题，两端环绕），选中行高亮并自动滚进视野；Enter 打开选中行，即使还没输入过滤词也生效。空过滤词且没有选中时，Enter 只把 `!history ` / `!bookmarks ` 补进地址栏；有过滤词且没有选中时打开最新一条（`crates/app/src/palette.rs:133-150`、`crates/app/src/editor.rs:53-90`、`crates/app/src/suggestions/places.rs:38-60`）。
- 行数上限 200（`PLACE_VIEW_LIMIT`），面板最大高 420 px 后可纵向滚动；行 40 px，标题 15 px、URL 13 px，均省略号（`crates/app/src/types.rs:17-19`、`crates/app/src/place_view.rs:180-203`）。
- 相对日期标题原文：`Just now`、`A few minutes ago`、`In the past hour`、`Today`、`Yesterday`、`In the past week`、`In the past month`、`Longer ago`、`{Month} {Year}`（`crates/app/src/suggestions/places.rs:122-150`）。
- 书签行最多显示 3 个 `#tag`；历史中已收藏行前置 `★`；悬停出现 `✎`（书签编辑）与 `×`（删除）（`crates/app/src/place_view.rs:64-176`）。
- 标签过滤：`#tag` 前缀、大小写不敏感、多个标签为 AND（`crates/storage/src/bookmarks.rs:174-197`）。
- 标签管理：未启用的标签 chip 带 `✎`（重命名，内联输入框，回车提交、Esc 取消）与 `×`（从所有书签删除该标签）；两者作用于整个标签组，底层是 `rename_tag` / `delete_tag`（`crates/storage/src/bookmarks.rs`）。标签条最小高 30 px，chip 可换行，不再被固定高度裁掉（`crates/app/src/bookmarks.rs`）。
- ``#`` 过滤在 SQL 侧完成，避免旧实现只筛最近一页（`crates/storage/src/schema.rs:266-285`）。

## 8. 书签编辑与导入导出

- 编辑器行内展开：`Add tag` 输入框、最多 5 个建议标签、`Save`、`Delete`、`Suggested`（`crates/app/src/bookmarks.rs:116-335`、`crates/app/src/shell.rs:88`）。
- 导入：`Import…` 选择 Netscape HTML，解析实体、单双引号、`TAGS`；合并标签并刷新列表。导出：`Export…` 写 Netscape HTML（`crates/app/src/bookmark_io.rs:10-46`、`crates/app/src/bookmarks.rs:162-217`）。
- 导入/导出结果在工具栏就地显示 4 秒（`UI_STATUS_MS`）：`Imported {n} bookmarks`、`Exported {n} bookmarks`、`Import failed`、`No bookmarks found in that file`；同一状态行也用于设置里的 `Clear History` 与密码删除，日志仍保留原文（`crates/app/src/shell.rs` 的 `set_status`）。

## 9. 设置面板

宽 460 px，遮罩 `rgba(0x00000026)`（`crates/app/src/settings.rs:116-128`）：

| 行 | 取值 | 持久化键 |
| --- | --- | --- |
| `Record browsing history` | `On` / `Off`，默认 On | `record_history`（仅字面 `false` 关闭） |
| `Tab dividers` | `On` / `Off`，默认 Off | `show_divider_between_tabs` |
| `Search engine` | DuckDuckGo / Google / Bing / Baidu | `search_engine` |
| `On startup` | `Reopen previous task` / `New task, keep old tabs` / `New task, discard old tabs` | `startup_tab_option` |
| `History entries: {n}` + `Clear History` | 行数 + 清空 | — |
| `Saved Passwords` + `Manage ({n})` | 打开密码面板 | — |
| `Custom bangs` | 输入 `!phrase https://example.com/?q=%s`、`Add`、`×` 删除 | `custom_bangs` |

- 底部 `Done` 关闭（`crates/app/src/settings.rs:136-429`）。
- 设置写入失败只记 `debug!`，界面不提示（`crates/app/src/settings.rs:41-93`）。

## 10. 失败与边界

| 场景 | 行为 | 依据 |
| --- | --- | --- |
| 历史/书签查询失败 | 返回空建议，只记 `debug!` | `crates/app/src/suggestions/plugins.rs:26-57` |
| 远程请求失败/超时 | 静默返回空，不提示 | `crates/app/src/remote.rs:134-137` |
| 即时答案失败 | 无卡片 | `crates/app/src/instant.rs:106-111` |
| 无匹配命令 | 面板保持打开 | `crates/app/src/shell.rs:61-67` |
| 书签标签 JSON 损坏 | 解码为空，下次保存覆盖 | `crates/storage/src/schema.rs:247-249` |
| 空 tag 过滤 | 只返回“至少有一个标签”的书签 | `crates/storage/src/schema.rs:281` |

## 11. 验收状态（2026-11）

已实测：`example.org` → `http://example.org`；`niagara falls` → DuckDuckGo；Google 搜索 URL 与设置截图；`!history` 多行截断与 420 px 滚动容器；建议面板首行高亮、预览卡、Enter 打开选中项（Mock 截图）。

2026-12-02：places 列表的 ↑/↓ 规则由 `place_selection_skips_headings_and_wraps` 单测覆盖；Mock 隔离 profile 写入 2 条书签后，脚本 `focus-location → type:!bookmarks → down → enter` 导航到选中的 `https://rust-lang.org/`（debug 日志确认）。选中行高亮与滚动跟随仍未人工验收。

未验证：滚轮在建议列表中移动、`!bookmarks` 导入/导出的文件面板点击、真实网络下的远程补全延迟。
