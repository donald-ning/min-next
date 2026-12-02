# 窗口与标签栏

> 读者：下一个会话的 AI（人也能读）。每条行为都能指回源码；行号以 2026-12-02 的工作区为准。
> 范围：窗口、单行 chrome、标签生命周期与渲染、拖拽、快捷键、菜单、命令面板、专注模式、主题。
> 不在本规格：任务模型见 `tasks-and-workspace.md`，页面能力见 `page-capabilities.md`。

## 1. 谁在用、什么算成功

- 单用户、单机、macOS arm64；作者本人日常使用，用键盘操作，默认键位对齐 Min Browser（基线 `minbrowser/min` revision `ef39979`）。
- 成功：能在 macOS 上连续一周日常使用而不切回 Min；核心交互（标签、任务、地址栏、页面能力）与 Min 一致或偏差有据可查。

## 2. 窗口

- 单窗口应用。窗口 1120×760，最小 560×360，标题 `Min Next`；macOS 使用透明标题栏，红绿灯位置 `(14, 11)`（`crates/app/src/platform.rs:30-51`）。
- 关闭窗口即退出：`CloseWindow` 不走 GPUI 的 `remove_window`，改为 `cx.quit()`，因为 GPUI 在最后一个窗口上会触发 AppKit touch-bar observer 异常（`crates/app/src/shell_actions.rs:148-153`）。
- 有 CEF 时窗口背景为 `Transparent`，否则 `Opaque`；CEF 视图是 GPUI 视图的兄弟视图，位于其下（`crates/app/src/platform.rs:22-28`、`crates/app/src/platform.rs:110-115`）。

## 3. 单行 chrome

- 标题栏高 36 px，标签栏与标题栏共用这一行；macOS 左侧留 75 px 给红绿灯，其它平台 5 px（`crates/app/src/types.rs:8-15`）。
- 页面内容从 36 px 之下开始；页面矩形 `x=0`，宽高各自 `max(1)`，高度 `viewport.height - 36`（`crates/app/src/platform.rs:119-132`）。
- 右侧按钮：`+` 新标签、`≡` 任务面板（专注模式下两者都不渲染）、下载中显示 `⤓` 或 `⤓ n`、`⋯` 菜单（`crates/app/src/chrome.rs:293-332`）。
- 左侧导航：`‹` 常驻（不可后退时置灰），`›` 仅在可前进时出现；专注模式下都不渲染（`crates/app/src/chrome.rs:203-242`）。

## 4. 标签数据模型

`TabInfo` 字段（`crates/app/src/types.rs:82-99`）：

| 字段 | 语义 | 是否持久化 |
| --- | --- | --- |
| `id` | 进程内自增的 `TabId`（u64） | 是 |
| `title` / `url` | 页面标题与当前 URL | 是 |
| `is_loading` / `can_go_back` / `can_go_forward` | 运行期导航状态 | 否 |
| `private` | 私密标签标记 | 是 |
| `zoom` | 每标签缩放，默认 1.0 | 否（重启回到 100%） |
| `crashed` | 渲染进程已终止 | 否 |
| `load_error` | 最近一次主框架加载失败的消息 | 否 |
| `last_activity` | 创建/选中时间（Unix 秒） | 是（schema v10） |

- 状态转移：`begin_navigation` 清 `load_error` 并置 loading；`note_load_failed` 记录错误；`finish_navigation` 只清 loading，不清错误（CEF 可能在 commit 之后才报错）（`crates/app/src/types.rs:124-144`）。
- 空 URL 的标签标题为 `New Tab`（`crates/app/src/types.rs:102-120`）。

## 5. 标签生命周期

- **新建**：`⌘T` 插入当前标签右侧并选中；前台打开 URL 时，如果当前是空白标签，则空白标签被替换（`crates/app/src/tabs.rs:28-110`；纯规则 `insert_after` / `replaces_blank` 在 `crates/app/src/min_rules.rs`）。
- **私密标签**：`⇧⌘P` 新建，标题 `New Private Tab`，标记 `⊘`；不写历史、不写建议、不注入密码脚本（`crates/app/src/tabs.rs:45`、`crates/app/src/navigation.rs:160-171`）。
- **切换**：`activate` 隐藏其它所有 live 视图再显示目标；页面状态、滚动位置、前进/后退历史保留（`crates/app/src/view_runtime.rs:87-112`）。
- **关闭**：`⌘W`、中键、或向下滚轮（像素 >65 或行数 >3，无修饰键，900 ms 去重）；关闭后选中左邻，没有则右邻（`crates/app/src/tab_nav.rs:10-40`、`crates/app/src/min_rules.rs`）。
- **关闭动画**：先播放 150 ms 动画再从数据里移除（`TAB_CLOSE_MS`）。Min 是向上滑出；GPUI 这一版没有元素级 translate，这里改为同长度淡出，属于有意偏差（`crates/app/src/tabs.rs` 的 `close_tab` / `finish_close_tab`、`crates/app/src/chrome.rs` 的 `with_animation`）。
- **关闭栈**：每个任务 25 条，`⇧⌘T` 恢复最近一条，超出丢弃最旧（`crates/app/src/tabs.rs:266-270`）。
- **复制标签**：`⇧⌘D`；**关闭全部**：`⌥⇧⌘N`，保留一个空白标签（`crates/app/src/tabs.rs:110-130`）。
- **打开页面请求的窗口**：`target=_blank` / `window.open` 被引擎取消并上报，宿主按 disposition 开前台/后台标签，继承私密状态（`crates/browser-engine/src/lib.rs:155-166`、`crates/app/src/tabs.rs:161-178`）。

