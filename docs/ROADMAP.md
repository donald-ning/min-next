# 路线图与状态

## 1. 当前状态

M0（技术可行性）在 macOS arm64 上基本成立：GPUI Kit 窗口、CEF 多进程、真实网页、标签保活、焦点切换、托盘/打包都已跑通。尚未通过的门槛是**平台输入与后台行为验收**以及跨平台构建。

| 能力 | 状态 |
| --- | --- |
| Cargo workspace、契约 + Mock | 完成 |
| GPUI Kit 单行 chrome、标签、任务、地址栏、建议 | 完成（见 FEATURES 的“部分”项） |
| CEF 真机加载 HTTPS、标题/favicon、右键菜单 | 完成 |
| 标签保活、任务切换不重载 | 完成（上限 10 个视图） |
| 焦点交接与页面内宿主快捷键 | 日志/单测通过；真实按键注入受环境限制 |
| 查找栏、下载面板、密码、阅读视图、设置、菜单 | 完成（各有偏差） |
| 打包（Helper、框架裁剪、图标、DMG） | 完成；未签名 |
| Windows / Linux | 未构建 |
| CI | macOS：GitHub Actions 跑 `verify-m0.sh`（行数守卫 + fmt/check/test）；Windows：非阻塞 `cargo check` 早期信号 |

## 2. 本轮验证记录（2026-11-27 – 2026-11-30）

已执行：

