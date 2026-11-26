# Min-Next：技术设计文档

> **文档路径：** `docs/TECHNICAL_DESIGN.md`
> **项目代号：** Min-Next（仓库 `min-next`，应用包 `min-next-app`；早期文档使用过 Min-Rust / `min-rust-app` 名称）
> **文档版本：** 0.3.5
> **状态：** 设计基线 / M0 前置方案。技术方案已确定，关键原生集成待原型验证；本文不代表 CEF 已完成嵌入或三平台构建已经通过。
> **状态来源：** M0 的验证结果与完成情况以 `docs/M0-CHECKLIST.md` 为准，本文只描述设计与当前实现位置。
> **更新：** 2026-11-26。新增前端复刻 Min Browser 的规范（§4.6）；接口与 CEF 后端落地（§5.1、§5.2）；`storage` schema v2：历史库 + FTS5，搜索建议改为插件流水线（§6、§7）；任务模型与任务覆盖层落地，并持久化到 storage schema v4，补齐任务搜索/重命名/折叠/日期，新增菜单与专注模式，书签表与书签建议，计算器与内置 bangs 插件，私有标签、任务级关闭历史与跨任务拖标签，私有标签改用隔离的 CEF request context，关闭历史栈持久化、拖放支持插入位置，新增命令面板、原生菜单栏与极简设置（§4.6、§5.1、§6、§7）；更新目录与依赖（§9.1、§11）。UI 基础设施采用 [Longbridge GPUI Kit](https://github.com/longbridge/gpui-kit)；浏览器内核仍由独立的 CEF/Chromium 层提供。
> **目标平台：** macOS、Windows、Linux
> **核心原则：** Rust 优先、原生 UI、成熟网页引擎、极简交互、模块化架构

---

## 1. 项目概述

### 1.1 项目目标

使用 Rust 构建跨平台、轻量、极简、注重隐私的桌面浏览器，交互风格参考 Min Browser。

项目不重新实现 HTML、CSS 和 JavaScript 引擎，而是使用 Chromium Embedded Framework（CEF）提供网页渲染能力，以降低开发独立浏览器引擎的复杂度。

主要目标：

- 用 Rust 构建面向 macOS、Windows、Linux 的极简桌面浏览器。
- 使用 GPUI Kit 提供应用窗口、基础交互和可复用 UI 组件，避免在项目内从零实现所有控件。
- 使用 Rust 实现浏览器业务逻辑。
- 使用 CEF / Chromium 负责网页解析、布局、JavaScript、网络栈、Cookie 和网页渲染。
- 通过稳定的 `BrowserEngine` 接口隔离 CEF 的 C/C++ ABI、平台差异与生命周期。
- 使用 SQLite 保存书签、历史记录、设置和会话元数据；第一阶段全文检索使用 SQLite FTS5。
- 为全文搜索设计可替换后端，必要时迁移至 Tantivy。
- 让 UI、浏览器内核、持久化与搜索可以分别测试、替换和迭代。
- 支持 macOS、Windows、Linux。
- 优先还原 Min 的极简界面、标签管理、Tasks、快捷键、搜索与隐私功能。

### 1.2 非目标

第一阶段（M0）不实现：

- 自研 HTML/CSS/JavaScript 引擎。
- 完整兼容 Chrome 扩展生态。
- Chromium 内核的深度修改。
- 云同步、账号体系。
- 自动化网页代理、复杂插件市场。
- 完整浏览器、扩展系统与广告拦截。
- 与原版 Min 的所有细节完全一致。

同时：

- 不把 GPUI Kit 当作网页渲染引擎；它只负责原生桌面 UI。
- 不在未经验证的情况下承诺 CEF 与 GPUI 的原生窗口嵌入、输入法、GPU 合成和多进程生命周期已可用。
- 不在 M0 同时引入多个 UI 框架或同时维护多个搜索后端。

### 1.3 项目成功标准

1. 可以在三个目标平台构建和运行。
2. 能正常访问现代 HTTPS 网站。
3. 标签、地址栏、导航和窗口交互稳定。
4. 历史记录、书签、会话恢复可靠。
5. UI 与网页渲染层相互独立。
6. CEF 升级不会迫使业务模块大面积重写。

---

## 2. 技术决策记录

| 层级         | 选定方案                     | 决策                                             |
| ------------ | ---------------------------- | ------------------------------------------------ |
| 编程语言     | Rust                         | 确定                                             |
| 桌面 UI      | GPUI Kit（`gpui-kit` 门面）  | 确定，Windows 支持为关键验证项                   |
| 网页引擎     | CEF / Chromium               | 确定                                             |
| CEF 绑定     | 独立 Rust FFI 封装           | 候选 `tauri-apps/cef-rs` 冒烟测试通过（macOS arm64，CEF 156.0.31），未定案 |
| 主数据库     | SQLite                       | 确定                                             |
| 数据访问     | rusqlite（bundled）          | 确定                                             |
| 初期全文搜索 | SQLite FTS5                  | 确定                                             |
| 后续全文搜索 | Tantivy                      | 预留                                             |
| 序列化       | serde                        | 确定                                             |
| 日志         | tracing                      | 确定                                             |
| 异步运行时   | Tokio，按需使用              | 确定方向                                         |
| 构建系统     | Cargo + CMake / 原生构建工具 | 确定                                             |
| CI           | GitHub Actions               | 建议                                             |
| 打包         | 平台专用打包流程             | 确定                                             |

### 2.1 GPUI 的跨平台风险

GPUI 是 Zed 使用的 Rust GPU 加速 UI 框架，但其 API 仍处于演进阶段。当前文档对 macOS、Linux 的支持较明确，Windows 支持情况需要以实际选定版本和源码为准。

因此，**Windows 是项目的架构准入条件之一**。在正式开发前，必须确认同一套 UI 代码能够在三个平台构建。如果无法满足，应该先评估维护 Windows 支持补丁的成本，再决定继续使用 GPUI 还是引入平台 UI 适配层。

不得默认认为 GPUI 已经在所有目标平台具备同等成熟度。

### 2.2 CEF 的集成策略

CEF 使用 C/C++ API，具备多进程架构。macOS 需要特别处理 Helper App、应用包结构和子进程启动。

建议采用：

- Rust 业务代码不直接调用大量 CEF 原始接口。
- 将 CEF API 封装在独立的 `browser-engine` crate 中。
- UI 层仅依赖抽象后的浏览器接口。
- CEF 回调通过事件通道传递给业务层。
- 明确管理 CEF 线程、窗口生命周期、引用计数和进程退出。

CEF 的具体 Rust 绑定、GPU 合成方案和 GPUI 窗口集成方式，都必须通过最小原型确认。

---

## 3. 系统总体架构

```mermaid
flowchart TB
    UI["app / GPUI Kit UI<br/>地址栏 · 标签页 · 命令面板 · 书签/历史 · 设置"]
    APP["application services<br/>NavigationService · TabService · HistoryService<br/>BookmarkService · SettingsService · SearchService"]
    ENGINE["browser-engine<br/>BrowserEngine trait · CEF adapter / event bridge<br/>process & profile lifecycle"]
    STORE["storage<br/>SQLite repositories · migrations · FTS5"]
    CEF["CEF / Chromium subprocesses<br/>network · DOM · JS · layout · compositing · cookies"]
    SEARCH["SearchBackend<br/>SqliteFtsBackend"]
    TANTIVY["Tantivy - optional"]
    PRIVACY["Privacy / Filter Engine"]
    DOWNLOAD["Download Manager"]
    PLATFORM["Platform Services"]

    UI -->|应用命令 / UI 状态| APP
    APP --> ENGINE
    APP --> STORE
    APP --> SEARCH
    APP --> PLATFORM
    ENGINE -->|CEF API / platform bridge| CEF
    ENGINE --> PRIVACY
    ENGINE --> DOWNLOAD
    SEARCH -. Optional backend .-> TANTIVY
```

> 隐私过滤、下载管理在第一阶段不进入 M0 交付，图中标注为后续模块。

### 3.1 分层原则

**UI 层（`app`）**

只负责呈现状态、处理用户输入和发出命令，不直接执行 SQL，不直接调用 CEF FFI。

**应用层（`application-services`）**

负责标签状态、导航流程、快捷键、窗口状态以及各个模块之间的协调。

**引擎适配层（`browser-engine`）**

封装浏览器实例、CEF 生命周期、导航事件、请求拦截、下载回调与网页事件。

**数据层（`storage`）**

通过 Repository 接口访问 SQLite，避免 UI 或业务模块依赖具体 SQL 实现。

**搜索层**

统一定义索引、搜索、删除和重建接口，允许从 FTS5 切换到 Tantivy。

**平台层**

处理菜单、窗口、快捷键、文件选择器、下载路径、系统代理、通知和平台特有功能。

### 3.2 关键边界

1. **GPUI Kit 不依赖 CEF 细节。** UI 通过应用服务和 `BrowserEngine` 抽象发出导航、前进、后退、刷新、停止等命令。
2. **CEF 细节只存在于 `browser-engine`。** CEF 句柄、回调、进程消息、平台窗口句柄和 FFI 类型不能泄漏到 `app` 或数据库模块。
3. **事件回到 UI 必须遵守 GPUI 线程模型。** CEF 回调通常发生在 CEF 自己的线程/进程中；通过事件桥转换成自有事件，再投递到 GPUI 的主线程或受支持的异步更新机制，不能直接在 CEF 回调里修改 UI 实体。
4. **网页内容与原生 UI 分开。** 地址栏、标签栏、菜单、对话框由 GPUI Kit 绘制；网页由 CEF 绘制。两者之间只通过明确的尺寸、焦点、输入、导航和生命周期协议交互。
5. **存储通过 repository/service 访问。** UI 不直接拼 SQL；数据库结构变化必须经迁移脚本完成。

---

## 4. UI 技术选择：GPUI Kit

项目使用 [longbridge/gpui-kit](https://github.com/longbridge/gpui-kit) 作为 GPUI 应用层入口，而不是在新项目中同时混用 `gpui-kit`、`gpui-ce` 和直接引入的另一套 GPUI 依赖。

GPUI Kit 的 README 将其描述为建立在 GPUI 之上的桌面应用框架，并通过 `gpui-kit` 门面整合匹配版本的 GPUI、`gpui-base`、`gpui-component` 和默认图标资源。其组件层提供可直接使用的控件；基础层提供焦点、状态、覆盖层、虚拟列表等可复用交互基础。具体 API 和版本以项目实际锁定的 crate 版本为准。

### 4.1 依赖策略

在 UI crate 中统一使用一个入口依赖，并在实现阶段根据 GPUI Kit 当前发布版本固定版本号：

```toml
[dependencies]
gpui-kit = "0.11"
```

当前状态（2026-11-26）：`crates/app/Cargo.toml` 声明 `gpui-kit = "0.11"`，`Cargo.lock` 解析为 `0.11.0`（同时锁定 `gpui-base 0.11.0`、`gpui-component 0.11.0`），已在 macOS（arm64）通过 `cargo check`、`cargo test` 并能启动应用；Windows / Linux 尚未验证。后续仍应：

- 检查 [GPUI Kit README](https://github.com/longbridge/gpui-kit) 与对应版本文档；
- 提交 `Cargo.lock`，避免不同开发机解析到不一致的依赖组合；
- 统一从 `gpui_kit` 导入框架类型与组件，避免重复拉入不匹配的 GPUI 版本；
- 按需启用功能，避免为了暂时不用的编辑器、语法高亮或其他重型组件扩大依赖面；
- 在 macOS、Windows、Linux CI 分别验证依赖编译与窗口启动。

**迁移状态：** M0 骨架已从 `gpui-ce` / `gpui_ce_platform` 占位切换到 GPUI Kit 入口（2026-10-27 锁定 `gpui-kit 0.8.1`，2026-11-26 升级并锁定 `0.11.0`），应用入口改为 `gpui_kit::application().run` + `gpui_kit::init` + `gpui_kit::open_window`。不要再引入第二套 GPUI 运行时依赖来“兼容”旧代码；后续升级按所选版本的 API 调整应用初始化、窗口创建、组件导入和图标资源设置。

### 4.2 使用范围

适合优先使用现成组件的部分：

- 按钮、输入框、弹出菜单、对话框、工具提示；
- 命令面板、列表、设置页、书签和历史记录视图；
- 统一的主题、键盘焦点、无障碍语义和交互状态。

需要由浏览器应用自行设计或验证的部分：

- 极简地址栏和标签页的视觉与键盘交互；
- 浏览器快捷键、全局命令分发和标签页状态机；
- CEF 网页区域的嵌入、焦点转移、IME、滚轮/触控板、缩放和拖放；
- 原生窗口尺寸变化与网页视口同步。

不要假设 GPUI Kit 已经提供 CEF 集成。GPUI Kit 是原生 UI 层，与浏览器引擎是两个独立系统。

### 4.3 主要组件

- `BrowserWindow`：主窗口和整体布局。
- `Titlebar`：自定义标题栏行，承载窗口拖拽区与（macOS）交通灯内嵌位。
- `TabBar`：标签页显示与切换。
- `AddressBar`：地址输入、搜索和导航。
- `CommandPalette`：命令搜索与快捷键操作。
- `TaskSwitcher`：任务组切换。
- `FocusMode`：减少界面干扰。
- `SettingsView`：浏览器设置。
- `HistoryView`：历史记录与搜索。
- `BookmarksView`：书签管理。

### 4.4 状态管理原则

- UI 状态由应用状态统一驱动。
- 用户输入通过命令发送给应用层。
- CEF 回调转换为平台无关事件。
- 不允许 CEF 线程直接修改 UI 状态。
- 对频繁事件进行合并，避免页面标题或加载状态更新造成无意义的重绘。

### 4.5 设计验收

- 键盘优先操作。
- 地址栏可以通过快捷键聚焦。
- 标签切换不要求鼠标操作。
- Focus Mode 可以快速进入和退出。
- 浏览器界面不因网页导航而重建整个窗口。
- 窗口缩放和高 DPI 下布局稳定。
- 标题栏与系统窗口按钮共用同一行：macOS 使用透明标题栏（`appears_transparent`）+ `traffic_light_position`，头部行左侧预留交通灯内嵌宽度，其余区域设为 `WindowControlArea::Drag` 可拖拽。
- Windows / Linux 在 M0 保留原生窗口装饰，头部内边距按平台区分；自定义窗口按钮属于后续工作，不得在未实现按钮的情况下隐藏原生装饰。

### 4.6 前端复刻 Min Browser

前端目标不是做一个“类似浏览器的界面”，而是**复刻 Min Browser 的界面与交互**：布局、层级、留白和操作方式都以 Min 为基准；能用现成组件就不自绘，能用原生 macOS 能力就不模拟。

**布局（单行标题栏，36 px；度量取自 Min 的 `css/tabBar.css`）**

1. 标题栏只有一行，高 36 px；macOS 交通灯内嵌左侧（留 75 px，与 Min 的 `--control-space-left` 一致）。整行为窗口拖拽区（`WindowControlArea::Drag`）。
2. 标签模式（默认）：交通灯之后是 32 px 的后退按钮（可前进时再出现前进按钮）+ 平铺标签。标签 `flex_1` 均分、最小 125 px（激活标签最小 168 px）、无最大宽度；激活标签是白色上的 6% 黑（`#f0f0f0`），非激活透明、hover 为 3% 黑；Min 默认不画标签分隔线；标题 14 px，加载中结尾加「…」；关闭按钮只在 hover 出现。右侧固定 36 px 的「+」「≡」。
3. 搜索模式（Cmd+L / Cmd+K、点击「≡」或新建标签、点击激活标签进入）：地址/搜索输入框覆盖标签区域，**无边框、无背景框**，16 px 字号（Min 的编辑器是覆盖在标签上的无框输入，标签淡出为 0）。下方浮出白色建议面板：行高 40 px、14/15 px 文本，插件顺序为历史（FTS5）→ 打开的标签 → 搜索行，第一条页面结果生成预览卡。回车导航并回到标签模式，Esc 取消，点击页面区域也关闭。
4. 任务覆盖层（Shift+Cmd+E 或右上「≡」）：全窗口白底；顶部模拟导航栏内居中 450 px 任务搜索框（过滤任务与标签），右端「≡」关闭。每个任务一行：折叠箭头 + 名称（点击就地重命名，回车提交、Esc 取消）+ 日期（`YYYY-MM-DD`）+ 垃圾桶；折叠后隐藏标签行。标签行标题左、URL 右，点击切到该任务并激活该标签；底部通栏「New Task」。Esc 关闭。
5. 菜单（右上「⋯」，始终可见）：New Tab / New Task / Reload / Focus Mode（勾选态）/ Quit Min-Next，右对齐浮层，Esc 或再次点击关闭。
6. 命令面板（Cmd+E 或菜单「Command Palette」）：居中 520 px 浮层，顶部输入框实时过滤命令（新建标签/私有标签/任务、关闭标签、书签、下载、阅读视图、刷新、任务面板、专注模式、全屏、上/下任务、上/下标签、退出），↑/↓ 移动高亮行（环绕）、回车执行选中行，点击行执行；Esc 关闭；行内显示快捷键。
7. 专注模式（菜单中的复选框）：隐藏后退/前进、「+」与任务按钮，保留菜单与标签；尝试新建标签/任务、恢复标签、切换任务或打开任务面板时弹出提示框（对齐 Min `focusMode.js` 的 `warn()`）。标签关闭、导航、地址栏仍可用。
8. 原生 macOS 菜单栏（`App::set_menus`）：Min-Next（Settings…、Quit）、File（New Tab / New Private Tab / New Task / Bookmark / Reload / Close Tab / Command Palette / Settings…）、View（Task Sheet、Focus Mode 勾选）；专注模式切换后重建菜单以更新勾选态。
9. 设置（Cmd+, 或菜单）：居中 460 px 卡片，含「Record browsing history」开关（存 `meta.record_history`，关闭后不写历史）与「History entries: N」+ Clear History（清空 `history`，FTS 触发器同步）。
10. 网页区域：标题栏以下全部交给 `BrowserEngine`（CEF 子视图），GPUI 不在其上绘制内容。

**组件策略**

- 优先使用 `gpui_kit::component`（gpui-component）的现成控件：`Input` / `InputState`、`Button`、`Icon`、`List`、`Command`、`Dialog`、`Popover`、`Scrollable`、`Tab` 等；通过主题 token 统一外观，不复制其内部实现。
- 原生 macOS 能力：透明标题栏 + `traffic_light_position`、`WindowControlArea::Drag`、系统菜单与快捷键、`NSVisualEffect` 材质（侧栏 / 浮层）、系统分享与通知。
- 自绘范围仅限浏览器特有控件：标签胶囊、搜索结果行、任务组切换器。

**交互基线**

交互以 Min Browser 的实际源码为准，逐条对照见 `docs/MIN-INTERACTION.md`（基于 `minbrowser/min` revision `ef39979`）。快捷键表直接照搬 `js/util/keyMap.js`；标签点击/中键关闭/悬停显示关闭按钮来自 `js/navbar/tabBar.js`；编辑框全选、空查询出建议、回车/esc 行为来自 `js/navbar/tabEditor.js`；新建标签进入编辑模式来自 `js/browserUI.js`。与 Min 的已知偏差（无任务、无专注模式、无历史/书签建议、无拖动排序与滚轮关闭、无页面点击关闭编辑框）在同一文档中标注为未做。

**功能路线（对齐 M1 / M2）**

- M1：多标签（新建 / 切换 / 关闭、拖动排序、关闭撤销）、地址栏 URL/搜索判定与补全、前进 / 后退 / 刷新 / 停止、加载状态、标题同步、错误页。
- M2：任务组（已实现模型/覆盖层/快捷键/持久化/搜索/重命名/折叠/日期）、菜单与专注模式（隐藏动作按钮 + 阻止建标签/切任务并提示，含原生菜单栏）、命令面板（基础版）、快捷键体系、极简设置（记录历史开关 + 清空历史）。

**当前实现（2026-11-26，第二轮）**

- 已有：单行标题栏；平铺标签（点击激活标签进入编辑、中键关闭、滚轮关闭、拖动排序、悬停显示关闭按钮、加载态「…」）；后退按钮；地址/搜索栏按需浮现（Cmd+L / Cmd+K，全选当前 URL）；建议面板（空查询列出打开的标签，有查询时匹配 URL/标题 + 搜索行 + 预览卡）；`gpui-component` 的 `Input`；URL/搜索判定；Min 键位表（Cmd+1–9、Shift+Cmd+9、Ctrl+Tab / Ctrl+Shift+Tab、Option+Cmd+←/→、Shift+Cmd+[/]、Shift+Cmd+T、Cmd+←/→、Cmd+R/F5、Esc）。
- 缺口：私有会话为单次运行共享（不是每窗口/每任务独立 profile，也没有私有下载记录清理）；隐私、搜索引擎等菜单/设置项、深浅色切换、favicon、标签关闭动画（清单见 `docs/MIN-INTERACTION.md`）。网络即时答案、远程搜索补全、bang 自动补全/自定义 bang/使用频次排序、任务命令 bang、命令面板、原生菜单栏、专注模式说明与全屏均已接入（见 §7）。
- 引擎侧限制：每个访问过的标签保留一个 CEF 视图，切换只显隐 NSView（页面状态/历史保留）；隐藏视图不节流，视图数量没有上限；窗口 resize 每 8 tick 轮询并同步到 NSView，但画面与 DPI 尚未人工确认。

**视觉 token（当前实现值）**

页面与标题栏 `#ffffff`、激活标签 `#f0f0f0`（白色上 6% 黑）、悬停 `#f8f8f8`（3% 黑）、底边 `#ececec`（7.5% 黑）、正文 `#000000`、次要文字 `#6f6f74`；标题栏 36 px；标签 14 px（激活最小 168、其他 125）；地址编辑器 16 px；建议面板行高 40 px、15 px 文本、左内边距 52 px。调色板已统一收敛到 `app/src/theme.rs`：跟随 macOS 外观实时切换（深色页面 `#1e1e20`、标题栏 `#252527`、正文 `#f2f2f2` 等），gpui-component 通过 `Theme::change` 同步，CEF 预绘制背景同色；未提供应用内 light/dark/auto 开关。

应用图标（C 方案「玻璃」）：Big Sur 网格（1024 画布内 824 px 圆角方形、185 px 圆角），深海军蓝到电光蓝的对角渐变底（`#062a63` → `#0a5fc9` → `#123a9e`），左上有一抹青色辉光；前景是一整块毛玻璃面板即标签带，内含两枚透明度递减的嵌套标签与两条内容占位条，均为半透明白加亮边。母版为 `assets/icons/min-next.svg`（深色）与 `assets/icons/min-next-light.svg`（浅色，同一几何换成浅底），`scripts/generate-icons.sh` 生成两套 PNG（16–1024）、`.icns`，并同步 `assets/icons/AppAssets.xcassets` 里的副本。打包时 `scripts/bundle-macos-app.py` 用 `actool` 把该目录编译为 `Contents/Resources/Assets.car`（另有 `AppIcon.icns`），写入 `CFBundleIconFile = AppIcon` 与 `CFBundleIconName = AppIcon`：`AppIcon` 提供 Finder/Get Info 用的十个经典槽位，`CFBundleIconName` 让 Dock 从 `MinNextIcon*` 图像集中取浅色/深色调色板对应的那套。未打包运行由 `crates/app/src/icon.rs` 按当前 `effectiveAppearance` 设置 Dock 图标并监听外观变化。注意：本机 Xcode 27 的 `actool` 会把「同一 imageset 内、跨多个尺寸」的 appearance 槽位判为 unassigned 并静默丢弃（退出码仍为 0），因此每个尺寸单独一个 imageset，且打包脚本把任何 unassigned 警告视为失败。

---

## 5. 浏览器引擎与 CEF 集成

浏览器引擎是整个项目最重要的隔离边界。建议首先定义平台无关的接口，再由 CEF 实现它。

### 5.1 抽象接口

`browser-engine` 对上层只暴露项目自有类型，接口覆盖：

- `initialize` / `shutdown`：CEF 全局生命周期；
- `create_view` / `close_view`：创建、关闭一个浏览上下文；
- `navigate`、`go_back`、`go_forward`、`reload`、`stop`；
- `resize`、`set_visible`、`set_focus`、`send_key_event`、`send_mouse_event`、`send_wheel_event`；
- 订阅 `LoadingStateChanged`、`AddressChanged`、`TitleChanged`、`LoadError` 等事件；
- 查询最小化的导航状态，如 URL、标题、加载中、能否前进/后退。

```rust
pub type TabId = u64;

pub struct NavigationState {
    pub url: String,
    pub title: String,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub is_loading: bool,
}

pub enum BrowserEvent {
    NavigationChanged { tab_id: TabId, state: NavigationState },
    LoadFinished { tab_id: TabId },
    LoadFailed { tab_id: TabId, message: String },
    /// 页面持有键盘焦点时按下的宿主快捷键（GPUI 风格 token，例如 "cmd-t"）。
    HostShortcut { keystroke: String },
}

pub enum BrowserError {
    UnknownTab(TabId),
    NotInitialized,
    NotImplemented,
    Startup(String),
}

pub struct ParentView(*mut std::ffi::c_void); // macOS: NSView*，构造需 unsafe
pub struct ViewRect { pub x: i32, pub y: i32, pub width: i32, pub height: i32 }

pub trait BrowserEngine {
    fn initialize(&mut self) -> Result<(), BrowserError>;
    fn shutdown(&mut self);
    fn is_ready(&self) -> bool;
    fn pump(&mut self);
    fn create_browser(
        &mut self,
        tab_id: TabId,
        parent: ParentView,
        bounds: ViewRect,
        private: bool,
    ) -> Result<(), BrowserError>;
    fn navigate(&mut self, tab_id: TabId, url: &str) -> Result<(), BrowserError>;
    fn go_back(&mut self, tab_id: TabId) -> Result<(), BrowserError>;
    fn go_forward(&mut self, tab_id: TabId) -> Result<(), BrowserError>;
    fn reload(&mut self, tab_id: TabId) -> Result<(), BrowserError>;
    fn stop(&mut self, tab_id: TabId) -> Result<(), BrowserError>;
    fn find(&mut self, tab_id: TabId, query: &str, forward: bool, find_next: bool)
        -> Result<(), BrowserError>;
    fn stop_finding(&mut self, tab_id: TabId, keep_selection: bool) -> Result<(), BrowserError>;
    fn set_zoom_level(&mut self, tab_id: TabId, level: f64) -> Result<(), BrowserError>;
    fn set_focus(&mut self, tab_id: TabId, focused: bool) -> Result<(), BrowserError>;
    fn set_visible(&mut self, tab_id: TabId, visible: bool) -> Result<(), BrowserError>;
    fn close_browser(&mut self, tab_id: TabId) -> Result<(), BrowserError>;
    fn resize(&mut self, tab_id: TabId, bounds: ViewRect) -> Result<(), BrowserError>;
    fn take_events(&mut self) -> Vec<BrowserEvent>;
}
```

接口使用 Rust 自有的 `NavigationState`、`BrowserEvent`、`BrowserError` 等类型，不直接返回 CEF 的原始结构体或指针。以上代码块与 `crates/browser-engine/src/lib.rs` 当前内容一致。

**当前实现状态（2026-11-26 更新）：**

已实现：

- `initialize` / `shutdown` / `is_ready` / `pump` 生命周期；`pump` 由宿主在 UI 线程调用，但 CEF 用 `OnScheduleMessagePumpWork` 给出下次期限，只有到期才执行 `do_message_loop_work()`（空闲实测 ~8.5 次/秒，原固定轮询 ~125 次/秒）。
- `create_browser(tab_id, parent, bounds, private)`：把浏览器挂到宿主视图；`private` 要求后端使用隔离的临时 profile（CEF：内存 request context）。
- `set_visible(tab_id, visible)`：隐藏/显示常驻视图而不销毁（CEF：`BrowserHost::window_handle` 取 NSView，`setHidden:`；显示前 `addSubview:` 置顶）；`resize(tab_id, bounds)` 直接设置 NSView frame，创建时另加 `NSViewWidthSizable | NSViewHeightSizable`。
- `take_events` 同步取事件队列（`NavigationChanged` / `LoadFinished` / `LoadFailed` / `FindResult` / `HostShortcut`），不在 CEF 回调里直接触碰 UI。
- `find` / `stop_finding`（CEF `FindHandler`，只转发 final update）、`set_zoom_level`（线性 factor 由 UI 保存，引擎接收 Chromium 的对数 level）与 `set_focus`（GPUI 输入框与页面之间交接键盘焦点）。
- 页面聚焦时的宿主快捷键：CEF `KeyboardHandler::on_pre_key_event` 按 `shortcut.rs` 白名单消费 Cmd/Ctrl 组合（自动重复忽略，剪贴板/撤销/Esc 放行），以 `HostShortcut` 事件回到 `host_keys.rs`，用 `Keystroke::parse_with_os` + `dispatch_keystroke` 走 GPUI keymap。端到端按键投递未验证（无法合成系统按键）。
- `MockBrowserEngine`（默认后端）与 `CefEngine`（`--features cef`，macOS）两套实现；CEF 后端包含 URL/标题/加载状态回调、前进后退刷新停止、关闭、退出清理。
- CEF 初始化约束：先加载 libcef（其内部注册 `Cr*` 协议）→ 给 GPUI 的 `GPUIApplication` 运行时补 CEF 协议与方法 → 通过它创建 NSApp → `cef::initialize`（`external_message_pump`）。helper 子进程在 `main` 最前面走 `helper_process()` 并立即退出，不初始化 NSApp/GPUI。

尚未实现 / 未验证：

- 鼠标、滚轮事件的显式转发（键盘宿主快捷键已转发；鼠标/滚轮仍由 AppKit 直接投递，尚未验证焦点与 IME）。
- 隐藏视图节流（常驻视图已有 LRU 上限 10，但后台定时器仍继续运行；无 Chromium freeze API）。
- DPI 变化通知（resize 已接线，缩放倍率未单独处理）。
- profile 生命周期与多窗口。

线程模型与事件桥已确定为“主线程轮询 + 同步队列”，CEF 回调始终在主线程执行。

### 5.2 网页渲染与嵌入方案

M0 必须对比两条路径，并以实际可运行的原型作决定：

- **原生子窗口嵌入：** 由 CEF 创建/管理原生浏览器子窗口，GPUI 负责其周围的工具栏和布局。优点是更接近 CEF 常规窗口渲染路径；风险是不同平台的窗口层级、裁剪、焦点、DPI、窗口重绘与 GPUI 布局同步。
- **Windowless / Off-Screen Rendering（OSR）：** CEF 提供渲染缓冲，由应用合成到网页区域。优点是网页区域可能更容易融入统一布局；风险是纹理上传、帧调度、输入法、文本选择、光标、拖放、IME、GPU 加速与高 DPI 的实现复杂度明显更高。

不要仅凭文档或某个平台的演示决定路线。OSR 会增加纹理传输、GPU 合成、输入事件映射和高 DPI 处理的复杂度，因此不应默认选择，除非原生嵌入不可行或无法达到设计要求。M0 先验证最小可行路径，并记录三平台结果；若原生子窗口路径在某平台不可接受，再评估 OSR 或平台专用适配层。

**原型结果（2026-11-26，macOS arm64）：** 原生子窗口嵌入已验证可行，并已落到 `browser-engine` 的 `cef` feature 中（`crates/browser-engine/src/cef_backend/`）。CEF 通过 `WindowInfo::set_as_child` 挂到窗口 contentView，作为 GPUI 视图的**兄弟视图并置于其下**；chrome 之下的区域由 CEF 绘制，页面加载完成并回传标题（例如 `example.com` → "Example Domain"）；CEF 使用 `external_message_pump`：`CefBrowserProcessHandler::on_schedule_message_pump_work` 记录期限，GPUI 主线程任务每 8 ms 检查一次，到期才调用 `do_message_loop_work()`；release 下观察到该回调可能不来，因此保留 16 ms 兜底 pump。App Nap 已通过 `NSProcessInfo` activity 禁用，避免窗口失焦后停止收事件。GPUI 继续拥有 NSApplication 主循环。关键约束：GPUI 要求 NSApp 必须是 `GPUIApplication` 实例（否则 panic），CEF 要求 NSApp 满足 `CrAppProtocol`；因此顺序固定为 加载 libcef → 给 `GPUIApplication` 补协议与方法 → 创建 NSApp → `cef::initialize`。macOS 必须以 `.app` 形式运行（`scripts/bundle-macos-app.py` 生成主包与各类 Helper 子包，沙箱开启）。尚未验证输入、焦点、IME、resize、DPI 与正常退出；详细记录见 `docs/M0-CHECKLIST.md`。

**页面与浮层层级（2026-11-26）：** CEF 视图位于 GPUI 视图下方，因此命令面板、设置、任务面板、查找栏、下载面板等 GPUI 浮层可以绘制在网页之上。CEF 构建启用 `WindowBackgroundAppearance::Transparent`，根视图不再绘制页面区背景，窗口背景保持白色供 CEF 首帧前使用。`appkit::install_page_hit_test` 替换 GPUIView 已有的 `hitTest:`（内部链回 GPUI 的 native-view 实现），页面区在无浮层时返回 `nil`，让点击命中下层 CEF；编辑器/浮层打开时由 `set_page_capture` 捕获全部页面区点击。已验证的 AppKit 事实：contentView 子视图顺序为 `[CefBrowserHostView, GPUIView]`；捕获关闭时 `GPUIView.hitTest` 返回 `<nil>` 而 contentView 返回 `WebContentsViewCocoa`；捕获开启时返回 `GPUIView`。像素级效果与窗口阴影尚未人工确认（无截屏权限）。

### 5.3 必须处理的引擎问题

- 浏览器实例与标签页的一对一映射。
- CEF UI 线程和 GPUI 事件循环之间的协调。
- 页面加载、导航和标题变化的事件传递。
- 窗口销毁与浏览器关闭的顺序。
- 新窗口、弹窗和下载请求的处理。
- 网页进程崩溃后的状态恢复。
- 多进程启动参数和平台 Helper 配置。
- 关闭应用时的正常退出与资源清理。

### 5.4 CEF 生命周期与安全

- CEF helper/subprocess、资源目录、动态库、沙箱与启动参数属于发行包的一部分，需分别验证开发态和打包态。
- CEF 回调必须遵循 CEF 的线程约束；禁止从任意回调直接触碰 GPUI 状态。
- 将 CEF 初始化与退出集中管理，防止浏览器对象在全局 shutdown 后仍被引用。
- 每个浏览视图与 profile 的所有权、关闭顺序和回调失效行为必须明确。
- 不关闭沙箱来规避集成问题；如果某个平台的开发调试配置需要特殊参数，必须与正式发行配置分开并说明风险。

---

## 6. 数据与存储

### 6.1 主数据库

SQLite 是第一阶段的权威持久化层，统一保存：

- 历史记录
- 书签
- 标签与 Tasks 的持久化状态
- 会话快照
- 下载记录
- 浏览器设置
- 搜索索引的元数据

通过 Repository 模式隔离 SQL，访问集中在 `storage` 层：

```text
history/     HistoryRepository
bookmarks/   BookmarkRepository
sessions/    SessionRepository
settings/    SettingsRepository
```

数据库驱动已选定 `rusqlite`（`bundled` feature，随 crate 编译 SQLite）。任务工作区在应用侧每约 480 ms 检查一次结构签名，变化才写入（全量替换 + 事务），启动时读取并恢复任务、标签顺序与选中项：

- 选择 `rusqlite`：当前只有历史记录的小查询，单连接、主线程同步访问足够简单；`bundled` 避免系统 SQLite 版本差异。
- 放弃 `sqlx`：异步与编译期检查的优势在 M0 阶段用不上，连接池/线程模型等到查询变重时再评估。

不需要仅仅为了“异步”就强制所有数据库操作异步。连接策略（单连接、连接池或专用线程）应在并发原型中验证；不要在 UI 事件回调里执行可能阻塞界面的长事务。

### 6.2 初期数据库表

```sql
CREATE TABLE history (
    id INTEGER PRIMARY KEY,
    url TEXT NOT NULL UNIQUE,
    title TEXT NOT NULL DEFAULT '',
    visited_at INTEGER NOT NULL,
    visit_count INTEGER NOT NULL DEFAULT 1
);

CREATE INDEX idx_history_visited_at
ON history(visited_at DESC);

CREATE TABLE bookmarks (
    id INTEGER PRIMARY KEY,
    url TEXT NOT NULL,
    title TEXT NOT NULL DEFAULT '',
    folder_id INTEGER,
    created_at INTEGER NOT NULL
);

CREATE TABLE sessions (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL DEFAULT '',
    state_json TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE settings (
    key TEXT PRIMARY KEY,
    value_json TEXT NOT NULL
);
```

当前实现（2026-11-26）：`crates/storage` 以 `PRAGMA user_version = 3` 管理三版迁移——v1 建 `history` 表（`url` 唯一，重复访问累加 `visit_count`），v2 建 `history_fts`（FTS5 外部内容表 + 增删改触发器 + 迁移时 rebuild），v3 建任务工作区：`tasks(id, name, position, active_tab_id)`、`tabs(id, task_id → tasks, url, title, position)` 与 `meta(key, value)`（记录选中任务）；v4 为 `tasks` 增加 `collapsed` 与 `created_at`；v5 建 `bookmarks(id, url UNIQUE, title, created_at)` 与创建时间索引；v6 为 `tabs` 增加 `private`；v7 建 `closed_tabs(id, task_id → tasks, url, title, position)` 保存每个任务的关闭历史栈（最多 25 条）；v8 为 `bookmarks` 增加 `tags`（JSON 数组，默认 `[]`），`!bookmarks` 的 `#tag` 过滤在 Rust 侧按前缀匹配；v9 建 `passwords(origin, username, created_at)`（UNIQUE(origin, username)），密码本体只存在 macOS Keychain，页面通过被取消的 `https://minnextpass.invalid/q/<base64>` 导航与宿主通信。

### 6.3 事务与数据安全

- 所有数据库修改通过统一的数据访问层执行。
- 使用版本化数据库迁移。
- 应用启动时检查数据库 schema 版本。
- 使用事务保证多表修改的一致性。
- 会话恢复数据需要有版本号。
- 历史清理必须同步更新全文搜索索引。
- 私密窗口的数据不能进入普通历史记录和全文索引。

---

## 7. 全文搜索架构

### 7.1 初始方案：FTS5

第一阶段使用 SQLite FTS5，优点是部署简单、数据一致性容易管理。

搜索目标：

- URL 搜索
- 标题搜索
- 历史记录搜索
- 书签搜索
- 已保存网页正文搜索

书签建议使用 LIKE 前缀/包含匹配（`bookmarks` 表，按创建时间倒序）；历史建议使用 FTS5。计算器不依赖存储；bangs 使用内置静态表（`!w`/`!gh`/`!npm`/`!crates`/`!yt`/`!mdn`）与自定义 bang，命令 bang 含 `!task`/`!movetotask`/`!closetask`/`!nametask`；Min 的远程 bang 目录接口未接入。网络即时答案由 `app/src/instant.rs` 直接请求 `api.duckduckgo.com`（`ureq` 3 + rustls/ring、4 s 超时、180 ms 去抖、generation 丢弃过期响应，私密标签与 URL 输入不发请求），远程补全由 `app/src/remote.rs` 请求 `ac.duckduckgo.com`（150 ms 去抖，仅在其他插件结果 ≤3 条时显示最多 3 条），因此都不进入本地索引。`history_fts` 使用外部内容表（`content='history'`）与触发器保持同步；建议查询把输入拆成字母数字 token 后做 FTS5 前缀查询（`"tok"*`，bm25 排序，URL 前缀优先），无命中或语法不可用时回退 LIKE 子串扫描。书签索引与正文索引尚未建立。

### 7.2 搜索接口

```rust
pub trait SearchBackend {
    fn index_page(&self, page: &IndexedPage) -> Result<()>;
    fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchResult>>;
    fn remove_page(&self, page_id: i64) -> Result<()>;
    fn rebuild(&self) -> Result<()>;
}
```

上层搜索服务不应依赖具体实现；UI 不得看到 FTS5 或 Tantivy 细节。

### 7.3 何时迁移到 Tantivy

满足以下一个或多个条件时，再启动评估：

- FTS5 无法满足目标中文或日文搜索体验。
- 搜索延迟超过项目设定的性能预算。
- 需要更精细的字段权重和搜索评分。
- 需要更精细的模糊匹配。
- 需要将索引构建与主数据库写入进一步解耦。

Tantivy 是 Rust 原生全文搜索库，不是数据库服务器。使用它意味着需要自行管理索引目录、提交、合并、删除同步和崩溃恢复。

**不要在尚未建立真实数据集与基准测试之前，仅凭理论性能就同时引入 FTS5 和 Tantivy。**

### 7.4 中日英混合搜索

设计 tokenizer 抽象，分别处理：

- 英文词语
- 中文分词
- 日文形态素或词语分割
- URL 与域名
- 标题和正文

索引重建功能必须在第一版设计中预留，以便更换分词器或搜索引擎时重新生成索引。

---

## 8. 隐私与广告拦截

隐私功能独立为 `privacy` 模块（第一阶段不进入 M0 交付）。

职责包括：

- 请求过滤规则加载。
- 广告与追踪器拦截。
- 站点权限记录。
- Cookie 和站点数据管理。
- 私密窗口的数据隔离。
- 历史清理与索引同步。

CEF 可以提供请求拦截等扩展点，但不能直接假定所有现代浏览器隐私 API 都能通过同样方式获得。

应明确区分：

1. 网络请求过滤。
2. Cookie 与站点存储管理。
3. 第三方追踪保护。
4. 浏览器指纹防护。

第一阶段实现请求过滤和站点权限即可，不应宣传尚未实现的全面指纹保护。

---

## 9. 目录结构与模块职责

### 9.1 目录结构

```text
min-next/                      # 仓库根目录
├── Cargo.toml                 # workspace
├── Cargo.lock                 # 提交，锁定依赖版本
├── rust-toolchain.toml
├── README.md
├── LICENSE                    # 规划：尚未添加（workspace 已声明 MIT）
├── crates/
│   ├── app/                   # GPUI Kit 应用入口、Min 风格界面
│   │   └── src/
│   │       ├── main.rs        # 模块声明、actions、Shell 字段、启动与命令泵
│   │       ├── types.rs       # 常量、Command、Mode、TabInfo/Task、日期工具
│   │       ├── platform.rs    # 窗口/引擎装配、视图放置
│   │       ├── shell.rs       # Shell::new、状态访问器、工作区持久化
│   │       ├── editor.rs      # 地址栏回车、bang、导航提交、Esc 分发
│   │       ├── tabs.rs        # 标签生命周期与排序
│   │       ├── tasks.rs       # 任务创建/切换/重命名/删除
│   │       ├── newtab.rs      # 新标签页：任务名 + top sites
│   │       ├── favicons.rs    # 页面图标：CEF URL → 后台下载 → origin 缓存
│   │       ├── theme.rs       # 浅/深色调色板、系统外观同步
│   │       ├── view_runtime.rs# 每标签 CEF 视图生命周期（懒创建/显隐/待定 URL/resize/LRU）
│   │       ├── task_sheet.rs  # 全窗口任务面板
│   │       ├── chrome.rs      # 标题栏与紧凑按钮
│   │       ├── render.rs      # 根视图层级
│   │       ├── search_panel.rs# 建议面板、bang 补全、!history/!bookmarks
│   │       ├── find.rs        # 页面内查找
│   │       ├── palette.rs     # 命令面板
│   │       ├── settings.rs    # 设置面板
│   │       ├── menu.rs        # ⋯ 菜单、专注模式、原生菜单
│   │       ├── appkit.rs      # macOS：让 GPUI 的 NSApplication 满足 CEF 协议
│   │       └── suggestions/   # 建议插件：mod/plugins/bangs/calculator/places/tests
│   ├── browser-engine/        # BrowserEngine trait、Mock、CEF adapter / event bridge
│   │   └── src/
│   │       ├── lib.rs         # 接口、事件、错误、Mock
│   │       ├── shortcut.rs    # CEF 键事件 → GPUI 宿主快捷键白名单
│   │       └── cef_backend/   # CEF 实现（feature cef，macOS）
│   │           ├── mod.rs     # 引擎、client、生命周期
│   │           ├── handlers.rs# find/request/download/load/display 回调
│   │           └── platform_view.rs # NSView 显隐/frame（objc2）
│   ├── application-services/  # 规划：导航、标签、书签、历史、设置、搜索服务
│   │   └── src/
│   ├── storage/               # SQLite schema、migrations、历史库（FTS5 后续）
│   │   └── src/
│   │       ├── lib.rs         # Storage API；schema v9：history + FTS5 + 任务 + 书签/标签 + 保存的登录 + 私有标签 + 关闭栈
│   │       ├── schema.rs      # schema 常量、迁移、检索/时间辅助函数
│   │       └── tests.rs       # 单元测试
│   ├── privacy/               # 规划
│   ├── downloads/             # 规划
│   └── platform/              # 规划：平台适配
├── assets/
│   └── icons/                 # 应用图标母版 min-next.svg、PNG 尺寸集与 min-next.icns
├── docs/
│   ├── TECHNICAL_DESIGN.md
│   ├── DEVELOPMENT.md
│   ├── M0-CHECKLIST.md
│   └── ADR/
│       ├── 0001-gpui.md
│       ├── 0002-cef.md
│       ├── 0003-sqlite.md
│       └── 0004-search-backend.md
├── packaging/                 # 规划
│   ├── macos/
│   ├── windows/
│   └── linux/
├── scripts/
│   ├── verify-m0.sh           # cargo fmt --check + check + test
│   ├── generate-icons.sh      # 由 SVG 母版重生成 PNG 与 .icns
│   ├── build-macos-app.sh     # mock/CEF 构建入口（--release/--run/--verify）
│   └── bundle-macos-app.py    # 生成含 CEF framework、Helper 与 AppIcon 的 .app
└── tests/                     # 规划
    ├── integration/
    └── fixtures/
```

未标注「规划」的条目在仓库中已存在（2026-11-26）。

初期先保留 `app` 和 `browser-engine` 两个 crate，避免过早拆分；只有在模块有独立依赖、测试或生命周期边界时，再增加其他 crate。不在第一天创建全部目录，优先建立能编译、依赖方向清晰的最小 Workspace。

后续可拆分的候选 crate：`tabs`、`navigation`、`history`、`bookmarks`、`sessions`、`search`；不设 `common` 作为收纳业务逻辑的公共 crate。

源码按功能拆分模块，**单个 Rust 源文件不超过 750 行**；`scripts/verify-m0.sh` 在 fmt/check/test 之前检查该上限。拆分边界与现状见 `DEVELOPMENT.md` 的「Source layout」。

### 9.2 模块职责

| 模块                   | 职责                                                     | 不应承担                         |
| ---------------------- | -------------------------------------------------------- | -------------------------------- |
| `app`                  | GPUI Kit 初始化、主窗口、布局、UI 组件、快捷键与焦点协调 | CEF FFI、直接 SQL、网络栈实现    |
| `application-services` | 处理导航和标签页用例，编排引擎与持久化事件               | 绘制 UI、持有 CEF 原始指针       |
| `browser-engine`       | `BrowserEngine` trait、Mock、CEF 生命周期/回调/平台桥接  | 书签 UI、SQLite schema、应用主题 |
| `storage`              | SQLite schema/migrations、repositories、FTS5 索引        | 直接更新 GPUI 实体               |
| `SearchBackend`        | 对上层提供统一查询接口                                   | 将 FTS5/Tantivy 细节泄漏给 UI    |

### 9.3 模块依赖规则

允许：

- `ui` / `app` 依赖应用层公开状态和命令。
- `app` 协调标签、导航、存储和搜索。
- `browser-engine` 实现统一的浏览器引擎接口。
- `history`、`bookmarks`、`sessions` 依赖数据层抽象。
- `search` 通过接口调用 FTS5 或 Tantivy。

禁止：

- UI 直接依赖 CEF 的原始类型。
- 数据层反向依赖 UI。
- `common` 变成包含所有业务逻辑的公共模块。
- 多个模块各自创建独立数据库连接并随意修改相同数据。
- CEF 回调直接操作 GPUI View。

---

## 10. 关键数据流

### 10.1 导航

1. 用户在 GPUI Kit 地址栏提交文本。
2. 地址解析/搜索词判定由 `NavigationService` 处理。
3. 服务调用 `BrowserEngine::navigate`。
4. CEF 回调转换为 `BrowserEvent`，经事件桥投递到应用层。
5. 应用层更新地址栏、加载指示器、标题和历史记录；UI 仅消费状态。

### 10.2 历史记录与全文搜索

1. 成功导航或主文档加载完成后产生历史事件。
2. `HistoryService` 规范化 URL 并写入 SQLite。
3. FTS5 索引随事务同步更新。
4. 用户输入搜索词时，`SearchService` 调用 `SearchBackend`，返回带类型、标题、URL、匹配摘要和排序分数的结果。
5. UI 展示结果；用户选择后走统一导航服务。

---

## 11. 依赖与工具链

依赖版本应在原型阶段核实后锁定，不在设计文档中随意指定未经验证的版本号。

当前 workspace 已声明并锁定的依赖（`cargo update` 后的 `Cargo.lock`，2026-11-26）：

| 依赖                | 声明                              | 锁定版本  | 使用情况                              |
| ------------------- | --------------------------------- | --------- | ------------------------------------- |
| `gpui-kit`          | `0.11`（在 `crates/app` 中）      | 0.11.0    | `app` 的 UI 入口                      |
| `anyhow`            | `1`                               | 1.0.105   | `browser-engine` 已声明，尚未使用     |
| `thiserror`         | `2`                               | 2.0.21    | `browser-engine` 的 `BrowserError`    |
| `tracing`           | `0.1`                             | 0.1.44    | `app` 已声明                          |
| `tracing-subscriber`| `0.3`（`env-filter`、`fmt`）      | 0.3.23    | `app` 的日志初始化                    |
| `serde`             | `1`（`derive`）                   | 1.0.229   | 尚无 crate 使用                       |
| `serde_json`        | `1`                               | 1.0.154   | 尚无 crate 使用                       |
| `rusqlite`          | `0.43`（`bundled`，`storage`）    | 见 Cargo.lock | 历史库；随 crate 编译 SQLite       |
| `cef`（可选）       | `156.7.0`（`browser-engine/cef`） | 156.7.0   | CEF 156.0.31；默认构建不编译、不需 CEF 运行时 |

`anyhow`、`serde`、`serde_json` 目前未被使用，Cargo 会给出未使用依赖警告；是否保留或移除由后续实现决定。

| 类别     | 候选依赖                  | 用途           |
| -------- | ------------------------- | -------------- |
| UI       | `gpui-kit`                | 原生界面       |
| 序列化   | `serde`、`serde_json`     | 状态与配置     |
| 数据库   | `rusqlite` 或 `sqlx`      | SQLite 访问    |
| 搜索     | SQLite FTS5               | 初期全文搜索   |
| 可选搜索 | `tantivy`                 | 独立搜索索引   |
| 错误处理 | `anyhow`、`thiserror`     | 错误传播与定义 |
| 日志     | `tracing`                 | 日志与诊断     |
| 异步     | `tokio`，按需使用         | 后台任务       |
| CEF 集成 | 选定版本的 CEF 绑定或 FFI | 网页引擎       |
| 测试     | Rust 内置测试框架         | 单元与集成测试 |

### 11.1 依赖管理要求

- 将已验证的版本写入 `Cargo.lock`，避免不同开发机解析到不一致的依赖组合。
- 记录 Rust toolchain 版本。
- CEF 版本与对应 Chromium 版本必须明确记录。当前冒烟测试版本：CEF 156.0.31 / Chromium 156.0.8078.100（`cef-rs` 156.7.0，macOS arm64，2026-11-26）。
- 依赖更新必须经过三平台构建测试。
- GPUI / GPUI Kit 升级必须经过 UI 回归测试。
- 对 CEF 运行库、资源和第三方过滤规则保留许可证信息。

---

## 12. 开发里程碑

### M0：技术可行性验证

目标：确认核心技术组合能够工作，把最大的技术不确定性限制在一个小型、可验证的原型中。

> 当前完成情况以 `docs/M0-CHECKLIST.md` 为准；下面的勾选项不在本文维护。

任务：

- 创建 Cargo Workspace。
- GPUI Kit 在三个平台打开原生窗口。
- `BrowserEngine` trait 与 Mock（不依赖 CEF 安装即可测试）。
- 接入固定版本的 CEF，并在至少一个平台显示真实网页。
- 对比原生子窗口嵌入与 OSR，作出基于原型的选择。
- 验证键盘、鼠标、滚动、焦点、IME、窗口 resize 和 DPI 缩放。
- 验证 CEF 多进程启动与退出。
- 验证三个目标平台的构建能力。

验收标准：

- [ ] GPUI Kit 在 macOS、Windows、Linux 分别成功编译并启动最小窗口。
- [ ] 窗口中有地址栏/工具栏占位和网页区域占位。
- [ ] `BrowserEngine` trait 与 Mock 可测试，不依赖 CEF 安装。
- [ ] 在至少一个目标平台创建真实 CEF 浏览视图并加载 HTTPS 页面。
- [ ] 对原生子窗口与 OSR 方案作出基于原型的选择；未测试的平台明确标记为未验证。
- [ ] 验证焦点切换、键盘输入、滚轮、窗口 resize、DPI 缩放、关闭视图和退出应用。
- [ ] CEF Helper / 子进程正常退出，UI 主线程不因网页加载而卡死。
- [ ] 明确 CEF helper、资源、运行库和 subprocess 的开发/打包布局。
- [ ] 在三平台 CI 运行 `cargo fmt`、`cargo check`、`cargo test`；CI 成功不等同于 CEF 图形集成验收。

**未通过此阶段，不进入完整浏览器功能开发。**

### M1：最小浏览器

任务：

- 地址栏
- 网页导航
- 前进、后退、刷新、停止
- 标签创建、关闭、切换
- 页面标题与加载状态
- 基本窗口管理

验收标准：

- [ ] 单标签页导航、后退、前进、刷新、停止与加载状态正常。
- [ ] 地址栏 URL/搜索词判定、标题同步和基本错误页正常。
- [ ] 多标签正常工作，地址栏与网页状态保持同步。
- [ ] 关闭标签不会造成悬空回调。
- [ ] 浏览器可以正常退出。

### M2：Min 核心体验

任务：

- 极简标签栏
- Tasks / 任务分组
- 统一键盘快捷键
- Focus Mode
- 命令面板
- 基础设置

验收标准：

- [ ] 核心操作可以只用键盘完成。
- [ ] 任务组切换可靠。
- [ ] 关闭和恢复窗口时状态一致。

### M3：本地数据

任务：

- SQLite schema 与迁移
- 历史记录
- 书签
- 会话恢复
- 设置持久化

验收标准：

- [ ] 重启后可恢复会话。
- [ ] 数据迁移可以测试。
- [ ] 数据库错误不会导致 UI 崩溃。

### M4：全文搜索

任务：

- FTS5 索引
- 标题与正文搜索
- URL 匹配
- 中文与日文 tokenizer 评估
- 搜索结果排序
- 命令面板集成

验收标准：

- [ ] 索引可重建。
- [ ] 删除历史记录后索引同步删除。
- [ ] 私密窗口内容不进入普通索引。
- [ ] 真实数据集的搜索性能满足预算。

### M5：隐私与下载

任务：

- 广告过滤
- 站点权限
- 下载管理
- 私密窗口
- Cookie 和站点数据清理

验收标准：

- [ ] 过滤规则可以更新。
- [ ] 下载可取消、完成和恢复状态记录。
- [ ] 私密窗口数据生命周期符合预期。

### M6：稳定性与发行

任务：

- 崩溃恢复与日志诊断
- 配置迁移
- macOS 签名与公证
- Windows 安装包
- Linux 安装包
- 自动更新方案评估

验收标准：

- [ ] 三个平台都能从干净环境安装。
- [ ] 应用包包含必要的 CEF 资源。
- [ ] 更新与回滚策略明确。
- [ ] 发布版本完成基础安全与兼容性测试。
- [ ] 对进程退出、意外关闭、长时间运行和大历史记录进行回归测试。

---

## 13. 测试与质量保障

### 13.1 单元测试

重点覆盖：

- 标签状态变化。
- Tasks 与标签之间的关系。
- URL 规范化。
- 历史记录与会话序列化。
- 搜索查询构建。
- 隐私窗口的数据隔离。
- 数据库迁移。

### 13.2 集成测试

重点覆盖：

- CEF 初始化与退出。
- 页面加载与导航事件。
- 多标签并行操作。
- 页面崩溃后的状态处理。
- 下载流程。
- 搜索索引更新与重建。

### 13.3 性能预算

不要在没有测量的情况下指定绝对性能指标。M0 应先建立基线，之后再确定：

- 冷启动时间。
- 空闲内存占用。
- 单标签和多标签内存增长。
- 标签切换延迟。
- 搜索 P50 / P95 延迟。
- 后台索引期间的 UI 响应时间。

测试应覆盖实际使用的网站和真实规模的历史数据，而不仅仅是空白网页。

---

## 14. 风险管理

| 风险                               | 影响                       | 验证/缓解                                             |
| ---------------------------------- | -------------------------- | ----------------------------------------------------- |
| GPUI / GPUI Kit Windows 支持不成熟 | 阻塞跨平台目标             | M0 优先验证，必要时重新评估 UI 层                     |
| GPUI Kit API/版本变化              | 示例代码或依赖无法编译     | 固定版本与 lockfile；以所选版本文档和 CI 为准         |
| GPUI 与 CEF 原生窗口集成困难       | 网页无法可靠显示           | 提前测试原生嵌入与 OSR，按平台记录结果                |
| CEF Rust 绑定不匹配                | 升级和构建困难             | 独立封装 FFI，固定版本                                |
| CEF 多进程与资源打包               | 开发可运行、发行包无法启动 | 独立验证 helper、资源、动态库和启动路径               |
| CEF 回调线程与 UI 状态竞争         | 崩溃、死锁或状态不同步     | 自有事件桥，严格遵循线程约束                          |
| CEF 运行包过大                     | 安装体积较大               | 测量实际发行包，避免不必要资源                        |
| CEF 安全补丁维护                   | 用户安全风险               | 建立定期升级和回归测试流程                            |
| IME、DPI、触控板等平台差异         | 输入和滚动体验不一致       | 逐平台验收清单，不以单平台成功代替跨平台完成          |
| 中文全文搜索效果不佳               | 搜索体验退化               | 对比 tokenizer 和实际语料；先定义真实数据集与查询指标 |
| SQLite 与搜索索引不一致            | 搜索结果错误               | 以 SQLite 为权威数据源，支持索引重建                  |
| 跨平台行为不一致                   | 交互与稳定性问题           | 平台适配层和独立回归测试                              |

---

## 15. 第一阶段交付物

M0 阶段只需要交付：

1. 可编译的 Cargo Workspace。
2. GPUI Kit 原生窗口。
3. CEF 浏览器实例。
4. 一个能正常加载网页的视图。
5. 最基本的导航控制。
6. CEF 事件到 GPUI 状态的桥接。
7. 三个平台的构建记录。
8. 已知问题和技术验证报告。

第一阶段不需要提前完成 SQLite、全文搜索、广告拦截、完整标签系统或扩展系统。

---

## 16. 参考资料

- GPUI Kit 仓库与 README：<https://github.com/longbridge/gpui-kit>
- GPUI Kit 文档：<https://gpui-kit.com>
- GPUI 文档：<https://docs.rs/gpui/latest/gpui/>
- Zed 源码：<https://github.com/zed-industries/zed>
- CEF Rust 绑定候选（cef-rs，tauri-apps 上游项目）：<https://github.com/tauri-apps/cef-rs>
- CEF 官方文档：<https://chromiumembedded.github.io/cef/>
- CEF 架构与教程：<https://chromiumembedded.github.io/cef/tutorial>
- CEF 平台构建说明：<https://chromiumembedded.github.io/cef/branches_and_building.html>
- CEF 仓库：<https://github.com/chromiumembedded/cef>
- SQLite：<https://www.sqlite.org/>
- FTS5：<https://www.sqlite.org/fts5.html>
- Tantivy：<https://docs.rs/tantivy/latest/tantivy/>
- Min Browser 源码：<https://github.com/minbrowser/min>

外部项目的能力、版本与 API 可能变化；落地时以选定版本的官方文档、编译结果和三平台原型测试为准。

---

## 17. 最终决策

项目采用以下原则：

1. GPUI Kit 是目标 UI 框架，但三平台支持必须通过原型验证。
2. CEF 是首选网页引擎，底层接口必须隔离在 `browser-engine`。
3. SQLite 是唯一权威业务数据源。
4. FTS5 是首版搜索实现，Tantivy 作为后续可替换方案。
5. 首先完成 M0 技术原型，再逐步实现浏览器功能。
6. 所有跨平台能力以实际构建和测试结果为准，不以源码理论支持代替发行验证。