## 6. 标签栏渲染

- 标签宽：当前 168 px、非当前 125 px；字号 15 px，紧凑模式 14 px；紧凑条件 `viewport_width / tab_count < 190`（`crates/app/src/chrome.rs:66-79`、`crates/app/src/min_rules.rs:69-71`）。
- 标题：标题优先，空标题/ `about:blank` 显示 `New Tab`；加载中追加 `…`；上限 500 字符；单行硬裁切，无省略号（`crates/app/src/tab_label.rs:11-38`）。
- 悬停当前标签时用域名替换标题；域名去协议/路径、小写，`www.` 仅在域名段数 >2 时去掉（`crates/app/src/tab_label.rs:27-38`）。
- 工具提示：完整标题（截 500 字），私密标签追加 ` (Private Tab)`（`crates/app/src/min_rules.rs:86-92`）。
- 图标：优先 14×14 favicon（按 origin 内存缓存），否则 http(s) 站点显示首字母色块；这是相对 Min 的主动偏差（Min 标签内不渲染页面图标）（`crates/app/src/chrome.rs:131-160`、`crates/app/src/favicons.rs:16-19`）。
- 任务标记：私密 `⊘`、已收藏 `★`，有标记时格式为 `"{marker} {label}"`（`crates/app/src/chrome.rs:48-59`）。
- 淡化：非选中且 330 s 未活动 → 透明度 0.55；每 7.5 s 刷新一次，只在淡出状态变化时重绘（`crates/app/src/min_rules.rs:74-78`、`crates/app/src/chrome.rs:79`）。
- 分隔线：设置 `Tab dividers` 打开、标签数 >1、非最后一个时显示 1 px 右边框（`crates/app/src/min_rules.rs:81-83`）。
- 标签行可横向滚动（`overflow_x_scroll` + 仅横向）（`crates/app/src/chrome.rs:258-261`）。

## 7. 拖拽排序

- 同任务内拖拽改顺序；可拖到任务面板的其他任务（`crates/app/src/tab_move.rs:9-88`）。
- 拖动幽灵：高 32 px、圆角 3、阴影 `0 0 7px`、无图标、标题单行硬裁切；宽度取源标签盒实测宽度（`crates/app/src/types.rs:49-80`、`crates/app/src/chrome.rs:106-117`）。
- 落点反馈：目标任务的条目高亮 600 ms（`crates/app/src/min_rules.rs:96`、`crates/app/src/tab_move.rs:83-84`）。

## 8. 快捷键

唯一来源是 `keymap_spec::bindings()`，启动时 `cx.bind_keys`（`crates/app/src/main.rs:319`），共 68 条绑定（`crates/app/src/keymap_spec.rs:20-89`）：

