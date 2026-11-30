# 架构

Min Next 是 Rust 原生外壳 + CEF/Chromium 网页引擎的桌面浏览器。本文只描述结构与约束；功能覆盖见 [FEATURES.md](FEATURES.md)，构建方式见 [DEVELOPMENT.md](DEVELOPMENT.md)。

## 1. 目标与非目标

目标：

- 用 Rust 实现浏览器外壳与业务逻辑，用 CEF 负责 HTML/CSS/JS、网络、Cookie 与渲染。
- 复刻 Min 的极简交互：单行标签栏、Tasks、地址栏即搜索、键盘优先。
- UI、引擎、存储、搜索可独立测试与替换。
- 以 SQLite 为唯一权威数据源，FTS5 作为首个全文搜索后端。

非目标：

- 自研网页引擎、Chromium 分支、Chrome 扩展生态。
- 云同步、账号体系。
- 在未验证的平台/输入路径上宣称跨平台完成。

## 2. 分层

```mermaid
flowchart LR
  subgraph UI["crates/app（GPUI Kit）"]
    Shell[Shell / 标签 / 任务 / 面板]
  end
  subgraph Engine["crates/browser-engine"]
    Contract[BrowserEngine trait]
    Mock[MockBrowserEngine]
    Cef[CefEngine]
  end
  subgraph Data["crates/storage"]
    DB[(SQLite v10)]
  end
  CEF[(CEF / Chromium)]
  Shell -->|命令 + 事件| Contract
  Contract --- Mock
  Contract --- Cef
  Cef -->|C API / NSView| CEF
  Shell --> Data
```

| crate | 包名 | 职责 |
| --- | --- | --- |
| `crates/app` | `min-next-app` | 窗口、chrome、任务、建议、面板、菜单、快捷键、焦点协调 |
| `crates/browser-engine` | `browser-engine` | 引擎契约、Mock、CEF 后端、CEF→GPUI 快捷键白名单 |
| `crates/storage` | `storage` | SQLite schema、迁移、历史/FTS5、工作区、书签、密码元数据 |

依赖规则：

- `app` 只通过 `BrowserEngine` 使用引擎；`cef`、`objc2` 的平台细节不得穿过契约。
- UI 不写 SQL；所有持久化走 `storage`。
- CEF 回调线程只投递 `BrowserEvent`，状态变更在 GPUI 主线程完成。

## 3. app 模块

| 模块 | 内容 |
| --- | --- |
| `main.rs` | 模块声明、`actions!`、`Shell` 字段、启动与 8 ms 主循环 |
| `types.rs` | 常量、`Command`、`Mode`、`TabInfo`/`Task`、缩放数学、页面捕获区域、标签文本 |
| `platform.rs` | 窗口选项、引擎构造、CEF 视图放置 |
| `shell.rs` | `Shell::new`、全局 action 注册、状态访问、工作区签名/持久化 |
| `tabs.rs` / `tasks.rs` | 标签生命周期/排序、任务操作、关闭标签栈 |
| `chrome.rs` / `render.rs` | 单行标题栏、根布局、页面捕获模式 |
| `view_runtime.rs` | 每标签 CEF 视图：懒创建、显隐、pending URL、resize、LRU 回收 |
| `editor.rs` / `search_panel.rs` | 地址栏提交、bang 解析、建议面板、`!history` / `!bookmarks` |
| `suggestions/` | 插件流水线：calculator、places、top sites、open tabs、bangs、search |
| `newtab.rs` / `favicons.rs` | 新标签页与站点图标缓存 |
| `find.rs` / `palette.rs` / `settings.rs` / `menu.rs` | 查找栏、命令面板、设置、菜单/专注模式 |
| `downloads.rs` / `password.rs` / `reader.rs` | 下载、Keychain 登录、阅读视图 |
| `instant.rs` / `remote.rs` | DuckDuckGo 即时答案与远程补全 |
| `task_sheet.rs` / `bookmarks.rs` | 任务面板、书签标签筛选/编辑 |
| `theme.rs` / `icon.rs` / `appkit.rs` | 系统外观、Dock 图标、NSApp 补丁/焦点/命中测试 |
| `host_keys.rs` / `devscript.rs` | 页面快捷键转发、测试脚本驱动 |