- `cargo fmt --all`。
- `cargo test --workspace`：browser-engine 15、app 83、storage 18，全部通过。
- TDD 切片（缩放反馈）：`zoom_percent` 与 900 ms `zoom_hint_active` 先测；Cmd+/-/0 后显示百分比浮层，泵循环过期清除。
- TDD 切片（搜索引擎）：`SearchEngine` 先测 id/URL，再接入地址栏搜索行与设置面板；Google/Bing/Baidu 下禁用 DuckDuckGo 即时答案与补全；实机 Google 搜索 URL 与设置截图验证。
- TDD 切片（密码）：Apple Passwords 无法直接读取：`ASAuthorizationPasswordProvider` 需要逐站点的 `com.apple.developer.associated-domains` entitlement + AASA，浏览器无法满足。已提供“System Passwords…”深链到系统密码设置；站点级 “Never for this site” 已实现。
- TDD 切片（密码历史）：`passwordsNeverSaveDomains` 等价的 站点级忽略列表，先测唯一性再接入 capture/autofill；页内新增 “Never for this site”，实机验证设置写入且不再弹保存条。
- TDD 切片（下载自动隐藏）：`downloads_auto_hide` 先测 120 秒、无进行中、无完成三类边界；完成事件记录时间，泵循环隐藏面板但保留条目。
- TDD 切片（页面能力）：下载状态机（Active/Paused/Done/Failed，终态不可复活）先写测试；新增 CEF pause/resume/cancel 回调与面板按钮；find 计数 `active=0` 归一化为 1；实机限速下载截图显示 Pause/Cancel。
- TDD 切片（启动）：`min_rules::startup_plan` 覆盖 Min `startupTabOption` 1/2/3；设置面板三选一；实机验证选项 1 保留选中任务、2 新建任务并保留旧任务、3 丢弃旧任务。
- TDD 切片（键位）：`keymap_spec` 统一 `cx.bind_keys` 与审计；新增 duplicateTab / copyPageURL / closeAllTabs / showMenu / reloadIgnoringCache，`mod+enter`（completeSearchbar/followLink）、`shift+option+mod+1–9`（直接切任务）已实现；仅 `mod+\`、`shift+mod+m`、`shift+mod+n` 标注不支持。脚本验证复制标签、忽略缓存重载、关闭全部标签、直接切任务、Cmd+Enter 补全、find 跟随链接。
- TDD 切片（URL）：新增 `suggestions/url`，先写 5 组失败测试，再按 Min `urlParser.js` 实现；`example.org` 实际导航为 `http://example.org`（CEF 再重定向 HTTPS），`niagara falls` 导航到 DuckDuckGo 搜索。`psl` crate 负责公共后缀。
- TDD 切片（!history 滚动）：`PLACE_VIEW_LIMIT` 10 → 200；面板内容包在 420 px 高的 `overflow_y_scroll` 容器里（`ScrollHandle` 存入 Shell）；行标题/URL 加 `nowrap + ellipsis`，修掉长 URL 换行重叠。Mock 截图确认 `!history` 多行截断、面板高度受限。滚轮交互未做合成输入验证。
- benchmark 采样：`snapshot` 在 `ps` 空表时重试一次并回退到 `pgrep` 枚举；最终为空则报错退出，不再输出 0 进程。实测短跑正常返回 6 进程。
- 实际构建测试（release，280.9 MB）：启动到 attach 3.1–3.4 s；单实例干净测量 122 MB / 4.9% CPU（主进程 4.0%，GPU 0.5%）。CEF 实机 `example.com` 渲染正常（截图确认标题与页面）；Mock 截图确认标签标题 15 px 与字母 favicon。基准仍偶发 0 进程读数（应用实际存活 75 s 以上），记为测量缺陷。
- TDD 切片（建议列表）：`palette::next_suggestion` 先测“无选中时任一方向选首项/随后环绕”；`suggestions_for` 从渲染中抽出供渲染、↑/↓、Enter 共用；选中行高亮、预览卡跟随选中、Enter 打开选中项。Mock 截图确认 `example` 列表首行高亮且预览卡显示 `https://example.com/`，Enter 后地址栏变为该 URL。
- 跨任务移动提示：`move_tab_across` 给目标任务打 600 ms `drop_hint`，任务面板以选中色高亮并在定时器到期后清除；复用 `task_hint_active` 的 600 ms 规则。合成拖拽受环境限制，未做点击验证。
- TDD 切片（新建任务）：`task_hint_active` 先测 599/600 ms 边界；`new_task` 改为显示 overlay 600 ms 后用 `finish_new_task` 打开地址编辑框（Min `addTaskFromMenu`），日志记录 600 ms 到期。跨任务拖动后的闪烁仍未做。
- TDD 切片（站点标识）：`sites::host/color/initial` 先写 3 个测试，新标签页与标签栏共用；无 favicon 的 http(s) 标签显示首字母色块。Mock 截图确认 `https://example.org` 标签显示蓝底 “E”。
- 界面图标：任务面板的 trash 图标此前空白。根因是 `gpui_kit::application()` 没有注册 `AssetSource`，GPUI 对无法加载的 SVG 路径静默不画；改用 `.with_assets(gpui_kit::assets::AllAssets)`（默认 `Assets` 不含 `icons/trash.svg`）。重建 Mock 后截图确认 trash 图标出现，日志不再有 `could not find asset`。
- 空闲基线：release CEF bundle（279.9 MB），`HOME=$(mktemp -d)` 全新 profile、单空白标签、稳定 60 s。启动到 `view attached` 1878–2266 ms（三次，冷 CEF 缓存）。6 个进程 RSS 合计 127 MB（主 47、GPU 18、网络 22、存储 12、渲染 13+13）。30 s 采样 CPU 合计 3.3% 单核：主进程 3.1%，全部 helpers ≤0.1%。主进程每 8 ms 唤醒的主循环是空闲 CPU 的主要嫌疑；`benchmark-macos.sh` 现在按进程输出 RSS 与 cputime 差值 CPU，并支持 `--home`/`--sample`。
- CI：新增 `.github/workflows/ci.yml`。macOS 任务直接运行 `verify-m0.sh`，与本地同一道闸；Windows 任务只做 `cargo check --workspace`（mock 引擎），标记为非阻塞，CEF 的 Windows 构建仍未做。`verify-m0.sh` 同时检查 bundler 的 Python 语法。
- TDD 切片（下载动作）：`copy_download`（临时目录复制、目标目录缺失报错）与 `file_drag_payload`（`ExternalDragPayload::Files`，目录标记 false）先写失败测试；完成后行新增 `Save…`（NSSavePanel → 复制副本）与原生文件拖出（GPUI `on_drag` + `external_drag_payload`）。CEF 调试包用页面内 blob 触发真实下载，截图确认 `Completed` 行与 `Save…`；原生拖拽与保存面板的交互未在无合成输入的环境中点击验证。
- TDD 切片（任务信息）：`task_last_activity`、`task_date_label`（5 天阈值、`Month D, YYYY`）、`task_stale`（7 天默认折叠）、`last_tab_title`（40 字符）先写失败测试；`TabInfo.last_activity` 在新建/切换/关闭后选中时打点，随 workspace 持久化（schema v10）；任务面板显示最近标签标题与日期。迁移测试覆盖 v3→v10 与 v8→v10。
- TDD 切片（标签）：新增 `min_rules` 纯规则模块，先写 3 个失败测试（新标签插入位置、关闭后选中、空白标签替换），再实现并接入 `open_tab`/`new_task`；接入后脚本验证标签顺序为 `[example.com, 新空白, example.org]`。
- `CEF_PATH=… cargo check -p min-next --features cef`：通过。
- `./scripts/verify-m0.sh`：通过（含 750 行守卫）。
- Debug CEF bundle：
  - 截图确认查找栏位于标签栏下方、页面仍在其下渲染。
  - 截图确认新标签空查询建议面板：常用站点 5 行 + 预览卡，长 URL 不再溢出右边缘。
  - 空白标签标题显示 “New Tab”。
  - `shift-cmd-w` 日志 `window: close (last window)`，应用以 0 退出。
