# Min Next

<img src="assets/icons/min-next-256.png" width="112" align="right" alt="Min Next 图标">

用 Rust、GPUI Kit 和 CEF / Chromium 重建 [Min Browser](https://minbrowser.org) 的交互与视觉，目标是极简、快速、键盘友好的桌面浏览器（当前仅验证 macOS）。

> 状态：**M0 集成验证中（macOS arm64）**。界面、标签/任务、地址栏与网页渲染已经可用；跨平台、IME/DPI、后台标签节流等平台项尚未验收。缺口见 [docs/specs/page-capabilities.md](docs/specs/page-capabilities.md)。

## 现在能做什么

- **Min 风格单行标签栏**：36 px 单行 chrome，扁平标签、hover 关闭按钮、中键/滚轮关闭、拖动排序；悬停激活标签显示 URL，空白标签显示 “New Tab”。
- **任务（Tasks）**：⌘N 新建、⌘] / ⌘[ 切换、⇧⌘E 打开任务面板；任务、标签顺序、选中项与关闭标签栈持久化。启动遵循 Min 默认（选项 2）：前台新建任务，上次的标签留在后台任务中。
- **地址栏 / 搜索**：⌘L 或 ⌘K 打开，全选当前地址；建议面板按序合并计算器、历史（FTS5）、书签、常用站点（空查询）、已打开标签、bangs、远程补全与即时答案；搜索引擎可选 DuckDuckGo / Google / Bing / Baidu。
- **Bangs 与命令**：`!gh rust`、`!w niagara`、`!history`、`!bookmarks`、`!task`、`!movetotask`、`!closetask`、`!nametask`；自定义 bang 与使用频次排序。
- **页面能力**：查找栏、页面缩放、阅读视图、下载面板（完成后 120 秒自动隐藏）、密码保存/自动填充（macOS Keychain）、全屏、专注模式、命令面板、浅色/深色跟随系统。
- **快捷键与菜单**：Min 的默认键位（标签、任务、地址栏、查找、缩放、书签/历史、下载、专注模式），原生菜单栏与命令面板走同一套 action。
- **网页渲染**：CEF 多进程 + 每个标签保活一个视图；切换标签只显隐 NSView，不重载页面。

完整行为规格见 [docs/specs/](docs/specs/)。

## 快速开始

Mock 引擎（不需要 CEF，界面可跑）：

```sh
cargo run -p min-next
```

CEF 引擎（macOS，需要本地 CEF 运行时）：

```sh
export CEF_PATH="$HOME/.local/share/cef"   # 一次性，见 docs/deployment-guide.md
./scripts/build-macos-app.sh --cef --run
```

发布包：

```sh
./scripts/build-macos-app.sh --cef --release
./scripts/package-dmg.sh
```

## 架构一览

```text
crates/app/             GPUI Kit 外壳：标签栏、地址栏、任务面板、菜单、查找/下载/设置等
crates/browser-engine/  BrowserEngine 契约 + Mock + CEF 后端（macOS，feature = "cef"）
crates/storage/         SQLite schema v10：历史 + FTS5、工作区、书签标签、密码元数据
```

- UI 只依赖 `BrowserEngine` trait；CEF 类型、回调和平台句柄不进入 `app`。
- CEF 视图与 GPUI 视图是同一窗口内容视图下的兄弟视图，CEF 在下、GPUI 在上；`hitTest:` 决定页面区点击归属。
- 数据以 SQLite 为权威源；私密标签使用独立的内存 CEF request context，不写历史、不取 favicon。

细节见 [docs/specs/engine-contract.md](docs/specs/engine-contract.md) 与 [docs/adr/](docs/adr/)。

## 数据位置

- 数据库与设置：`~/Library/Application Support/Min-Next/`
- CEF profile/cache：`~/Library/Application Support/Min-Next/cef`
- 下载：`~/Downloads`
- 密码：macOS 登录 Keychain（SQLite 只存 origin / username）

## 验证

```sh
./scripts/verify-m0.sh
```

依次检查：`cargo fmt --check`、`cargo check`、`cargo clippy -- -D warnings`、`cargo test`。CEF 后端由单独的 CI 任务以 `--features cef` 跑 clippy。当前通过：browser-engine 15 项、app 96 项、storage 20 项（macOS arm64，2026-11-30）。CEF 图形集成需要真机截图/日志，脚本无法代替。

## 文档

| 文档 | 内容 |
| --- | --- |
| [docs/specs/](docs/specs/) | 六份行为规格：窗口与标签、任务与工作区、地址栏与搜索、页面能力、数据与隐私、引擎契约 |
| [docs/adr/](docs/adr/) | 难以反悔的技术选择（桌面栈、SQLite、视图保活、快捷键、密码、单窗口） |
| [docs/out-of-scope/](docs/out-of-scope/) | 明确不做的产品范围决定与理由 |
| [docs/deployment-guide.md](docs/deployment-guide.md) | 本机构建、打包、发布与诊断 |

## 已知限制（摘要）

- 仅 macOS arm64 经过构建与运行验证；Windows / Linux 未构建。
- 网页内的输入法、滚动、resize/DPI 仍缺人工验收；这是下一优先级。
- 隐藏标签的 CEF 视图未被节流；常驻视图上限 10，超出后回收最久未用的非活动视图。
- 无应用内主题切换、无扩展、无广告拦截。

完整清单见 [docs/specs/page-capabilities.md](docs/specs/page-capabilities.md) 第 13 节与 [docs/out-of-scope/not-doing.md](docs/out-of-scope/not-doing.md)。

## 许可

MIT