单文件上限 750 行，由 `scripts/verify-m0.sh` 强制。

## 4. 引擎契约

`BrowserEngine`（`crates/browser-engine/src/lib.rs`）是唯一的网页能力入口：

- 生命周期：`initialize`、`shutdown`、`is_ready`、`pump`。
- 视图：`create_browser(tab, parent, bounds, private)`、`set_visible`、`resize`、`set_focus`、`close_browser`。
- 导航：`navigate`、`go_back`、`go_forward`、`reload`、`stop`。
- 页面：`find` / `stop_finding`、`set_zoom_level`、`execute_script`。
- 事件：`take_events()` 返回 `BrowserEvent`。

`BrowserEvent` 覆盖导航状态、加载完成/失败、查找计数、下载、页面密码查询（CEF 原生消息通道）、页面窗口请求、favicon URL，以及页面聚焦时的宿主快捷键。

约束：

- 所有方法在主线程调用；CEF 回调线程不直接触碰 UI。
- `pump` 由 GPUI 的 8 ms 循环驱动，用 `external_message_pump` 进入 Chromium 消息循环。
- `MockBrowserEngine` 不依赖 CEF，导航同步完成，记录可见性/导航次数，供单测使用。

## 5. CEF 集成

### 5.1 进程与启动顺序

macOS 上 CEF 需要 app bundle、framework 与每类子进程一个 Helper。启动顺序固定：

1. 加载 libcef（它会注册 `Cr*` 协议）。
2. 给 GPUI 的 `NSApplication` 子类补上 `CrAppProtocol` / `CrAppControlProtocol` 与 `isHandlingSendEvent`。
3. 通过该子类创建 NSApp。
4. `cef::initialize`；随后才能创建 browser。

Helper 进程在 `main` 最开头用 `--type=` 识别，走 `CefEngine::helper_process()`（sandbox 初始化 → 加载 libcef → `execute_process`），不创建 NSApp、不启动 GPUI。沙箱保持开启，没有 `--no-sandbox` 开关。

### 5.2 视图与合成

- CEF 视图是 NSWindow content view 的**兄弟视图**，位于 GPUI 视图**下方**；CEF 构建使用透明窗口，GPUI 只画 chrome/面板/新标签页。
- 页面区点击由 `appkit::page_hit_test` 决定：`PageCapture` 为 `All` 时整块页面归 GPUI；为 `None` 时穿透到 CEF；为 `Regions` 时只有给出的矩形（查找栏 36 px 条带、下载面板右侧 304 px 条带）留在 GPUI。
- 命令面板、设置、任务面板、菜单、专注提示和新标签页仍是整页捕获。
- 菜单打开时有一个全窗口透明 catcher，点击外部关闭菜单。

### 5.3 焦点

CEF 视图是普通子视图，GPUI 不会为它协调 first responder：

- GPUI 输入框/浮层打开 → `appkit::focus_host_view` 把 GPUI 的 NSView 设为 first responder。
- 页面接管 → 先 `focus_content` 满足 GPUI 的 action 路由，再 `CefBrowserHost::SetFocus(true)`，并用 `makeFirstResponder` 把 CEF 的 `RenderWidgetHostViewCocoa` 设为 AppKit first responder。只调用 `SetFocus` 不够：AppKit 仍把键盘和输入法送给 GPUIView。
- 页面内按下的白名单 Cmd/Ctrl 组合由 CEF `KeyboardHandler` 消费，转成 `BrowserEvent::HostShortcut`，再走 GPUI keymap。
- `RUST_LOG=debug` 下会记录 `focus: page → first responder …` 与 CEF `on_set_focus`/`on_got_focus`，用于核对输入法焦点。
- AppKit 原生菜单会为 `⌘T/⌘W/⌘Q` 注册 key equivalent；CEF 成为 first responder 后菜单 action 到不了 GPUI。`appkit::install_shortcut_monitor` 用 `NSEvent` 本地监视器在菜单处理前拦截这些 Command 组合（以及页面聚焦时的其他宿主键），排队后由泵调用 `host_keys::dispatch`；`⌘T/⌘W/⇧⌘W/⌘Q` 在任何焦点下都拦截。