- 消息泵 trace（13 秒）：兜底泵从 425 次/14 秒降到 46 次/13 秒（约 30/s → 3.5/s），CEF 自身 schedule 仍在到达。
- 强制杀掉渲染进程（`SIGSEGV`）：CEF 回调 → `RenderProcessTerminated` → 标签标题变为 “Page crashed”，页面中央显示崩溃页与 Reload；按 ⌘R 后目标 URL 重新加载为 Example Domain。截图确认崩溃页与恢复结果。
- 焦点交接：页面导航后日志为 `focus: page → first responder RenderWidgetHostViewCocoa`，CEF 的 `on_got_focus` 到达；此前 `focus_content` 在 `SetFocus` 之后执行，会把 first responder 抢回 GPUIView。
- 窗口缩放：`resize:900x600` 后 CGWindowList 报告窗口 `900×600`，CEF frame `900×564`；窗口截图确认页面填满内容区并随窄宽度重排，无空白条带。
- 标签视图错配：监控会话里出现“标签标题 Example Domain、页面却是百度”。原因是多个 CEF 兄弟视图同时可见，旧页面位于新页面之上；`ViewRuntime::activate` 现在隐藏所有其他 live 视图并维护 `visible` 集合。三标签脚本验证切换后标题与页面一致，单元测试 `activate_hides_every_other_live_view` 覆盖该回归。
- 启动策略：按 Min 默认选项 2，已保存工作区会在前台新建任务，旧任务/标签保留在后台；数据库 `selected_task` 指向新的空白任务，前台不再闪回上次网址。
- 标签关闭/新建：脚本验证 `⌘W` 隐藏并关闭旧视图、显示相邻标签，`⌘T` 新建空白标签且不残留旧页面。
- AppKit 菜单快捷键：`post:cmd-t` / `post:cmd-w` / `post:cmd-q` 经 `NSEvent` 队列验证，日志出现 `host shortcut queued`，随后创建标签、关闭标签、进程退出（0）。这覆盖了“页面聚焦时 ⌘T/W/Q 被原生菜单吞掉”的路径。
- 页面渲染实测：百度首页完整（Logo/搜索框/热搜/底部）；Google 首页完整渲染（google.com.hk），标签标题与页面一致；切换后无旧页面残留。
- 标签栏源码复核（2026-11-29）：重新对照 `css/tabBar.css`、`js/navbar/tabBar.js`、`tabActivity.js`、`tabColor.js`、`tabEditor.js` 修正 FEATURES 第 1 节——标题 `substring(0,500)`、`nowrap` + 容器 `overflow:hidden` 硬裁切（无省略号）、激活 hover 显示域名而非完整 URL、标签内不渲染 favicon（favicon 只用于 navbar 站点配色与任务面板）、330 s 淡出、190 px 紧凑模式、`showDividerBetweenTabs`、`gu-mirror` 拖拽胶囊。实现同步：`tab_display_label` 加 500 字符上限与 Min 域名规则（单测覆盖两者），标签标题改回硬裁切，`DragGhost` 改为 32 px / 圆角 3 / 7 px 阴影；`cargo test -p min-next` 94 通过。
- 拖拽幽灵宽度（2026-11-30）：标签条与任务面板标签行在 `on_children_prepainted` 中记录子元素布局宽度，`DragGhost` 按源盒宽度渲染并删除 240 px 上限，与 Min `gu-mirror` 保留源标签盒一致；Mock 运行日志确认单标签测得 `[901.0]`。
- TDD 切片（标签条）：`min_rules::compact_tabs` 先测 190 px 边界；标签行改为横向滚动容器，紧凑模式标题 14 px。合成滚轮输入与视觉验收仍受环境限制。
- TDD 切片（书签导入/导出）：先写 Netscape HTML 解析/导出测试（实体、单双引号、`TAGS`、畸形输入），再实现 `bookmark_io`；`!bookmarks` 面板新增 Import… / Export…，导入合并标签并刷新列表。文件面板点击未在无合成输入环境中验收。
- TDD 切片（标签淡出/分隔线/tooltip）：`tab_faded` 330 s 边界、`tab_shows_divider` 末尾规则、`tab_tooltip` 500 字与私密后缀先测；标签透明度 0.55、设置项 “Tab dividers”、GPUI 原生 tooltip 接入。7.5 s 刷新只在淡出状态变化时重绘。悬停 tooltip 与视觉透明度未人工验收。

