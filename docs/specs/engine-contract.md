# 引擎契约

> 读者：下一个会话的 AI。契约定义在 `crates/browser-engine/src/lib.rs`；行号为 2026-12-02 的工作区。
> 范围：`BrowserEngine` trait、事件与错误、Mock 行为、CEF 后端进程模型、泵节奏、焦点与快捷键转发、限制。
> 不在本规格：用户可见的页面行为见 `page-capabilities.md`；打包步骤见 `docs/deployment-guide.md`。

## 0. 代码地图

| crate | 包名 | 职责 | 依赖方向 |
| --- | --- | --- | --- |
| `crates/app` | `min-next` | 窗口、chrome、任务、建议、面板、菜单、快捷键、焦点协调；产出 `min-next` 与 `min-next-helper` 两个 bin | → browser-engine、storage |
| `crates/browser-engine` | `browser-engine` | 引擎契约、Mock、CEF 后端、CEF→GPUI 快捷键白名单 | 不依赖 app / storage |
| `crates/storage` | `storage` | SQLite schema、迁移、历史/FTS5、工作区、书签、密码元数据 | 不依赖 app / browser-engine |

`crates/app` 内的文件职责（只列职责，不列全部私有函数）：

| 文件 | 职责 |
| --- | --- |
| `main.rs` | 模块声明、`actions!`、`Shell` 字段、启动顺序 |
| `types.rs` | 常量、`TabInfo`/`Task`/`Mode`、缩放与日期格式化 |
| `shell.rs` / `shell_actions.rs` / `shell_workspace.rs` | `Shell::new`、action 注册与延迟派发、工作区签名与落盘 |
| `host_loop.rs` | 唯一宿主事件循环：泵引擎、派发命令、附加视图、分发事件 |
| `navigation.rs` / `view_runtime.rs` | 导航与书签动作、每标签 CEF 视图生命周期 |
| `chrome.rs` / `render.rs` | 单行标题栏、根布局与浮层 z 序、页面捕获区域 |
| `tabs.rs` / `tab_nav.rs` / `tab_move.rs` / `tab_label.rs` / `tasks.rs` / `task_sheet.rs` | 标签生命周期、切换与恢复、拖拽、标题规则、任务操作与面板 |
| `editor.rs` / `search_panel.rs` / `search_suggest.rs` / `suggestions/` | 地址栏提交、bang 解析、建议流水线、`!history`/`!bookmarks` |
| `newtab.rs` / `favicons.rs` / `sites.rs` | 新标签页、站点图标缓存、首字母色块 |
| `find.rs` / `palette.rs` / `settings.rs` / `menu.rs` | 查找、命令面板、设置、菜单与专注模式 |
| `downloads.rs` / `downloads_panel.rs` | 下载状态机与面板 |
| `password.rs` / `password_script.rs` / `password_panel.rs` | Keychain 读写、注入脚本、已保存密码面板 |
| `reader.rs` / `instant.rs` / `remote.rs` / `search_engine.rs` | 阅读视图、即时答案、远程补全、搜索引擎 |
| `bookmarks.rs` / `bookmark_io.rs` / `place_view.rs` | 书签编辑、Netscape 导入导出、places 面板 |
| `appkit.rs` / `appkit_page.rs` / `platform.rs` / `page_capture.rs` / `icon.rs` / `theme.rs` | AppKit 补丁、命中测试、窗口选项与路径、页面捕获矩形、Dock 图标、主题 token |
| `commands.rs` / `host_keys.rs` / `keymap_spec.rs` | UI→引擎命令队列、快捷键 token 分发、键位唯一来源 |
| `devscript.rs` / `input_probe.rs` / `loop_profile.rs` / `helper_stub.rs` / `save_panel.rs` / `open_panel.rs` | 脚本驱动、输入诊断、循环计时、Helper 入口、原生保存/打开面板 |

## 1. 约束

- 引擎是唯一网页能力入口；`app` 只依赖 trait，CEF / objc2 类型不得进入 UI 层（`crates/browser-engine/src/lib.rs:1-5`、`crates/app/src/platform.rs:62-77`）。
- 所有方法必须在主线程调用；CEF 状态是 `thread_local!`（`crates/browser-engine/src/lib.rs:229-231`、`crates/browser-engine/src/cef_backend/mod.rs:71-75`）。
- 引擎不回调宿主函数指针，只通过 `take_events()` 的队列输出（`crates/browser-engine/src/lib.rs:293-294`）。

## 2. 基础类型

| 类型 | 语义 | 依据 |
| --- | --- | --- |
| `TabId = u64` | 宿主分配的标签 id | `lib.rs:14` |
| `ParentView(*mut c_void)` | 不透明平台视图（macOS 为 NSView），调用方保证生命周期 | `lib.rs:16-41` |
| `ViewRect { x, y, width, height: i32 }` | 父视图坐标系下的 DIP，原点在左下角（除非宿主视图 flipped） | `lib.rs:43-52` |
| `NavigationState` | url / title / can_go_back / can_go_forward / is_loading | `lib.rs:54-61` |
| `PasswordPayload(String)` | Debug 输出 `<redacted N bytes>`，防止密码进日志 | `lib.rs:66-108` |
| `DownloadEvent` | url / file / mime / received / total / complete / canceled / interrupted / paused | `lib.rs:200-212` |