### 5.4 消息泵

CEF 通过 `OnScheduleMessagePumpWork` 告知下一次工作需要的时间；`CefEngine::pump` 只在到期时调用 `do_message_loop_work`。

部分 release 构建收不到该回调，因此保留兜底泵：

- 最近 2 秒内收到过 schedule → 兜底间隔 250 ms（安全网）。
- 从未收到或已超过 2 秒 → 16 ms（约 60 Hz），保证页面继续加载与绘制。

主循环本身是 8 ms 的 GPUI 前台任务；同时用 `NSProcessInfo` activity 阻止 App Nap 在窗口失焦时挂起浏览器。

### 5.5 视图生命周期

`ViewRuntime` 为每个访问过的标签保留一个 CEF browser：

- 首次激活时创建；切换时只 `setHidden:`，页面状态、滚动位置、前进/后退历史保留。
- 切换/任务恢复时，`activate` 会隐藏**所有其他** live 视图，而不只是上一个 active 视图；否则多个 CEF 兄弟视图叠加时旧页面会盖住新页面。`visible` 集合在创建、切换、导航、关闭和淘汰时同步维护。
- 空白标签不创建可见视图；首次真实导航时才显示。
- 后台标签的 URL 先记为 pending，视图创建后应用一次。
- 主循环每 2 个 tick（约 16 ms）轮询窗口尺寸并同步 frame；NSView 同时设了 autoresizing mask。
- frame 更新后调用 `CefBrowserHost::WasResized()` 与 `NotifyScreenInfoChanged()`，否则 Chromium 的 viewport/合成器不会跟随 AppKit 尺寸。
- 主循环检测 `window.scale_factor()`；显示器切换导致 DPI 变化时强制重发尺寸与 screen info。
- 最多保留 `MAX_LIVE_VIEWS = 10` 个 browser；超出时关闭最久未用的非活动视图，切回时重新导航。
- 渲染进程终止时，`RequestHandler::on_render_process_terminated` 产生 `RenderProcessTerminated` 事件；活动标签显示 “Page crashed” 页，Reload 按已保存 URL 重新导航（终止后的 `reload` 不可靠）。

已知限制：CEF Alloy 在 macOS 上不响应 `WasHidden`，隐藏视图里的定时器/动画仍会运行；内存随访问过的标签增长。

### 5.6 打包

- Bundle 名称必须与主可执行文件一致：`Min Next` + `Min Next Helper{, (GPU), (Renderer), (Plugin), (Alerts)}.app`。只改 Helper 名字会让 Chromium sandbox 拒绝启动。
- 主二进制只在 `Contents/MacOS/Min Next` 一份；每个 Helper 放 `min-next-helper` 薄启动器（只加载 libcef 并 `execute_process`），五个之间硬链接。与 Chrome 相同：Helper 文件很小，浏览器代码只有一份。
- `bundle-macos-app.py` 裁剪 CEF：只留 `en` / `zh_CN` / `zh_TW` / `zh_HK` 语言包，移除 SwiftShader；release 约 279 MB，其中 CEF 约 263 MB。
- 未签名、未公证；Gatekeeper 会在其他机器上警告。

## 6. 数据

schema v10，迁移按 `PRAGMA user_version` 递增：

| 表 | 用途 |
| --- | --- |
| `history` | URL 唯一、`visit_count`、标题、最近访问时间 |
| `history_fts` | FTS5 外部内容索引，触发器保持同步 |
| `tasks` / `tabs` | 任务与标签工作区（顺序、选中、私密标记、折叠、创建时间） |
| `closed_tabs` | 任务级关闭标签栈 |
| `bookmarks` | URL、标题、`tags` JSON 数组 |
| `passwords` | origin / username 元数据；密码本体在 Keychain |
| `meta` | 设置与 schema 辅助键值 |

原则：

