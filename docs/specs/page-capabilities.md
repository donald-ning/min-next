# 页面能力

> 读者：下一个会话的 AI。行为与文案来自源码；行号为 2026-12-02 的工作区。
> 范围：网页渲染与视图生命周期、导航状态、错误/崩溃页、查找、缩放、阅读视图、下载、密码、站点图标、新标签页、私密标签。
> 不在本规格：引擎 trait 与 CEF 进程细节见 `engine-contract.md`；窗口与标签见 `window-and-tabs.md`。

## 1. 渲染与视图生命周期

- CEF 视图是 NSWindow content view 的兄弟视图，位于 GPUI 视图下方；窗口透明，GPUI 只画 chrome、面板与新标签页（`crates/app/src/platform.rs:110-115`、`crates/app/src/appkit.rs:373-381`）。
- 每个访问过的标签保留一个 browser：切换只 `setHidden:`，页面状态、滚动位置、前进/后退历史保留（`crates/app/src/view_runtime.rs:87-112`）。
- 上限 `MAX_LIVE_VIEWS = 10`；超出关闭最久未用的非选中视图，切回时按保存的 URL 重新导航（`crates/app/src/view_runtime.rs:11-13,62-79`）。
- 空白标签不创建可见视图；首次真实导航才显示；后台标签的 URL 先记为 pending，视图创建后应用一次（`crates/app/src/view_runtime.rs:116-210`）。
- 主循环每 2 个 tick（约 16 ms）同步一次窗口尺寸；变化时调用 `WasResized()` + `NotifyScreenInfoChanged()`（`crates/app/src/host_loop.rs`、`crates/browser-engine/src/cef_backend/mod.rs:617-630`）。
- 页面区点击归属由 `hitTest:` 决定：模态/面板打开时整块归 GPUI，否则只有查找条 36 px 与下载面板 304 px 条带归 GPUI，其余点击穿透到 CEF（`crates/app/src/appkit_page.rs:24-68`、`crates/app/src/page_capture.rs:38-56`）。

## 2. 导航状态

- 引擎事件 `NavigationChanged` 携带 url/title/can_go_back/can_go_forward/is_loading；只有主 frame 的导航会更新标签 URL（iframe 不覆盖）（`crates/browser-engine/src/lib.rs:112-115`、`crates/browser-engine/src/cef_backend/handlers.rs:517-538`）。
- 加载失败只对主 frame 上报，且忽略 `ABORTED`（停止、被新导航取代、下载触发的导航不算失败）；消息格式 `"{error_code:?}: {error_text} ({failed_url})"`（`crates/browser-engine/src/cef_backend/handlers.rs:483-513`）。
- 加载失败后错误面保留到下一次导航开始；同一导航内的 `LoadFinished` 不会清除它（`crates/app/src/types.rs:124-144`）。

## 3. 错误页与崩溃页（文案原文）

| 场景 | 文案 | 依据 |
| --- | --- | --- |
| 加载失败 | 标题 `Can't load this page`，正文为引擎消息，按钮 `Reload` | `crates/app/src/render.rs:221-232` |
| 渲染进程终止 | 标题 `Page crashed`，正文 `The page's renderer stopped. Reload it to continue.`，按钮 `Reload`；标签标题也变为 `Page crashed` | `crates/app/src/render.rs:204-217`、`crates/app/src/navigation.rs:56-81` |
| 引擎启动失败 | 标题 `Browser engine failed to start`，正文 `{error}. Pages cannot load until the engine starts; check the CEF installation and restart Min Next.`，按钮 `Quit Min Next` | `crates/app/src/render.rs:236-251` |
| Mock 引擎 | `mock engine · build with --features cef for web content` | `crates/app/src/render.rs:110` |

- 崩溃后的 Reload：若 URL 以 `http` 开头，用 Navigate 重新导航而不是 `reload`（终止后的 reload 不可靠）（`crates/app/src/navigation.rs:56-81`）。

## 4. 查找

- `⌘F` 打开标签栏下方 36 px 查找条；占位符 `Search in Page`；按钮 `↑`、`↓`、`×`（`crates/app/src/find.rs:102-160`、`crates/app/src/shell.rs:99`）。
- 计数文案：`{active} of {matches} match` / `{active} of {matches} matches`；无结果显示 `0 of 0 matches`（`crates/app/src/find.rs:213-220`）。
- 输入变化即从头查找；回车向后、⇧回车向前；`⌘Enter` 点击当前匹配的链接（脚本 `follow_link_script`，日志前缀 `min-next follow-link:`）（`crates/app/src/find.rs:165-194`、`crates/app/src/shell.rs:100-122`）。
- 清空输入结束查找并保留选中高亮（`crates/app/src/shell.rs:100-122`）。
- 未实现：PDF 查看器内的查找路径。