## 3. 事件

`BrowserEvent`（`crates/browser-engine/src/lib.rs:110-167`）：

| 事件 | 触发 | 宿主行为 |
| --- | --- | --- |
| `NavigationChanged` | 主 frame 地址/标题/前后退能力变化 | 更新 `TabInfo` |
| `LoadFinished` | 主 frame 加载完成 | 记录历史、注入密码脚本 |
| `LoadFailed { message }` | 主 frame 失败且非 `ABORTED` | 显示 `Can't load this page` |
| `FindResult { count, active }` | 查找结果，`active` 1 基 | 更新查找计数 |
| `Download(DownloadEvent)` | 下载开始/进度/结束 | 下载面板 |
| `PasswordMessage { frame_url, payload }` | 页面经原生消息发起密码查询 | 读取 Keychain 后注入 |
| `RenderProcessTerminated { status }` | 渲染进程死亡 | 显示崩溃页 |
| `HostShortcut { keystroke }` | 页面聚焦时按到宿主快捷键 | 回到 GPUI keymap |
| `FaviconUrls { urls }` | 页面图标变化 | 抓取图标 |
| `WindowOpen { url, features, disposition }` | 页面请求新窗口（已被取消） | 开新标签或忽略 |

- `log_label()` 对 `PasswordMessage` 脱敏，其余用 `Debug`（`lib.rs:171-183`）。
- `WindowOpenDisposition`：`NewForegroundTab` / `BackgroundTab` / `NewWindow` / `Other`（`lib.rs:188-198`）。

## 4. 方法与错误

| 方法 | 语义 |
| --- | --- |
| `initialize` / `shutdown` / `is_ready` | 进程级生命周期；Helper 进程里 `initialize` 不返回 |
| `pump` / `next_pump_in` | 驱动引擎内部工作；返回距下次必须 pump 的时间，`None` 表示无计划工作 |
| `create_browser(tab, parent, bounds, private)` | 创建视图；`private` 选择隔离的内存 profile |
| `navigate / go_back / go_forward / reload / reload_ignore_cache / stop` | 导航 |
| `set_visible / set_focus / resize / close_browser` | 视图显隐、焦点、尺寸、销毁 |
| `find(tab, query, forward, find_next) / stop_finding(tab, keep_selection)` | 页内查找 |
| `set_zoom_level(tab, level)` | Chromium 对数级别 `ln(factor)/ln(1.2)` |
| `execute_script(tab, code)` | 主 frame 执行脚本（阅读视图、密码、诊断） |
| `pause_download / resume_download / cancel_download(file)` | 以**文件路径**为键 |
| `take_events` | 排空事件队列 |

错误（`crates/browser-engine/src/lib.rs:214-226`）：

- `UnknownTab(TabId)` → `tab {0} does not exist`
- `NotInitialized` → `browser engine is not ready`
- `NotImplemented` → `operation is not implemented by this backend`
- `UnknownDownload(String)` → `download {0} is not tracked`
- `Startup(String)` → `browser engine failed to start: {0}`

## 5. Mock 后端

- 不依赖 CEF，导航同步完成并发 `NavigationChanged` + `LoadFinished`（`crates/browser-engine/src/mock.rs:88-108`）。
- 记录每个 tab 的可见性、导航次数、最后脚本、缩放级别，供单测断言（`mock.rs:16-37`）。
- `go_back/go_forward/reload` 与三个下载方法一律返回 `NotImplemented`；`pump` 为空实现（`mock.rs:110-148`）。
- Mock 不会产生下载、弹窗、密码、崩溃、favicon 事件（`mock.rs:245-247`）。
- 已知偏差：`navigate` 对未知 tab 先自增计数再报错（`mock.rs:88-93`）。

## 6. CEF 后端

### 6.1 进程与启动

1. 加载 libcef（注册 `Cr*` 协议）。
2. 给 GPUI 的 `NSApplication` 子类补 `CrAppProtocol` / `CrAppControlProtocol` 与 `isHandlingSendEvent`。
3. 通过该子类创建 NSApp。
4. `cef::initialize`；之后才能创建 browser（`crates/app/src/main.rs:265-286`、`crates/app/src/appkit.rs:39-123`）。

- Helper 进程在 `main` 最开头按 `--type=` 识别，走 `CefEngine::helper_process()`（sandbox 初始化 → 加载 libcef → `execute_process`），不创建 NSApp、不启动 GPUI；失败 `eprintln!("cef helper: {error}")` 后 `exit(1)`（`crates/app/src/main.rs:261-264`、`crates/browser-engine/src/cef_backend/mod.rs:211-224`）。
- 沙箱保持开启，没有 `--no-sandbox` 开关。

### 6.2 视图与焦点