未验证：

- 真实鼠标点击穿过新的区域命中逻辑（环境阻止合成点击）。
- **网页内中文输入法、触控板滚动/惯性**：已在监控会话中留给人工测试。
- 跨显示器移动时的 DPI 变化（需要第二块屏幕或改分辨率）。
- Release 包在稳定空页面下的 CPU/RSS 基线（恢复的多标签工作区会持续加载页面，不能作为空闲值）。
- 渲染进程崩溃与优雅退出。

## 3. 差距与优先级

### P0：直接影响日常使用

1. **网页内输入法 / 键盘 / 滚动 / resize / DPI 人工验收**。这是 macOS 上最关键的未知项，尤其对中文输入。
2. **后台标签节流**。CEF Alloy 不支持 `WasHidden`；隐藏标签继续跑定时器。短期维持 10 视图 LRU；中期评估挂起/恢复或更低内存占用的 OSR 方案。
3. **已建立空闲基线**（127 MB / 3.3% CPU，单空白标签 60 s）。复测发现残余实例会污染数字（一次 12 进程 / 787 MB / 12.2%，一次 8 进程 / 8.3%），`benchmark-macos.sh` 现在检测到已在运行的 Min Next 就拒绝测量。归因实验（`MIN_NEXT_PROFILE_LOOP=1`）：主线程时间几乎全在 `pump`（空闲 23–186 µs/tick，其他 GPUI 工作 ~10 µs/tick）。两次降频尝试都没有降低进程 CPU：主循环放宽到 16–32 ms 仍 3.8%；兜底泵在首帧后降到 250 ms 仍 2.9%。说明 3% 主要不在主线程 tick 上（可能在 GPUI/CEF 其他线程或合成），已回退行为改动；`sample` 显示空闲时主线程基本停在 `mach_msg2_trap`；下一步需在安静机器上用 Instruments 做线程级归因，当前环境下 1%–8% 的波动不足以支撑优化判断。
4. **崩溃恢复与退出流程**。崩溃页与 Reload 已完成；剩余：强制杀渲染进程后偶发新建标签/任务（需复现定位）、`RenderProcessTerminated` 的自动重试策略、Cmd+Q 的优雅关闭。

### P1：Min 体验补齐

- 地址编辑时页面占位层。
- 查找：⌘Enter follow-link、PDF 查看器路径。
- 密码：站点级忽略、System Passwords 深链已完成；Apple Passwords 凭据导入不可行（entitlement 限制）；仍缺编辑/查看、外部管理器、HTTP basic-auth。
- 标签栏：横向滚动、190 px 紧凑模式、330 s 淡出、`showDividerBetweenTabs` 分隔线与原生 tooltip 已接入（未人工验收）；关闭滑出动画、站点主色染 navbar、内联标签编辑器、音频/阅读/权限图标未做。标签内 favicon/首字母是主动偏差（Min 不在标签内渲染页面图标）。
- 建议面板：预览卡只在选中时出现；远程补全区分站点/搜索图标。
- 书签：标签重命名与整组删除；导入/导出已完成（Netscape HTML，标签映射到 `TAGS`）。
- 任务：移动或新建后 600 ms 提示。
- 专注模式使用系统原生说明框；隐私/站点权限相关菜单。
- 私密会话的持久化策略（当前仅运行期隔离）。