## 5. 缩放

- 每标签 `0.5`–`3.0`，步长 `0.2`，两位小数；`⌘=` / `⌘-` / `⌘0`（`crates/app/src/types.rs:147-156`、`crates/app/src/keymap_spec.rs:55-58`）。
- 传给 CEF 的是对数级别 `ln(factor)/ln(1.2)`（`crates/app/src/types.rs:171-174`）。
- 每次缩放显示百分比 pill `{n}%`，900 ms 后消失（`crates/app/src/render.rs:118-144`、`crates/app/src/types.rs:164-169`）。
- 缩放不持久化，重启回到 100%；不支持手势缩放、不支持 ⌘+滚轮。

## 6. 阅读视图

- `⇧⌘R` 注入脚本就地提取正文：评分只累加 `p/pre/blockquote/li` 中 ≥25 字符者，向上最多 4 层；正文总量 <400 字符则放弃（`crates/app/src/reader.rs:41-123`）。
- 成功时正文容器 `max-width:700px`、字号 19 px / 行高 1.65；无任何界面状态指示（`crates/app/src/reader.rs:52-90`）。
- 退出靠再次按快捷键触发 reload；导航结束会把标签移出 `reader_tabs`（`crates/app/src/navigation.rs:160-162`）。
- 脚本异常只写 `console.log('min-next-reader: error …')`，界面无提示。

## 7. 下载

- 目标目录 `~/Downloads`（`HOME` 缺失时为临时目录）；重名从 ` (1)` 递增到 ` (999)`，仅替换 `/ \ :` 三个字符，空文件名回落 `download`（`crates/app/src/platform.rs:91-98`、`crates/browser-engine/src/cef_backend/handlers.rs:227-333`）。
- 标题栏入口 `⤓`（进行中显示数量）；面板标题 `Downloads`，按钮 `Clear`、`×`（`crates/app/src/downloads_panel.rs:28-64`）。
- 状态文案：`Completed`、`Failed`、`Paused`、`{received} of {total} ({pct}%)`、`{n} downloaded`；百分比夹在 0–100（CEF 可能报 `received > total`）（`crates/app/src/downloads.rs:259-274`）。
- 行按钮：进行中 `Pause` / `Resume`、`Cancel`；完成 `Save…` 与在 Finder 中显示 `⌕`；失败 `×`（`crates/app/src/downloads_panel.rs:131-220`）。
- 完成行可拖出为原生文件（Finder 等可接收）；`Save…` 是**复制副本**到选定路径，原文件保留（`crates/app/src/save_panel.rs:13-30`）。
- 自动隐藏：没有进行中项且距最后一次完成 ≥120 s 时关闭面板，但保留已结束条目直到 Clear/关闭（`crates/app/src/downloads.rs:22-35,204-215`）。
- 状态机：`Done` / `Failed` 为终态，后续事件不再改状态；`canceled || interrupted` → `Failed`（`crates/app/src/downloads.rs:39-60`）。
- 进度事件按文件节流：纯进度最多每 120 ms 一条；完成、取消、中断、暂停/恢复与首条事件立即转发（`crates/browser-engine/src/throttle.rs`）。

## 8. 密码

- 只对 `http(s)` 且非私密标签在 `LoadFinished` 后注入脚本（400 ms 后若存在密码框才发 `request`）（`crates/app/src/host_loop.rs:476-490`、`crates/app/src/password_script.rs:100-107`）。
- 页内保存条原文：`Save password for {host}?`、按钮 `Save`、`Never for this site`、`Not now`（`crates/app/src/password_script.rs:66-87`）。
- 选 `Never for this site` 写入 `meta.passwords_never_save_domains`（`scheme://host[:port]`），之后该站点不再弹保存条（`crates/app/src/password.rs:259-273`）。
- 存储：元数据（origin、username、created_at）写 SQLite；密码本体写登录 Keychain，服务名 `dev.min-next.passwords:{origin}`，账号为用户名（空用户名用 `-`）；只经 `security` CLI 写，明文不进进程参数（`crates/app/src/password.rs:32-153`）。
- Keychain 写失败会回滚刚写入的 SQLite 元数据行，并记 `passwords: keychain save failed for {origin}`（`crates/app/src/password.rs:247-256`）。
- 自动填充只取该 origin 最新一个用户名；读 Keychain 后再校验当前标签 origin 未变才注入（`crates/app/src/password.rs:164-166`、`crates/app/src/host_loop.rs:408-424`）。
- 已保存密码面板：标题 `Saved Passwords`、`System Passwords…`、`Done`；副标题 `Passwords are stored in the macOS Keychain.`；空态 `No saved passwords yet. Saving prompts appear on login forms.`；无用户名显示 `(no username)`（`crates/app/src/password_panel.rs:62-191`）。
- 已知限制：Apple Passwords 无法直接读取（需要逐站点的 associated-domains entitlement + AASA），只提供设置深链 `x-apple.systempreferences:com.apple.Passwords-Settings.extension`（`crates/app/src/password.rs:18-30`）。