- CEF 视图以 `RuntimeStyle::ALLOY` + `set_as_child` 创建，初始 URL `about:blank`，宽高下限 1（`mod.rs:407-468`）。
- 显示/隐藏直接操作 NSView，绕过 CEF 的 `WasHidden`（对 Alloy 无效）（`platform_view.rs:1-5`、`mod.rs:581-592`）。
- 页面接管键盘时：先 `focus_content` 满足 GPUI action 路由，再 `CefBrowserHost::SetFocus(true)`，并用 `makeFirstResponder` 把 CEF 的 `RenderWidgetHostViewCocoa` 设为 AppKit first responder（`crates/app/src/appkit.rs:136-190`）。
- 页面内白名单组合由 CEF `KeyboardHandler` 消费 → `BrowserEvent::HostShortcut`；宿主另有 `NSEvent` 本地监视器在菜单快捷键之前拦截 `⌘T/W/Q` 等（`handlers.rs:85-113`、`crates/app/src/appkit.rs:199-262`）。

### 6.3 快捷键白名单

- `crates/browser-engine/src/shortcut.rs:60-126` 共 65 条 `(虚拟键, 修饰键, GPUI token)`；修饰键先掩掉 Caps Lock/小键盘位再精确相等；自动重复忽略。
- AppKit 路径只在带 Command 时生效，因此 `ctrl-tab`、`ctrl-shift-tab`、`f5`、`ctrl-m` 只能由 CEF 路径产生（`shortcut.rs:133-164`）。
- 不在白名单的组合一律不消费，留给 Chromium（剪贴板、撤销、页面自定义键）。

### 6.4 消息泵

- `pump` 每次最多执行一次 `do_message_loop_work`；CEF 的 `OnScheduleMessagePumpWork` 更新 deadline（`mod.rs:341-373`）。
- 回退节奏：最近 2 s 内收到过 schedule → 250 ms；从未收到或已超过 2 s → 16 ms（约 60 Hz）（`crates/browser-engine/src/pump.rs:9-35`）。
- 主循环本身是 8 ms 的 GPUI 前台任务，并用 `NSProcessInfo` activity 阻止 App Nap（`crates/app/src/appkit.rs:385-413`）。

### 6.5 下载与命名

- 下载目录由宿主传入；文件名去空后回落 `download`，`/ \ :` 替换为 `_`，重名 ` (1)`…` (999)`，目录不存在则创建（`handlers.rs:227-333`）。
- 下载表按文件路径索引，完成/取消即移除；进度事件不节流、无合并（`handlers.rs:256-293`）。

### 6.6 密码通道

- 页面经 CEF message router 调 `window.minNextPassQuery(...)`；只有主 frame 上报，`frame_url` 取真实 frame URL，页面不能冒充其他站点。
- 引擎同步回空串 `callback.success_str("")`，宿主在后台读 Keychain 后再 `execute_script` 注入（`password_channel.rs:72-94`、`crates/app/src/host_loop.rs:401-427`）。

## 7. 宿主 ↔ 引擎时序

1. UI 产生 `Command` 入 `CommandQueue`，同时唤醒 host loop（`crates/app/src/commands.rs:67-89`）。
2. host loop 每 tick：`pump` → `take_events` → 分发 `HostShortcut` / `FaviconUrls` / `PasswordMessage` / `WindowOpen` / `LoadFinished`，其余交给 `Shell::apply`（`crates/app/src/host_loop.rs:367-500`）。
3. 睡眠时长取 `persist/UI/engine/script` 四个等待的最小值，兜底 60 s（`crates/app/src/host_loop.rs:515-521`）。

## 8. 已知缺口

- 视图回收不在引擎：`BROWSERS` 无上限，只有宿主 `ViewRuntime` 限制 10 个并按 LRU 关闭。
- 事件队列无界；下载进度已改为按文件节流（默认 120 ms，状态变化立即转发），但其余事件（导航、favicon）仍不节流。
- 导航类方法忽略 CEF 返回值，宿主无法区分“已执行”与“被拒绝”；`reload` 不可靠，崩溃后宿主改用 Navigate。
- `shutdown` 是固定 50×4 ms 轮询，不是事件驱动；`CefEngine` 未实现 `Drop`，必须由宿主显式调用。
- 私有标签按标签隔离 request context；从私密页打开的新标签不会继承原页面的 cookie。
- `WindowOpen.features` 注释说是 `window.open` 的 feature 字符串，实际只写 `"scripted"` 或空串。
- 未开 `cef` 或非 macOS 时没有真实后端，只能跑 Mock，trait 无编译期提示。

## 9. 测试

- `crates/browser-engine/src/lib.rs:306-471` 的契约测试覆盖：创建/导航、弹窗只上报、缺失 tab、查找计数、缩放、脚本、可见性、焦点、密码日志脱敏。
- `cargo test -p browser-engine` 15 项通过（2026-11-30）。
- CEF 后端由 CI 单独跑 `cargo clippy -p min-next -p browser-engine --features cef`（`.github/workflows/ci.yml`）。
