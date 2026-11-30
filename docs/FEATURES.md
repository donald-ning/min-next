# 与 Min Browser 的功能对照

基线：[minbrowser/min](https://github.com/minbrowser/min) `master`，revision `ef39979`（提交日期 2026-11-16）。

状态：**已复刻** = 行为与键位一致；**部分** = 核心可用但有已知偏差；**未做** = 未实现。

## 1. 窗口与标签栏

源码依据：`css/tabBar.css`、`js/navbar/tabBar.js`、`js/navbar/tabActivity.js`、`js/navbar/tabColor.js`、`js/navbar/tabEditor.js`。

| 功能 | Min 行为 | 当前实现 | 状态 |
| --- | --- | --- | --- |
| 单行 chrome | 36 px `#navbar`，标题栏与标签栏合一；其他平台另加 control-space（macOS 给红绿灯留白） | 36 px 单行；macOS 左侧 75 px 内边距 | 已复刻 |
| 标签布局 | `#tabs` `flex:1`；`#tabs-inner` `flex:1` + `overflow-x:auto`；`.tab-item` `flex:1`、`min-width:125px`（激活 168px）、height/line-height 36px、`overflow:hidden`、`word-break:break-all`、gap/padding `.5rem`，无最大宽度 | `flex_1` + `min_w(125/168)`、36 px、`px(8)` + gap 6 px；标签行 `overflow_x_scroll`，超出后可横向滚动 | 部分（滚动容器已接入，未人工验收） |
| 紧凑标签 | `innerWidth / 标签数 < 190` 时 `#tabs.compact-tabs`：标题 14 px，激活 hover 缩放 78.57% | 视口宽度 / 标签数 < 190 时标题 14 px；`min_rules::compact_tabs` 有单测 | 部分（规则已接，未视觉验收） |
| 标题来源 | 标题优先；已加载但无标题时显示 URL；否则 “New Tab”；JS `substring(0, 500)` | `tab_display_label`：标题优先，空标题显示 “New Tab”，500 字符上限；加载中追加 `…` | 部分（空标题不回落 URL；Min 用 2 px 进度条而非后缀） |
| 标题排版 | 15 px（紧凑 14 px）、`white-space:nowrap` + 绝对定位，由 `.title-container{overflow:hidden}` **直接裁切，无省略号** | 15 px 单行 `nowrap + overflow_hidden` 硬裁切，无省略号 | 已复刻 |
| 原生 tooltip | `tabEl.title` 存完整标题（≤500 字符）；私密标签追加 “ (Private Tab)” | GPUI 原生 tooltip；标题截 500 字，私密追加后缀 | 部分（未悬停验收） |
| 标签图标 | 标签内**不渲染页面 favicon**；favicon 只用于 ① 提取主色给整个 navbar 染色（`siteTheme` 默认开，夜间按小时调暗，暗色主题再压暗）② 任务面板标签列表。标签右侧 icon-area 放私密/不安全/音频/阅读/权限图标 | 标签左侧 14 px favicon（按 origin 内存缓存），无图标时显示首字母色块；无站点配色；右侧只有 hover × | 部分（图标位置与 Min 不同、站点配色未做） |
| 激活标签 hover | 有域名时：标题缩到 73.33%（紧凑 78.57%）并上移，下方出现 13 px 域名（`getDomain`：去协议/路径、小写，`www.` 仅三段以上去掉） | hover 时用域名替换标题（域名规则与 Min 一致），无缩放/双行 | 部分 |
| 点击标签 | 非激活切换；激活打开内联标签编辑器 `tabEditor`（覆盖标签条，含地址输入、建议、书签星、内容拦截开关；页面进入 editMode 占位层） | 非激活切换；激活聚焦地址栏输入框（无内联编辑器/占位层） | 部分 |
| 关闭标签 | 非触摸设备 hover 才显示关闭图标（icon-area 内）；中键；向下滚轮 `deltaY>65 && deltaX<10`、900 ms 去重，先 `translateY(-100%)` 150 ms 再关闭；专注模式拒绝并提示 | hover ×、中键、滚轮（65 px / 3 行、900 ms、忽略修饰键；未检查 deltaX）；无滑出动画/专注模式提示 | 部分 |
| 拖动排序 | dragula 横向（`slideFactorX:25`）；mirror=`gu-mirror`：保持源标签盒（高 32、行高 32、`margin-top:2px`、圆角 3、`0 0 7px` 阴影、隐藏 icon-area）、标题硬裁切；原项 `gu-transit` 透明 | `DragGhost`：高 32、15 px 标题、圆角 3、7 px 阴影、无图标、标题硬裁切；宽度取源标签盒（标签格与任务面板行均在预绘制时测量，无固定上限）；无拖动阈值/原位透明 | 部分 |
| 标签淡出 | 非激活且 330 s（5.5 min）未活动 → 透明度 .55；每 7.5 s 与切换时刷新；当前标签永不淡出 | `tab_faded` 规则 + 7.5 s tick；只在淡出状态变化时重绘；透明度 0.55 | 部分（未视觉验收） |
| 标签分隔线 | 设置 `showDividerBetweenTabs` 时非末尾标签显示 1 px 右边框（明/暗不同色） | 设置面板 “Tab dividers” 持久化；非末尾标签 1 px `border_r`，颜色取主题 `border()` | 部分（未视觉验收） |
| 新建标签位置 | 插入当前标签右侧并选中（`TabList.add`） | 同左；纯规则 `min_rules::insert_after` 有单测 | 已复刻 |
| 空白标签替换 | 前台打开 URL/私密标签时销毁当前空白标签 | 同左；纯规则 `replaces_blank` 有单测 | 已复刻 |
| 关闭后选中 | 优先左邻，没有则右邻 | 同左；`selected_after_close` 有单测 | 已复刻 |
| 视图保活 | 每标签一个 webview，切换只改可见性 | 每标签一个 CEF NSView，隐藏/显示；常驻上限 10，超出回收 LRU | 部分 |
| 后台节流 | Electron 自行调度 | CEF Alloy 在 macOS 不响应 `WasHidden`，隐藏视图定时器仍运行 | 未做 |
| 多窗口链接 | `target=_blank` / `window.open` 转为标签 | 取消 CEF 弹窗，按 disposition 开前台/后台标签，继承私密状态 | 已复刻 |
| 跨标签/任务拖动 | 可拖到其他任务 | 已支持（任务面板标签行），600 ms 落点提示 | 已复刻（环境无法合成拖拽） |

## 2. 地址栏、搜索与建议

| 功能 | Min 行为 | 当前实现 | 状态 |
| --- | --- | --- | --- |
| 输入判定 | Min `urlParser.parse`：PSL/localhost/IP、HTTP→HTTPS 升级名单、其余搜索 | 同左；`suggestions::url` 有单测与 psl 依赖 | 已复刻 |
| 打开编辑框 | ⌘L / ⌘K，填入当前 URL 并全选 | 同左；新标签自动进入编辑 | 已复刻 |
| 编辑框样式 | 覆盖整个导航栏，无边框，1.1em | 覆盖标签区，16 px 无边框 | 部分 |
| 页面占位层 | 编辑时页面显示占位层 | 无 | 未做 |
| 空查询建议 | 展示常用站点 | `TopSitesPlugin`：访问次数前 5，其后打开标签 | 已复刻 |
| 建议顺序 | calculator → places → search suggestions → bangs | calculator → history(FTS5) → bookmarks → top sites → open tabs → bangs → search | 已复刻 |
| 建议行样式 | 标题/URL、站点/搜索图标区分 | 平铺行；长 URL/标题省略；远程行不区分站点/搜索图标 | 部分 |
| 预览卡 | 选中（↑/↓）的页面结果旁显示预览卡 | ↑/↓ 移动 `suggest_index`；仅当选中项是历史/书签/打开标签/常用站点时显示，Enter 打开选中项 | 已复刻（卡片紧邻选中行） |
| 计算器 | 三位以上算术，点击复制 | 同左，显示 “Click to copy” → “Copied!” | 已复刻 |
| 历史/书签 | places 插件 | FTS5 前缀 + bm25；书签 LIKE | 已复刻 |
| 即时答案 | DuckDuckGo API，卡片 | 180 ms 去抖、代际保护；无缩略图/汇率格式化 | 部分 |
| 远程补全 | 最多 3 条，本地结果 ≤3 时显示 | 同左；仅 DuckDuckGo | 部分 |
| Bangs | 内置 + 自定义 + 频次排序 | 内置 `!w/!wiki/!gh/!npm/!crates/!yt/!mdn`，自定义 bang，频次排序 | 已复刻 |
| 任务命令 bang | `!task` / `!movetotask` / `!closetask` / `!nametask` | 同左，含补全 | 已复刻 |
| `!history` / `!bookmarks` | 相对日期分组、★、hover 删除、标签筛选 | 同左；最多 200 条，超出 420 px 在面板内滚动；长标题/URL 省略；书签面板提供 Import… / Export…（Netscape HTML，标签写入 `TAGS`） | 部分（无标签重命名/整组删除） |
| 搜索引擎 | 可配置 | DuckDuckGo / Google / Bing / Baidu，设置面板可选；非 DDG 时关闭即时答案/远程补全 | 已复刻 |

## 3. 任务（Tasks）

| 功能 | Min 行为 | 当前实现 | 状态 |
| --- | --- | --- | --- |
| 数据模型 | 任务 = 命名标签组 + 选中项 | 同左；任务/标签/选中/折叠/创建时间持久化 | 已复刻 |
| 新建/切换 | ⌘N；⌘] / ⌘[；⇧⌘1–9 直选 | ⌘N、⌘] / ⌘[；直选未做 | 部分 |
| 任务面板 | ⇧⌘E；全窗口、搜索框、折叠、重命名、删除、New Task | 同左；拖标签到其他任务 | 已复刻 |
| 启动 | 1 重开上次任务；2 新任务+旧标签后台（默认）；3 丢弃旧标签 | 同左；设置面板三选一 | 已复刻 |
| 活动排序/日期 | 任务内标签按 `lastActivity` 排序；最近标签标题与 `Month D, YYYY` 日期显示在任务行，5 天内的任务不显示日期 | 同左：`min_rules::task_last_activity/task_date_label/last_tab_title` 有单测；`last_activity` 持久化（schema v10）；面板仍限 8 个任务 | 已复刻 |
| 默认折叠 | 7 天未活动的任务默认折叠（`tasks.isCollapsed`） | 同左：恢复工作区时非选中任务按 `task_stale` 折叠，有单测 | 已复刻 |
| 新建任务反馈 | `addTaskFromMenu`：overlay 显示 600 ms 后打开地址编辑框 | 同左：`min_rules::task_hint_active` 有单测；⌘N/菜单/命令面板走 `finish_new_task` | 已复刻 |
| 移动后反馈 | 跨任务拖动后 600 ms 闪烁提示 | 目标任务行显示选中色 600 ms（`Task.drop_hint` + `task_hint_active`），定时器到期清除 | 已复刻（环境无法合成拖拽，未点击验证） |

## 4. 快捷键与菜单

Min `keyMap.js` 的默认键位由 `keymap_spec` 统一绑定并逐条审计：已绑定或明确不支持（带原因），页面聚焦时还必须出现在 CEF 宿主快捷键白名单。

| 行为 | 键位 | 状态 |
| --- | --- | --- |
| 新建/关闭标签 | ⌘T / ⌘W | 已复刻 |
| 恢复关闭标签 | ⇧⌘T | 已复刻 |
| 地址栏 | ⌘L / ⌘K | 已复刻 |
| 选择标签 | ⌘1–8，⌘9 末尾，⇧⌘9 首个 | 已复刻 |
| 切换标签 | Ctrl+Tab / Ctrl+Shift+Tab；⌥⌘←/→；⇧⌘[ / ] | 已复刻 |
| 移动标签 | ⌥⇧⌘←/→ | 已复刻 |
| 前进/后退 | ⌘← / ⌘→ | 已复刻 |
| 刷新/停止 | ⌘R / F5；Esc | 已复刻 |
| 任务 | ⌘N；⌘] / ⌘[；⇧⌘E | 已复刻 |
| 书签/历史 | ⇧⌘B / ⇧⌘H | 已复刻 |
| 查找 | ⌘F | 部分（无 ⌘Enter follow-link / PDF 路径） |
| 缩放 | ⌘= / ⌘- / ⌘0 | 部分（无 ⌘滚轮、无指示浮层） |
| 阅读视图 | ⇧⌘R | 部分 |
| 下载 | ⇧⌘J | 部分 |
| 专注模式 | 菜单 | 已复刻（GPUI 弹窗，非系统原生） |
| 全屏 | ⌃⌘F | 已复刻 |
| 命令面板 | ⌘E | 部分（无分组、无滚动跟随） |
| 关闭窗口/退出 | ⇧⌘W / ⌘Q | 已复刻（单窗口，关闭即退出） |
| 直接切任务 | ⇧⌥⌘1–9（跳过折叠任务） | 已复刻 |
| 补全地址栏 | ⌘Enter（非 URL 追加 .com） | 已复刻 |
| find 跟随链接 | ⌘Enter（点击当前匹配的链接） | 已复刻 |
| 复制标签 | ⇧⌘D | 已复刻 |
| 复制页面 URL | ⇧⌘C | 已复刻 |
| 关闭全部标签 | ⌥⇧⌘N | 已复刻（保留一个空白标签） |
| 忽略缓存重载 | ⌘F5 | 已复刻 |
| 显示菜单 | ⌃M | 已复刻 |
| 建议列表 | ↑/↓ 选择、Enter 打开 | 已复刻（复用 PaletteUp/Down；列表首项无论方向都先选中） |
| 原生菜单 | Min Next / File / Edit / View | 已复刻（隐私、搜索引擎等条目未做） |

页面聚焦时，CEF `KeyboardHandler` 消费白名单内的 Cmd/Ctrl 组合，转发为 `BrowserEvent::HostShortcut`，再走同一套 GPUI action；白名单外（剪贴板、撤销、Esc、页面自定义键）留给 Chromium。页面 first responder 为 CEF 时，`NSEvent` 本地监视器会在 AppKit 菜单快捷键之前拦截 `⌘T/W/Q` 等宿主键，避免原生菜单把按键吞掉。

## 5. 页面能力

| 功能 | 当前实现 | 状态 |
| --- | --- | --- |
| 查找栏 | 标签栏下方 36 px 条带：输入框、`n of m matches`、↑/↓、×；回车/⇧回车切换；⌘Enter 跟随链接 | 部分（无 PDF 查看器路径） |
| 缩放 | 每标签 0.5–3.0，0.2 步进；切换/重建后重放；Cmd+/-/0 显示百分比提示 | 部分（无手势、不跨启动） |
| 阅读视图 | 注入脚本就地提取正文 → 700 px 衬线栏；<400 字符不处理 | 部分（启发式、无自动进入/字号控制） |
| 下载 | CEF DownloadHandler → `~/Downloads`，重名加序号；标题栏 “⤓ n”，面板含进度/暂停/恢复/取消/打开/显示/清除；完成后 `Save…` 复制到选定位置，行可拖出为原生文件（Finder 等可接收） | 已复刻（面板在标题栏而非底部；`Save…` 为完成后复制副本） |
| 密码 | 注入捕获脚本；页面内保存条（Save / Never for this site / Not now）；Keychain 存储；下次自动填充；设置中列出/删除；“System Passwords…”深链 | 部分（Apple Passwords 无法直接读取，见 ARCHITECTURE；无编辑/查看、外部管理器） |
| 右键菜单 | Chromium 默认模型（复制/粘贴、链接新标签、检查等） | 已复刻 |
| 新标签页 | 任务名 + 最近 8 个常用站点（字母头像/图标、标题、host）；点击打开 | 部分（无背景图、固定/排序） |
| 私密标签 | ⇧⌘P；⊘ 标记；隔离内存 request context；不写历史/建议 | 已复刻（同一次运行内共享，退出丢弃） |
| 主题 | 跟随 macOS 明暗，实时切换；页面获得 `prefers-color-scheme` | 已复刻（无应用内覆盖、无站点主题色） |
| 站点图标 | CEF favicon URL → 后台下载 → 缓存；标签与新标签页显示 | 部分（无 cookie/系统代理；仅内存） |
| 进程崩溃恢复 | 渲染进程终止事件 → “Page crashed” 页面 + Reload（按原 URL 重新导航）；强制杀渲染进程后偶发多余标签/任务，待查 | 部分 |
| 扩展 / 广告拦截 / 站点权限 | 未实现 | 未做 |

## 6. 数据与隐私

| 项目 | 状态 |
| --- | --- |
| 历史（URL 唯一、访问次数、FTS5 触发器同步） | 已复刻 |
| 书签 + `#tag` 过滤/内联编辑；Netscape HTML 导入/导出 | 部分（无标签重命名/整组删除） |
| 工作区恢复（任务、标签顺序、选中、关闭栈） | 已复刻 |
| 设置持久化（记录历史开关、自定义 bang） | 部分（设置项很少） |
| 密码元数据 + Keychain | 部分（仅主框架登录） |
| 清空历史 | 已复刻 |
| 私密数据隔离 | 部分（内存 context，运行期共享） |

## 7. 明确未做的 Min 能力

- 标签栏：内联标签编辑器（`tabEditor`）、音频/阅读/权限图标、关闭滑出动画。
- 站点主题色：用 active tab 的 favicon 主色给整条 navbar 染色（`siteTheme`，含夜间按小时调暗）。
- 编辑模式页面占位层、阅读视图自动进入规则。
- 隐私/站点权限设置、应用菜单中的相关项。
- 标签重命名、整组删除。
- 截图、内容拦截等命令 bang。
- Windows / Linux 构建与 CEF 集成。
- CI。

主动偏差（不属于未做）：

- 标签内显示 favicon/首字母色块；Min 的标签不渲染页面图标，favicon 只用于 navbar 站点配色与任务面板。
- 加载中标题追加 `…`；Min 不加后缀，用标签顶部 2 px 进度条。
- 激活标签 hover 用域名替换标题；Min 缩小标题并在下方同时显示域名。