- SQLite 是权威源；索引可重建。
- 迁移只向前，启动时检查版本；高于当前版本则拒绝打开。
- 私密标签不写历史/书签/密码，不取 favicon。
- 工作区在状态变化后按签名去重保存。

## 7. 搜索与建议

建议面板是一条插件流水线（`crates/app/src/suggestions/`），按序合并、按 URL 去重、直到填满：

1. 计算器
2. 历史（FTS5 前缀，bm25）
3. 书签（LIKE）
4. 常用站点（仅空查询，按 `visit_count`）
5. 已打开标签
6. 内置 bang / 自定义 bang
7. 网页搜索行

搜索引擎由设置 `search_engine` 选择（DuckDuckGo / Google / Bing / Baidu），搜索行与地址栏共用 `SearchEngine::search_url`；即时答案与远程补全只在 DuckDuckGo 下启用。

远程补充：

- DuckDuckGo 即时答案：≥4 字符、非 URL、非 `!`、非私密标签；180 ms 去抖，代际号丢弃过期响应。
- DuckDuckGo 补全：非空、非 `!`、非私密；150 ms 去抖；仅当本地结果 ≤3 行时补最多 3 行。

地址栏输入由 `suggestions/url.rs` 按 Min `urlParser.js` 判定：保留 scheme、公共后缀/`localhost`/IP 视为 URL、HTTP 仅在 Min 的 HTTPS 升级名单内升级、其余转搜索；PSL 由 `psl` crate 提供，升级名单来自 Min。

`SearchBackend` 目前没有独立 trait；历史查询封装在 `Storage::suggest`，FTS5 之上可通过替换该实现迁移到 Tantivy。

## 8. 隐私与安全

- 私密标签使用独立的内存 CEF request context，同一次运行内共享，退出丢弃。
- Apple Passwords 的凭据不能直接读取：`ASAuthorizationPasswordProvider` 需要逐站点 `com.apple.developer.associated-domains` entitlement 与网站 AASA 文件，通用浏览器无法满足；系统 Passwords 只提供 UI 深链。Min Next 因此继续使用自己的 Keychain 条目。

页面发起的密码提交经 CEF 原生 message router（`window.minNextPassQuery`）传给宿主；origin 取自发送 query 的 frame 自身 URL，页面不能冒充其他站点。

- 密码只经 `security` CLI 写入登录 Keychain；进程参数不出现明文。
- 没有遥测、账号或云同步。

## 9. 关键决策

| 决策 | 选择 | 理由 / 代价 |
| --- | --- | --- |
| UI 层 | GPUI Kit 0.11 | 单一 GPUI 发行版，带组件与焦点/浮层基础设施；混用其他 GPUI 发行版会产生不兼容类型。Windows/Linux 未验证。 |
| 网页引擎 | CEF / Chromium | 不重写引擎，保留 Chromium 兼容性；代价是 279 MB 发行包和平台集成复杂度。 |
| 嵌入方式 | 原生子视图（非 OSR） | 直接获得输入/IME/滚动/GPU；代价是视图层级与坐标由 AppKit 管理。 |
| 存储 | SQLite + FTS5 | 事务一致、单文件、无外部服务；全文搜索后端保留替换空间。 |
| 标签保活 | 每标签一个 CEF view | 切换保留页面状态；代价是内存与后台 CPU。 |
| 快捷键转发 | CEF `KeyboardHandler` 白名单 → GPUI action | 页面聚焦时仍能执行宿主命令；白名单需与 keymap 同步维护。 |

## 10. 已知结构性风险

- 后台视图不节流，多标签内存/电耗高于 Min；当前只有 10 个视图的 LRU 上限。
- 页面区与 GPUI 的分层依赖透明窗口和 `hitTest:` 覆盖；阴影/合成效果仍缺像素级验收。
- 点击区域按固定 36 px/304 px 计算；改变查找栏或下载面板尺寸时必须同步 `page_capture_regions`。
- 添加快捷键时必须同时更新 GPUI keymap 与 `shortcut.rs` 白名单，否则页面聚焦时失效。
- 平台项（输入法、DPI、滚动、进程崩溃恢复）尚未完成 macOS 验收，Windows/Linux 完全未构建。