- 标签：`⌘T` 新建、`⌘W` 关闭、`⇧⌘T` 恢复、`⇧⌘D` 复制、`⌥⇧⌘N` 全关、`⇧⌘W` 关窗口、`⌘Q` 退出。
- 选择：`⌘1`–`⌘8`、`⌘9` 末尾、`⇧⌘9` 首个。
- 切换：`⌃Tab` / `⌃⇧Tab`、`⌥⌘→` / `⌥⌘←`、`⇧⌘]` / `⇧⌘[`、`⇧⌘PageDown` / `⇧⌘PageUp`。
- 移动：`⌥⇧⌘←` / `⌥⇧⌘→`。
- 任务：`⌘N`、`⇧⌘E`、`⌘]` / `⌘[`、`⇧⌥⌘1`–`⇧⌥⌘9`。
- 导航：`⌘L` / `⌘K`、`⌘R` / `F5`、`⌘F5` 忽略缓存、`⌘←` / `⌘→`、`Esc`。
- 其它：`⌘F`、`⌘=` / `⌘-` / `⌘0`、`⌘D`、`⇧⌘B`、`⇧⌘H`、`⇧⌘P`、`⌘E`、`⌘,`、`⇧⌘C`、`⌃M`、`⇧⌘F`、`⌃⌘F`、`⇧⌘R`、`⇧⌘J`、`⌘Enter`、`↑` / `↓`。
- 明确不支持并附原因：`⇧⌘N`（`addWindow: Min Next is single-window`）、`⌘\`（`fillPassword: no credential picker UI`）、`⇧⌘M`（`toggleTabAudio: no audio state/mute API`）（`crates/app/src/keymap_spec.rs:172-176`）。
- 测试守护：每条 Min 默认键必须“已绑定 xor 已声明不支持”；除 `escape/up/down` 外每个 keymap token 必须出现在 CEF 快捷键白名单（`crates/app/src/keymap_spec.rs:220-262`）。
- 页面聚焦时：CEF `KeyboardHandler` 消费白名单组合 → `BrowserEvent::HostShortcut`；AppKit `NSEvent` 本地监视器在菜单快捷键之前拦截（`crates/app/src/appkit.rs:199-262`、`crates/browser-engine/src/shortcut.rs:60-126`）。

## 9. 菜单、命令面板、专注模式

- 原生菜单：`Min Next`（Settings… / Quit Min Next）、`File`（New Tab / New Private Tab / New Task / Open Location / Bookmark This Page / Bookmarks / History / Reload / Close Tab / Close Window / Downloads / Command Palette / Settings…）、`Edit`（Find）、`View`（Task Sheet / Zoom In / Zoom Out / Actual Size / Reader View / Focus Mode / Toggle Full Screen）（`crates/app/src/menu.rs:16-54`）。
- `⋯` 面板：宽 236 px，贴标题栏右 4 px；行文案带快捷键（`⌘T`、`⇧⌘P`、`⌘N`、`⌘R`、`⌘D`、`⌘E`、`⌘,`、`⇧⌘J`、`⌘Q`）；书签项在已收藏时变为 `Remove Bookmark`（`crates/app/src/menu.rs:95-185`）。
- 命令面板：`⌘E`，23 项（New Tab … Quit Min Next），宽 520 px、距顶 64 px，行区最高 420 px 可滚动，↑/↓ 移动时把选中行滚进视野；空结果文案 `No matching commands`；过滤为大小写不敏感子串，↑/↓ 环绕（`crates/app/src/palette.rs:38-98`）。
- 快捷键列由 `keymap_spec` 的绑定表推导（`shortcut_for` / `format_keystroke`），不再硬编码；测试 `palette_shortcuts_come_from_the_keymap` 保证每个动作都有出处。
- 专注模式：`⇧⌘F` 或 View 菜单；每次开启弹出说明：标题 `You're in Focus Mode.`、正文 `In focus mode, you can't create new tabs or switch tasks. Uncheck Focus Mode in the View menu to leave it.`、按钮 `OK`（`crates/app/src/menu.rs:57-93, 219-243`）。
- 被专注模式拦截：新建/复制/全关标签、新建/切换/删除任务、恢复标签、`!task` / `!movetotask` / `!closetask`（`crates/app/src/tabs.rs:36,113,127`、`crates/app/src/tasks.rs:10,62,102,112,127,235,251,261,417`）。
- 全屏：`⌃⌘F`；主题跟随 macOS 明暗实时切换，页面获得 `prefers-color-scheme`（`crates/app/src/theme.rs:23-42`）。

## 10. 失败与边界

| 场景 | 行为 | 依据 |
| --- | --- | --- |
| 索引越界（激活/关闭/移动） | 静默返回，无提示 | `crates/app/src/tabs.rs:182-183,256-257` |
| 关闭最后一个任务 | 新建 `Task 1` + 空标签 | `crates/app/src/tasks.rs:139-152` |
| 空白标签复制 URL | 不写剪贴板、无提示 | `crates/app/src/tabs.rs:151-156` |
| 恢复栈为空 | 直接返回，无提示 | `crates/app/src/tab_nav.rs:72-74` |
| 引擎未就绪 | 页面区显示启动失败页（见 `page-capabilities.md`） | `crates/app/src/render.rs:236-251` |

## 11. 验收状态（2026-11）

已实测：`⌘T` / `⌘W` / `⇧⌘W` 脚本验证；标签切换后标题与页面一致；拖动幽灵宽度实测 901 px；`⌘W` 关闭后选中相邻标签。

未人工验收（只有单测或没有合成输入）：滚轮关闭、横向滚动、紧凑模式视觉、330 s 淡出透明度、tooltip 悬停、跨任务拖拽、真实鼠标穿过页面命中区。

## 12. 不在本规格内

明确不做的能力见 `docs/out-of-scope/not-doing.md`；Min 的站点主色染 navbar、内联标签编辑器、关闭滑出动画、音频/阅读/权限图标属于“未实现但未否决”，见 `docs/specs/page-capabilities.md` 第 13 节。
