# Min Browser 交互逻辑分析

> 分析对象：[minbrowser/min](https://github.com/minbrowser/min)，`main` 分支 revision `ef39979`（2026-11-26 拉取）。
> 目的：为 Min-Next 的交互复刻提供可核对的行为基线。源码引用的行号以该 revision 为准。
> 状态标记：**已复刻** = 本仓库已实现；**部分** = 实现了核心行为、有已知偏差；**未做** = 仅记录。

## 1. 快捷键（`js/util/keyMap.js`）

Min 的默认键位集中在一个表里，`mod` 在 macOS 上等于 Cmd：

| 行为 | 默认键位 | 本仓库 |
| --- | --- | --- |
| 新建标签 | `mod+t` | 已复刻（新标签进入编辑模式） |
| 关闭标签 | `mod+w` | 已复刻 |
| 恢复关闭的标签 | `shift+mod+t` | 已复刻（按关闭顺序回栈） |
| 打开地址/搜索编辑框 | `mod+l`、`mod+k` | 已复刻（File → Open Location 提供页面聚焦时的原生 ⌘L） |
| 切换到第 1–8 个标签 | `mod+1` … `mod+8` | 已复刻 |
| 跳到最后一个标签 | `mod+9` | 已复刻 |
| 跳到第一个标签 | `shift+mod+9` | 已复刻 |
| 下一个标签 | `ctrl+tab`、`option+mod+right`、`shift+mod+]`、`shift+mod+pagedown` | 已复刻 |
| 上一个标签 | `ctrl+shift+tab`、`option+mod+left`、`shift+mod+[`、`shift+mod+pageup` | 已复刻 |
| 标签左移 / 右移 | `option+shift+mod+left` / `option+shift+mod+right` | 已复刻 |
| 后退 / 前进 | `mod+left` / `mod+right` | 已复刻 |
| 刷新 | `mod+r`、`f5` | 已复刻 |
| 停止 / 关闭编辑框 | `esc` | 已复刻（编辑框打开时先关闭，否则停止加载） |
| 新建任务、切换任务 | `mod+n`、`mod+]` / `mod+[` | 已复刻（任务模型、覆盖层、持久化与命令 bang 见 §6） |
| 专注模式 | 通过菜单触发（不在默认键位表） | 已复刻（部分） |
| 显示书签 / 历史列表 | `shift+mod+b` / `shift+mod+h` | 已复刻（填入 `!bookmarks` / `!history` 并聚焦编辑框） |
| 查找页面内 | `mod+f`（Edit 菜单 accelerator） | 已复刻（⌘F 打开查找栏；回车/Shift+回车切换匹配；Esc 关闭） |
| 页面缩放 | View 菜单：`CmdOrCtrl+Plus` / `CmdOrCtrl+-` / `CmdOrCtrl+0` | 已复刻（⌘= / ⇧⌘= / ⌘- / ⌘0；0.2 步进、0.5–3.0、Actual Size） |
| 运行快捷方式 / 命令入口 | `mod+e`（Min 打开带 `!` 的编辑框执行自定义 bang） | 已复刻但语义改为命令面板（↑/↓ 选中、回车执行、点击执行） |
| 关闭窗口 / 退出 | `shift+mod+w` / `mod+q` | `mod+q` 已复刻；`shift+mod+w` 未做（沿用系统关闭） |

实现位置：`crates/app/src/main.rs` 的 `actions!` / `cx.bind_keys`。

页面持有 AppKit first responder 时，CEF `KeyboardHandler::on_pre_key_event` 用 `browser-engine/src/shortcut.rs` 的白名单消费 Cmd/Ctrl 组合（新建/关闭标签、切换标签与任务、地址栏、查找、缩放、书签/历史、命令面板等），以 `BrowserEvent::HostShortcut` 回到 `app/src/host_keys.rs` 走 GPUI keymap；白名单之外的按键（剪贴板、撤销、Esc、页面自定义快捷键）不拦截，留给 Chromium。**部分**：白名单映射、自动重复抑制与 GPUI token 解析均有单测，但真实按键投递无法在本环境自动化验证（合成按键被系统拦截）。

## 2. 标签栏（`js/navbar/tabBar.js`，视觉度量见 `css/tabBar.css`）

- 点击非当前标签 → 切换；**点击当前标签 → 打开该标签的编辑框**（源码 98–105 行）。本仓库已复刻。
- 中键点击标签 → 关闭（`auxclick`，107–112 行）。本仓库已复刻（`on_mouse_down(Middle)`）。
- 关闭按钮默认隐藏，悬停时才显示（`css/tabBar.css` 的 `.tab-item:hover .tab-close-button`）。本仓库已复刻（hover 状态驱动）。
- 标签上滚轮上滑（`deltaY > 65`、无修饰键）→ 关闭，900 ms 内去重（113–133 行）。已复刻：像素增量 > 65（行增量 > 3），无修饰键才触发，无动画。
- 拖动排序基于 dragula（246 行起）：拖起标签放到目标标签位置，激活标签保持不变。已复刻（gpui `on_drag` / `on_drop`，拖动时显示标签胶囊预览）。
- 标签内容：左侧图标/关闭按钮、标题（15 px，紧凑模式 14 px）、URL 元素（13 px，仅激活标签 hover 时显示）；非激活标签隐藏不安全图标。**部分**：标题只有 14 px，没有 hover URL 切换；favicon 已接入（CEF 上报 URL → `ureq` 下载 → GPUI 图像元素，按 origin 缓存，私密标签不下载），未加载前显示文字标记，无 favicon 时无字母占位。
- 标签视觉：`flex: 1`，最小 125 px（激活 168 px），无最大宽度；激活标签背景 `rgba(0,0,0,.06)`，非激活透明，hover `rgba(0,0,0,.03)`；默认不显示标签分隔线（`show-dividers` 才画）。本仓库已按此实现。
- 关闭标签进入任务级“关闭历史”栈，供 `restoreTab` 回退（`defaultKeybindings.js` 89–105 行）。本仓库已复刻为应用级栈。
- 视图保活：Min 的任务界面为每个标签保留一个 `<webview>`，切换标签只改可见性，页面状态与历史不丢。本仓库对每个访问过的标签保留一个 CEF 视图（`view_runtime.rs`），切换通过 NSView `setHidden:` 显隐并转移焦点，不再重建或重新导航；任务切换同理，跨任务拖动也不销毁视图。**部分**：隐藏视图未被节流（CEF Alloy 在 macOS 上 `WasHidden` 仅 windowless 有效），后台定时器/动画继续运行；常驻视图上限为 10，超过后关闭最久未使用的非活动视图，切回时重新加载 URL（Min 不主动回收）；窗口 resize 已通过 NSView frame + autoresizing mask 接线，但画面与 DPI 未人工确认。
- 层级：Min 的页面在容器内，导航栏与浮层位于页面之上。本仓库把 CEF 放到 GPUI 视图的**下方**（同为 contentView 子视图），CEF 构建使用透明窗口，因此命令面板、设置、任务面板、查找栏与下载面板可以覆盖网页；无浮层时页面区点击由 `hitTest:` 穿透到 CEF，浮层或编辑器打开时由 GPUI 捕获。**部分**：查找栏/下载面板打开期间整块页面区都被捕获，页面链接暂时不可点；AppKit 命中路径已用日志验证，像素与阴影未验证。

## 3. 编辑框 / 地址栏（`js/navbar/tabEditor.js` + `js/searchbar/*`）

- 打开时用当前 URL 填充（`min://newtab` 视为空），并**全选**文本（14–39 行）。本仓库已复刻（`select_all`）。
- 编辑器样式：覆盖整个导航栏（`#tab-editor` 绝对定位，padding 0 .55em），输入框透明、无边框、字号 1.1em（约 17.6 px）；打开时隐藏前进/后退按钮、标签淡出到 opacity 0（`css/tabEditor.css`、`css/tabBar.css`）。本仓库已按此实现（36 px 行内无框输入，无边框、16 px）。
- 打开期间标签淡出（`.is-edit-mode .tab-item { opacity: 0 }`），页面显示占位层（`requestPlaceholder('editMode')`）。本仓库**部分**：编辑框直接替换标签区（等效视觉），没有页面占位层。
- 输入即出建议；**空查询也展示结果**（`showResults('')`，45–51 行）。本仓库**部分**：空查询列出当前打开的标签（未改为 top sites；历史可通过 `!history` 浏览）。
- 建议来自插件流水线：places（历史/书签）、search suggestions、instant answers、bangs、calculator 等（`js/searchbar/*Plugin.js`）。**部分**：本仓库已有插件结构（`app/src/suggestions.rs`：Calculator → History → Bookmark → OpenTabs → Bang → Search，按序合并去重）：计算器复刻 `calculatorPlugin` 的核心行为（三位以上算术输入 → 一行结果、点击复制，显示「Click to copy」→「Copied!」）；bangs 实现内置离线子集（`!w`/`!wiki`/`!gh`/`!npm`/`!crates`/`!yt`/`!mdn`，生成 “Search X for …” 行）；历史走 FTS5、书签走 LIKE；书签可用 Cmd+D / 菜单增删，标签标题带 ★。`!history` / `!bookmarks` 按 Min 的自定义 bang 复刻为编辑器内的列表视图（见下一条）；网络即时答案已按 `instantAnswerPlugin.js` 复刻、远程补全已按 `searchSuggestionsPlugin.js` 复刻（见下两条）。未做：结果分组（Min 截图本身是平铺列表，本仓库保持平铺，分组列为不做）；自定义 bang 与使用频次排序已落地（见下一条）。
- 网络即时答案（`instantAnswerPlugin.js`）：文本超过 3 个字符、不是 URL（`isPossibleURL` 的简化规则：含协议或无空格含点）、不以 `!` 开头且不在私密标签时，去抖 180 ms 后请求 `api.duckduckgo.com`（`t=min-next`、`skip_disambig=1&no_redirect=1`，4 s 超时）；每次编辑递增 generation，只有最新请求的结果会落地。解析优先 `AbstractText`/`Abstract`（标题取 `Heading`），其次字符串 `Answer`（去标签），再次首个 `RelatedTopic`（`Result` 锚文本作标题、`duckduckgo.com/Entity` 映射为 `wikipedia.org/wiki/Entity`），URL 缺失时回退 DuckDuckGo 搜索。卡片显示在建议列表最上方（标题 + 两行描述 + 「Results from DuckDuckGo」），点击打开答案 URL；回车仍按输入内容搜索。**部分**：无缩略图、无语义化颜色/汇率格式、歧义消解只取第一条、无站点自动补全；卡片外观未人工确认；`ureq` 不读取 macOS 系统代理。
- 远程搜索补全（`searchSuggestionsPlugin.js`）：非空、不以 `!` 开头且非私密标签时，去抖 150 ms 请求 `ac.duckduckgo.com/ac/?type=list`（与即时答案共用 `app/src/remote.rs` 的 ureq 助手），最多取 3 条；按 Min 的规则，仅当其他插件结果不超过 3 条时展示，本地 URL 重复的条目跳过。行样式复用搜索行，点击按输入归一化后打开。**部分**：未区分站点/搜索图标（Min 用 `isPossibleURL` 切换地球/放大镜）；无搜索引擎设置，始终 DuckDuckGo。
- 历史/书签视图与书签标签（`historyViewer.js`、`bookmarkManager.js`、`bookmarkEditor.js`）：输入 `!history` 或 `!bookmarks` 后，建议面板替换为地点列表——按最近访问/创建倒序，插入相对日期标题（Just now / A few minutes ago / In the past hour / Today / Yesterday / In the past week / In the past month / 月份-年份），每行显示标题 + URL，历史中已加书签的条目带 ★，悬停出现「×」删除该条，输入过滤词后回车打开第一条；`shift+mod+h` / `shift+mod+b`、File 菜单与命令面板会预填对应短语。书签支持标签：`!addbookmark tag #tag` 合并写入（schema v8 `bookmarks.tags` JSON），`!bookmarks` 解析 `#tag` 词并从文本过滤中剥离，按前缀匹配（多标签需全部命中）；列表顶部渲染已选标签 chip（点击移除）与建议标签（文本为空时取使用最多者，点击追加），历史行不受影响；书签行显示最多 3 个标签，悬停 ✎ 打开内联编辑器（标题/URL 只读、标签 chip 可移除、建议标签可一键添加、输入框回车加标签、Save 持久化、Delete 删除书签），Esc 优先关闭编辑器并回到地址输入框。**部分**：日期按 UTC 日界（Min 用本地午夜）；最多显示 10 条且无滚动（Min 惰性渲染至 1000 条）；未实现书签导入、标签重命名/整组删除菜单、列表内 Clear History 按钮、同域标签推荐（用全库频次代替）；空过滤词时回车补一个空格继续编辑（与 Min 的 `runURLHandler` 一致）。
- Bang 自动补全与自定义 bang（`bangsPlugin.js`、`customBangs.js`）：输入 `!` 或 `!前缀` 时列出内置搜索 bang、命令 bang 与自定义 bang，按使用次数排序（超过 100 时按 0.8 衰减，同 Min），最多 8 条；点击/回车执行命令 bang（`!settings`/`!back`/`!forward`/`!newtask`/`!addbookmark`/`!clearhistory`/`!history`/`!bookmarks`，以及带参数的任务命令 `!task`/`!movetotask`/`!closetask`/`!nametask`），搜索/自定义 bang 与任务命令补 `!phrase ` 空格后继续编辑，带参数回车直接打开 bang URL 或执行任务命令（Min 依赖 DuckDuckGo 服务端重定向，本仓库直接构造目标 URL）。`!task`/`!movetotask` 补全后列出其他任务（`!movetotask <新名字>` 无匹配时追加「New task」行）；`!task <名字|序号>` 切换任务（空参数打开任务面板）、`!movetotask` 把当前标签移入任务（无匹配则新建）、`!closetask [名字|序号]` 关闭任务（默认当前）、`!nametask <名字>` 重命名当前任务。自定义 bang 存于 meta 表 `custom_bangs`（Min 设置格式去掉前导 `!`，必须含 `%s`，无效项忽略），在设置面板增删；使用次数存 `bang_counts`。**部分**：任务列表只显示名字（Min 按最后活动排序并显示相对日期，移动后还会闪现任务面板 600 ms）；命令 bang 未含截图、书签导入导出、内容拦截；自定义 bang 以短语作为 snippet，无标签编辑，设置列表最多显示 8 条。
- 回车打开选中项：优先使用自动补全项的原始文本（114–119 行）。本仓库**部分**：无行内自动补全，直接打开输入内容。
- 点击网页区域关闭编辑框（132–134 行）。已复刻：编辑模式下在标题栏以下铺一层透明遮罩，点击即关闭；CEF 页面在编辑模式下不可交互，与 Min 的 placeholder 行为一致。
- Esc 关闭编辑框（`defaultKeybindings.js` esc 分支）。本仓库已复刻；空白标签启动时直接进入编辑模式，编辑期间页面释放键盘焦点（CEF `SetFocus(false)`），提交/关闭后归还。

## 3.5 主题（`main/themeMain.js`、`js/util/theme.js`）

Min 通过 `darkMode` 设置切换 Electron 的 `nativeTheme`（auto/light/dark），并把变更广播给页面。本仓库**部分**：跟随 macOS 系统外观实时切换 `theme.rs` 调色板与 gpui-component 的输入/滚动条主题，CEF 页面获得系统 `prefers-color-scheme`；没有应用内 light/dark/auto 设置，也未实现 Min 的按站点主题色。

## 4. 新建标签（`js/browserUI.js` 35–62 行）

- `addTab()` 默认 `enterEditMode: true`，新建后立即进入编辑模式；本仓库已复刻。
- 若当前标签为空且新标签带 URL/私密，会先销毁当前空标签（37–43 行）。**未做**。
- 新标签页在 Min 中是 `min://newtab`（可设背景图）。本仓库**部分**：空白标签在编辑框后显示 GPUI 新标签页——当前任务名 + 最多 8 个按访问次数排序的站点（字母头像、标题、域名，点击打开）；无背景图、固定站点、拖拽排序，favicon 仍缺失。

## 4.5 链接与新窗口（`main/viewManager.js` 91–137 行、`js/browserUI.js` 250–260 行）

Min 用 `setWindowOpenHandler` 接管页面的每一次开窗请求，**从不创建浏览器窗口**：

1. `details.url` 为空或被 `filterPopups` 拒绝 → 直接 `deny`。
2. 有 URL、不是 `about:blank`、且 `features` 为空（即普通链接点击，含 `target=_blank`）→ 向当前窗口发送 `new-tab` 事件，参数 `[url, !(disposition === 'background-tab')]`，然后 `deny`。因此按住修饰键得到后台标签，其余都是前台标签。
3. 其余情况（脚本 `window.open` 带 features；Ctrl/Shift 点击产生的 `new-window`/`new_popup`）→ `allow`，但通过 `createWindow` 把内容塞进一个**不属于任何窗口**的临时 `WebContentsView`（`temporaryPopupViews`），由宿主按需展示。

`browserUI.js` 的 `new-tab` 处理：`newTab = tabs.add({ url, private: tabs.get(tabId).private })`——新标签**继承来源标签的私密状态**，`addTab(..., { enterEditMode: false, openInBackground: !settings.get('openTabsInForeground') && !openInForeground })`，即带 URL 的新标签不进入编辑模式，后台标签不抢选中态。

本仓库实现（2026-11-26）：`LifeSpanHandler::on_before_popup` 对**任何**开窗请求都返回取消，并上报 `BrowserEvent::WindowOpen { tab_id, url, features, disposition }`；pump 收到后调用 `Shell::open_link_in_tab`，在当前任务里新建标签、继承私密状态，`NewForegroundTab`/`NewWindow` 以前台打开，`BackgroundTab` 在后台打开（当前标签保持选中，不进入编辑模式）。因为挂载的是原生 CEF 视图，本仓库没有独立弹窗窗口可关——所有链接都落到标签栏里，与 Min 对普通链接的处理一致。`about:blank` 与空 URL 被丢弃（`filterPopups` 对应的行为）。

与 Min 的差异：脚本 `window.open` 带 features 的请求在 Min 里进入临时视图而非标签，本仓库统一按标签处理；`openTabsInForeground` 设置项未移植（始终遵循 disposition）；`Enter` 在新标签后焦点落在网页（Min 在 `min://newtab` 内）。

## 5. 专注模式（`js/focusMode.js` + `css/tabBar.css`）

- 纯 UI 状态（`is-focus-mode`）：隐藏除菜单按钮外的导航按钮（`.navbar-action-button:not(#menu-button)`），由菜单/IPC 触发；非快捷键。
- 专注模式下禁止新建标签、恢复标签、切换任务等（多处 `focusMode.warn()`）。
- 本仓库：**部分**。已实现菜单浮层（New Tab / New Task / Reload / Focus Mode / Quit，专注模式为勾选项）、专注模式隐藏动作按钮（保留菜单与标签）、以及 Min 的阻断规则（新建标签/任务、恢复标签、切换任务、打开任务面板时弹出提示）；进入专注模式时显示 Min 的说明对话框（`showFocusModeDialog1`：`isFocusMode` + 两条解释），与阻断提示共用同一浮层。已补充：原生菜单栏（Min Next / File / View，含专注模式勾选态与 Toggle Full Screen ⌃⌘F，对应 Min 的 `togglefullscreen` 加速键）、命令面板行与极简设置（记录历史开关、清空历史、自定义 bang 增删）。未实现：下载/隐私/搜索引擎等其他菜单与设置项。

## 6. 任务（Tasks）

源码：`js/tabState/task.js`、`js/taskOverlay/taskOverlay.js`、`taskOverlayBuilder.js`、`css/taskOverlay.css`。

- 数据模型：任务拥有自己的标签列表与选中标签；切换任务 = 切换可见标签组（3. 标签模型）。
- 覆盖层：全窗口白底（`#task-overlay`，top/left 0，100% 大小，z-index 3），自带 36px 模拟导航栏与居中的任务搜索框（450px、`rgba(0,0,0,.075)` 背景、4px 圆角）；任务容器 90% 宽居中（左右各 5vw 透明边框），任务标题可编辑、带折叠箭头与垃圾桶；底部“New Task”。
- 键位：`mod+n` 新建任务、`shift+mod+e` 开关覆盖层、`mod+]` / `mod+[` 切换任务、`shift+option+mod+1–9` 直接选任务（`js/util/keyMap.js`）。
- 新建任务后进入编辑模式（`addTab` 的 `enterEditMode`）；专注模式下禁止新建/恢复/切换任务。
- 本仓库：**部分**。已实现任务数据模型、覆盖层（任务名 + 垃圾桶 + 标签行 + New Task，≡/Shift+Cmd+E 开关，Esc 关闭）、`mod+n` 新建（自动进入编辑）、`mod+]`/`mod+[` 切换、删除任务；已补充：持久化（storage schema v6：tasks/tabs/meta + collapsed/created_at + tabs.private）、任务搜索框、就地重命名、折叠、日期、任务级关闭历史栈（Shift+Cmd+T 按当前任务回退）、私有标签（Shift+Cmd+P，标题带「⊘」，不写历史、不进建议）与跨任务拖标签（覆盖层标签行可拖到其他任务容器）。未实现/限制：私有标签已使用隔离的内存 request context（Cookie/缓存与普通标签隔离、退出丢弃），但同次运行内共享一个私有会话，且没有按窗口/任务拆分；关闭历史栈已随任务持久化（每任务上限 25 条）；折叠动画缺失。标签拖入任务时支持插入到某一行之前（拖到空白处追加）。

## 7. 其它已识别但未复刻

- 任务之外的模块：阅读视图、下载、密码管理（均已复刻，见下）。
- 下载（`js/downloadManager.js`）：CEF `DownloadHandler` 允许下载并写入 `~/Downloads`（重名追加 " (n)"），`DownloadEvent` 上报 url/文件名/已收/总量/完成/取消/中断；界面用标题栏「⤓ n」指示器 + 右侧面板（⇧⌘J / File → Downloads / 命令面板），显示进度文字（`format_size` 与 Min 一样在 >900 字节时换单位）、进行中的进度条、完成后点击打开、⌕ 在 Finder 中显示、失败项 × 移除；Clear/关闭时移除已完成项（Min 在下载栏隐藏时做同样清理）。**部分**：无取消/暂停/续传、保存对话框、拖拽导出或 2 分钟自动隐藏；目录固定为 `~/Downloads`；面板外观未人工确认。
- 阅读视图（`js/readerView.js`）：⌘⇧R / View 菜单 / 命令面板切换（Min `toggleReaderView` 为 shift+mod+r）。本仓库不加载独立的 `min://reader` 页面，而是注入脚本就地提取：克隆 body、移除 script/style/nav/header/footer/aside 等站点框架，按段落长度给祖先容器打分取最高分容器，正文不足 400 字符则不处理；成功后替换文档并注入 Min 风格的阅读样式（700 px 限宽、衬线正文、图片自适应），`console.log('min-next-reader: …')` 输出诊断。状态按标签记录，再次切换或 ⌘R 重新加载原页面。**部分**：没有 `readerDecision` 的自动进入/域名偏好，未移植 byline/打印/字体控制；正文提取是启发式（非完整 Readability），样式与画面未人工确认；替换文档后阅读页内的前进/后退不可用。
- 下载：`js/downloadManager.js`；密码管理：`js/passwordManager/*`、`main/keychainService.js`、`main/viewManager.js`。
- 密码管理（`passwordCapture.js`、`passwordViewer.js`、`keychainService.js`）：每个 http(s) 页面加载后注入捕获脚本（主框架、非私密标签）。登录表单提交时读取用户名/密码，在页面底部显示「Save password for host?」条（Save / Not now）；Save 通过被取消的 `https://minnextpass.invalid/q/<base64>` 导航把数据交给宿主，宿主用**框架自身 URL** 判定 origin（http/https+host+port），元数据写入 schema v9 的 `passwords` 表，密码经 `security add-generic-password`（stdin 输入两次，避免进程参数泄漏）存入登录 Keychain（service `dev.min-next.passwords:<origin>`，account=用户名）。页面加载后若存在密码框会请求自动填充，宿主只返回该 origin 的条目并执行 `window.minNextPassAutofill(...)` 填充第一个可见的密码表单（用户名+密码并派发 input/change）。设置页「Saved Passwords」或命令面板打开查看器：列出 origin/用户名，× 删除（同时删除 Keychain 条目），Esc 关闭。**部分**：仅主框架表单，无子框架/HTTP Basic 认证对话框/每站「从不保存」/Bitwarden·1Password 等外部管理器；捕获与自动填充依赖注入脚本与 `security` CLI（Keychain 锁定时可能弹窗）；查看器与保存条外观未人工确认；capture 条为页面内 HTML，遵循站点 CSP 可能被拦截。
- 页面缩放（`js/webviewGestures.js` 的菜单入口，`main/menu.js` 的 accelerators）：每标签 `zoomFactor`，±0.2、0.5–3.0，Actual Size 重置为 1.0；⌘= / ⇧⌘= / ⌘- / ⌘0 与 View 菜单、命令面板均可触发，切换标签或重建视图时重新应用。**部分**：未实现 Cmd+滚轮缩放手势、缩放指示浮层；缩放不跨启动持久化（Min 也不保存），实际画面缩放需人工确认。
- 查找页面内（`js/findinpage.js` + `css/findinpage.css`）：⌘F / Edit → Find 打开 36 px 查找栏（输入框、`n of m matches`、↑/↓、×），回车/Shift+回车前后切换，Esc 关闭；标签/任务切换、导航、刷新、前进后退、关闭分页视图时结束查找，关闭后焦点还给网页。**部分**：`mod+enter` 的 followLink/activateSelection 与 PDF 查看器的查找路径未移植；查找栏是 GPUI 覆盖层（与建议面板相同的视觉未验证项）。Chromium 对新会话返回 active=0，界面按 Min 习惯显示为「1 of N」。
- 书签的高级能力（`#tag` 标签与筛选、书签编辑、导入）未做；`!history` / `!bookmarks` 列表已复刻（见 §3）。
- 页面占位层与编辑动画（tabEditor 54–71 行）。
- 标签滚动区域的自适应收缩（`tabBar.handleSizeChange`）。
- 关闭标签的滑出动画（`translateY(-100%)` + 150 ms 延迟）。

## 8. 后续优先级建议

已完成的标签手势（拖动排序、滚轮关闭、编辑模式遮罩）不再列为待办。剩余按依赖顺序：

1. 建议面板已基本完成：网络即时答案与 DuckDuckGo 远程补全均已落地，任务命令 bang（`!task`/`!movetotask`/`!closetask`/`!nametask`）也已复刻；仍缺截图/书签导入导出/内容拦截等命令 bang，以及 Min 远程补全的站点图标区分与最后活动排序。计算器、内置/自定义 bangs、频次排序、历史、书签、`!history`/`!bookmarks` 均已落地；分组按 Min 的平铺形态不单独实现。
2. 任务的后续项：私有会话隔离（独立 CEF request context/profile）、关闭历史栈持久化、拖拽插入位置。
3. 菜单与专注模式的后续项：全屏（⌃⌘F / View 菜单 / 命令面板）、下载、专注模式进入说明均已落地；仍缺隐私、搜索引擎等应用菜单/设置项，以及专注模式进入时的系统原生对话框（本仓库用 GPUI 浮层复刻同一文案）。命令面板已支持 ↑/↓ 选中（环绕）、回车/点击执行，尚无分组与滚动跟随。
4. 页面级能力：阅读视图、下载、密码管理均已落地（**部分**）；书签 `#tag` 过滤与内联编辑已落地，仍缺书签导入与标签重命名/整组删除。
5. 动画细节：标签关闭滑出、编辑框从标签位置展开。