### P2：跨平台与长期

- Windows / Linux 的 CEF 嵌入与打包；三平台 CI。
- 包体继续裁剪（可选 `.pak` 约 2 MB，意义有限）。
- 阅读视图自动进入规则、字号/打印。
- 应用内 light/dark/auto 覆盖、站点主题色。
- 命令面板分组与滚动跟随。
- 新标签页背景图、固定/排序。
- 广告/追踪拦截、站点权限、扩展（明确非第一阶段目标）。
- 搜索后端抽象与 Tantivy 评估（需真实多语料与延迟基线）。

## 4. 里程碑

| 里程碑 | 内容 | 状态 |
| --- | --- | --- |
| M0 | 技术可行性：GPUI + CEF、契约/Mock、真实网页、打包 | macOS 基本完成；输入/DPI/崩溃/跨平台未完成 |
| M1 | 最小浏览器：地址栏、导航、标签、窗口 | 完成（已超出） |
| M2 | Min 核心体验：标签栏、Tasks、快捷键、专注模式、命令面板 | 基本完成 |
| M3 | 本地数据：SQLite、历史、书签、会话、设置 | 完成（schema v9） |
| M4 | 全文搜索 | FTS5 历史搜索完成；书签/正文/Tantivy 未做 |
| M5 | 隐私与下载 | 下载/密码/私密标签部分完成；拦截/权限未做 |
| M6 | 稳定性与发行 | 打包完成；崩溃恢复、CI、跨平台未做 |

## 5. M0 验收清单（当前）

- [x] Cargo workspace 与 crate 边界。
- [x] GPUI Kit 窗口在 macOS 启动。
- [x] `BrowserEngine` trait + Mock 可测试。
- [x] CEF 在 macOS 加载 HTTPS 页面并渲染到 GPUI 窗口。
- [x] 标签保活、切换不重载、任务切换保持页面。
- [x] Finder/bundle 布局、Helper、图标、DMG。
- [x] 焦点交接与页面内快捷键转发（日志/单测）。
- [ ] 人工验证网页内输入法、键盘、滚轮、resize、DPI。
- [ ] 渲染进程崩溃恢复与优雅退出。
- [ ] Windows / Linux 构建与 CEF 集成。
- [x] macOS CI：行数守卫、bundler 语法、fmt/check/test。
- [ ] 三平台 CI。

**M0 未完成前不宣称跨平台可用。**

## 6. TDD 推进顺序（Min 逻辑）

测试先行的切片按依赖排序：

1. 标签/任务纯规则：新标签插入、关闭后选中、空白标签替换、任务插入位置 —— 已完成（`min_rules`，3 个规则测试）。
2. 键位表：Min `keyMap.js` 逐条审计 —— 已完成（`keymap_spec`；每个键必须“已绑定”或“明确不支持+原因”，页面聚焦键还必须在 CEF 白名单）。
3. 地址栏与建议：输入归一化（已完成 Min `urlParser` + PSL + HTTPS 升级名单）、bang 解析、插件顺序、空查询常用站点。
4. 任务与启动：启动模式设置（选项 1/2/3，已完成）、关闭历史栈、跨任务拖动后的选中。
5. 页面能力：查找计数、缩放步进、下载状态机、登录凭据校验。
6. UI 集成：用 `MIN_NEXT_SCRIPT` + `post:` 驱动真实窗口，断言标签/标题/页面一致。

每片先加失败测试，再实现；`verify-m0.sh` 作为总闸。

## 7. 下一步顺序

1. 在真实机器上完成网页输入法/滚动/resize/DPI 验收，记录到本文“验证记录”。
2. 测稳定空闲基线；若后台标签明显耗电，再做节流/挂起。
3. 渲染进程崩溃提示与重载。
4. P1 下载项已完成（另存为副本、拖出、取消、暂停/恢复、完成后 120 秒自动隐藏）。
5. CI 已覆盖 macOS 的 fmt/check/test；Windows 只做 mock 引擎的 `cargo check`（非阻塞）。下一步是真正的 Windows/Linux 构建与 CEF 集成。