## 9. 站点图标

- CEF 上报 `FaviconUrls` → 按 origin 后台抓取 → 内存 `BTreeMap<origin, Arc<Image>>` 缓存；不落盘、无淘汰（`crates/app/src/favicons.rs:16-95`、`crates/app/src/main.rs:168-171`）。
- 失败按 origin→URL 记录，同一 URL 不重试、换 URL 才重试（`crates/app/src/favicons.rs:49-79`）。
- 私密标签不取图标（`crates/app/src/favicons.rs:28-33`）。
- 抓取走 `ureq`，不带 CEF cookies、不读系统代理（`crates/app/src/remote.rs:73-99`）。

## 10. 新标签页

- 仅当当前标签 URL 为空或 `about:blank` 时渲染；顶部显示任务名 20 px，`Top sites` 12 px（`crates/app/src/newtab.rs:9-129`、`crates/app/src/render.rs:97-100`）。
- 常用站点最多 8 个（`top_sites(8)`），每块 152 px、34×34 图标/字母块、标题 13 px、域名 11 px（`crates/app/src/newtab.rs:45-135`）。
- 空状态 `Pages you visit will appear here.`；底部提示 `Type a URL or search above`（`crates/app/src/newtab.rs:86,126`）。

## 11. 私密标签

- 独立的内存 CEF request context：`cache_path: ""`、不持久 session cookie；每个私密标签一个 context，关闭标签即释放（`crates/browser-engine/src/cef_backend/mod.rs`）。
- 每个私密标签有独立的 CEF request context：互不共享 cookie、缓存与存储，关闭标签即丢弃（`crates/browser-engine/src/cef_backend/mod.rs`）。从私密页开出的新标签也是独立 context，不再继承原标签的登录态。
- 不写历史、不进建议、不保存密码、不取 favicon（`crates/app/src/navigation.rs:160-171`、`crates/app/src/favicons.rs:28-33`）。
- 从页面开出的新标签继承私密状态（`crates/app/src/tabs.rs:161-178`）。

## 12. 右键菜单

- 使用 Chromium 默认模型（复制/粘贴、链接新标签、检查等），未自定义（`crates/browser-engine/src/cef_backend/handlers.rs` 的 context menu 分支）。
- 页面内 `window.open` / `target=_blank` 被取消并转为宿主标签，不弹独立窗口（`crates/browser-engine/src/cef_backend/handlers.rs:370-404`）。

## 13. 未实现的 Min 能力（非否决，见 out-of-scope）

| 能力 | 现状 |
| --- | --- |
| 后台标签节流 | 未做；CEF Alloy 在 macOS 不响应 `WasHidden`，隐藏视图定时器继续跑，只靠 10 视图 LRU |
| 网页内输入法 / 滚动 / resize / DPI | 已实现但未人工验收（ROADMAP P0） |
| 关闭滑出动画、站点主色染 navbar、内联标签编辑器、音频/阅读/权限图标 | 未实现 |
| 查找的 PDF 路径、⌘Enter follow-link 已做 | PDF 路径未做 |
| 扩展 / 广告拦截 / 站点权限 | 未实现（见 out-of-scope） |
| 应用内明暗主题覆盖 | 未实现（见 out-of-scope） |

## 14. 验收状态（2026-11）

已实测：CEF 加载 HTTPS、标题与 favicon、右键菜单；三标签切换后标题与页面一致；查找栏位置；下载面板暂停/取消/完成/另存为；密码保存条与站点忽略；崩溃页与 Reload 恢复；窗口 resize 后页面重排；Mock 截图确认新标签页与字母图标。

未验证：网页内中文输入法、触控板滚动/惯性、跨显示器 DPI、真实鼠标点击穿过 hit-test 区域、原生文件拖拽、保存面板点击。
