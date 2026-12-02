# 构建与发布指南

> 本项目没有服务端进程，也没有要对外的端口；这里的“部署”指**在本机构建、打包并发布 macOS 应用**。
> 目标只有一个：macOS arm64。Windows/Linux 未构建，任何跨平台声明都按 `docs/out-of-scope/not-doing.md` 第 6 条处理。
> 所有命令都在仓库根目录执行。

## 1. 前置条件

| 项 | 要求 | 说明 |
| --- | --- | --- |
| Rust | `rustup` + `rust-toolchain.toml`（stable，含 rustfmt/clippy） | 由 rustup 自动安装 |
| Xcode CLT | 必需 | 链接系统框架 |
| Xcode | 打包图标需要 `actool` | 只构建 Mock 时可不装 |
| CEF 运行时 | `$CEF_PATH`，默认 `~/.local/share/cef` | 只在 `--cef` 构建时需要 |
| librsvg | 仅重新生成图标时需要 | `brew install librsvg` |

已验证环境：macOS arm64、Xcode 27.0，2026-11-27。

## 2. 一键验证（每次改动后）

```sh
./scripts/verify-m0.sh
```

脚本顺序：`python3 -m py_compile scripts/bundle-macos-app.py` → `bash -n scripts/benchmark-macos.sh` → `cargo fmt --all -- --check` → `cargo check --workspace` → `cargo clippy --workspace --all-targets -- -D warnings` → `cargo test --workspace`。任意一步失败即非零退出。

2026-11-30 记录：browser-engine 15 项、app 96 项、storage 20 项全部通过。

## 3. CEF 一次性准备

```sh
# 在 cef-rs 检出目录中执行
cargo run -p export-cef-dir -- --force "$HOME/.local/share/cef"
export CEF_PATH="$HOME/.local/share/cef"
```

- `CEF_PATH` 只在构建期需要（`cef-dll-sys` 从该目录取分发包）；打包脚本会把 framework 复制进 `Contents/Frameworks`。
- 不设 `CEF_PATH` 时 `cef-dll-sys` 会尝试下载固定版本到 `OUT_DIR`；CI 的 CEF clippy 任务依赖 rust-cache 复用这份下载。

## 4. 构建

```sh
cargo run -p min-next                              # Mock 引擎，不需要 CEF，界面可跑
./scripts/build-macos-app.sh                       # Mock，debug 二进制
./scripts/build-macos-app.sh --cef                 # CEF，debug bundle
./scripts/build-macos-app.sh --cef --release       # CEF，release bundle（发布用）
./scripts/build-macos-app.sh --cef --run           # 构建后打开
./scripts/build-macos-app.sh --cef --release --verify   # 先跑 verify-m0.sh
```

- 产物路径：Mock 为 `target/debug/min-next`；CEF 为 `target/bundle/Min Next.app`。
- 脚本尊重 `CARGO_TARGET_DIR`；本机若设置了共享 target（如 `~/.cargo/shared-target`），手工打包必须用同一目录，否则会把旧二进制打进 bundle。
- Mock 构建只用于 UI 接线与截图，不能验证网页渲染。

## 5. Bundle 约定（改错会崩）

- 名称必须贯穿始终：`Min Next.app`、`Contents/MacOS/Min Next`、`Min Next Helper*.app`。只改 Helper 名会让 Chromium sandbox 拒绝启动。
- 主二进制只有一份：`Contents/MacOS/Min Next`；五个 Helper（`, (GPU)`, `, (Renderer)`, `, (Plugin)`, `, (Alerts)`）放 `min-next-helper` 薄启动器，只加载 libcef 并执行 `execute_process`，五个之间硬链接。
- 必须从 `.app` 运行；裸二进制找不到 `icudtl.dat`。
- 体积：release 约 279–281 MB，其中 CEF framework 约 263 MB；debug 约 394 MB（主二进制约 130 MB）。
- `bundle-macos-app.py` 会裁剪 CEF：只保留 `en` / `zh_CN` / `zh_TW` / `zh_HK` 语言包，移除 SwiftShader；`actool` 报 `unassigned` 或图标 rendition 少于 4 个时打包失败，避免静默产出无图标包。

## 6. 发布 DMG

```sh
./scripts/build-macos-app.sh --cef --release
./scripts/package-dmg.sh
```

- 产物：`target/dmg/Min-Next-<version>-macos-<arch>.dmg`，内含 app 与 `/Applications` 符号链接。
- 脚本执行 `hdiutil verify` 并打印 SHA-256。
- **未签名、未公证**：Gatekeeper 在其他机器上会警告；签名需自备 Developer ID 证书，本轮不做。

## 7. 启动后的自检

1. `open "target/bundle/Min Next.app"`，窗口出现（release 启动到 attach 约 1.9–3.4 s，2026-11 记录）。
2. `RUST_LOG=info` 下日志出现 `browser engine initialized: CEF`。
3. 地址栏输入 `example.com`，页面渲染、标题更新。
4. `⌘T` / `⌘W` / 切换标签，页面不重载。
5. 退出后重开，工作区恢复（默认 `On startup = New task, keep old tabs`）。

失败排查顺序：CEF 视图是否在 GPUI 视图下方 → `Root` 背景是否透明 → bundle 内是否有 `icudtl.dat` → 是否从 `.app` 启动。

### 7.1 窗口级视觉回归清单

自动化测试只覆盖规则与状态机；下面这些必须人眼看一遍（发布前逐条过）：

| # | 场景 | 操作 | 期望 |
| --- | --- | --- | --- |
| 1 | 标签保活 | 打开两页后来回切换 | 不重载，滚动位置与表单输入保留 |
| 2 | 编辑占位层 | 点击当前标签 | 页面盖一层半透明遮罩；点击页面退出编辑 |
| 3 | 编辑栏书签星 | 在 http(s) 页进入编辑 | 右侧显示 `☆`；点一下变 `★`，并出现在 `!bookmarks` |
| 4 | 关闭动画 | `⌘W` | 标签约 150 ms 淡出后消失，不是瞬间消失（GPUI 无 translate，Min 的滑出改为淡出） |
| 5 | 命令面板 | `⌘E`，一直按 `↓` | 行区最高 420 px 可滚动，选中行始终可见，Esc 关闭 |
| 6 | places 键盘 | `⇧⌘H`，一直按 `↓` | 选中行高亮并自动滚进视野；Enter 打开选中项 |
| 7 | bang 补全 | 输入 `!w` → `↓` → Enter | 出现 `!` 面板；Enter 后地址栏变成 `!w ` |
| 8 | 任务面板 | `⌘N` 后输入 `!task 1` → `↓` → Enter | 切到 1 号任务 |
| 9 | 标签条换行 | 给书签加 8 个标签后打开 `!bookmarks` | chip 换行、不被裁切；`✎` 与 `×` 可点 |
| 10 | 状态行 | 导入书签或点 `Clear History` | 4 秒内显示结果提示，随后自动消失 |
| 11 | 即时答案 | DuckDuckGo 下输入 ≥4 字符的查询 | 卡片在首行；`↓` 可选中，Enter 打开答案 |
| 12 | 私密标签隔离 | 开两个私密标签，分别在同一站点登录 | 一个标签的 cookie 不出现在另一个；关掉标签后会话消失 |
| 13 | 下载节流 | 下载一个大文件，观察面板进度 | 进度约每 120 ms 更新一次；完成/暂停/取消立即反映 |

任一条不符：先在 `RUST_LOG=debug` 下复跑，用 `[script]` / `focus:` / `tab …:` 日志定位，再回 `docs/specs/` 核对期望值。

## 8. 数据与卸载

| 内容 | 路径 |
| --- | --- |
| 历史 / 书签 / 任务 / 设置 / 密码元数据 | `~/Library/Application Support/Min-Next/history.db` |
| CEF profile / cache | `~/Library/Application Support/Min-Next/cef` |
| 密码本体 | 登录 Keychain，服务名 `dev.min-next.passwords:*` |
| 下载 | `~/Downloads` |

- 卸载：删除 `Min Next.app`；需要彻底清理时再删 `~/Library/Application Support/Min-Next`（会丢历史、书签、工作区）与 Keychain 条目。删除前请确认，不要脚本化无确认清理。
- 升级：直接替换 `.app`。数据库迁移只向前，v10 以上版本回退旧版会拒绝打开（`SchemaTooNew`）。

## 9. 诊断开关

| 变量 | 作用 |
| --- | --- |
| `RUST_LOG=debug` | 详细日志；默认 `info` |
| `MIN_NEXT_SCRIPT` | Debug 构建的脚本化驱动（`focus-location;type:...;enter`） |
| `MIN_NEXT_ALLOW_SCRIPT=1` | Release 下也允许脚本 |
| `MIN_NEXT_LOG_STACK=1` | 打印页面视图栈与 `hitTest:` 结果 |
| `MIN_NEXT_LOG_INPUT=1` | 注入输入诊断（composition/wheel/scroll） |
| `MIN_NEXT_PROFILE_LOOP=1` | 每约 125 tick 打印 `loop: … µs/tick` |
| `MIN_NEXT_APPEARANCE=dark|light` | 调试强制主题 |

通过 `open --env NAME=VALUE` 给 bundle 传环境变量并重定向输出。

## 10. 基准

```sh
./scripts/build-macos-app.sh --cef --release
./scripts/benchmark-macos.sh --settle 60 --sample 10
HOME=$(mktemp -d) ./scripts/benchmark-macos.sh --settle 60   # 单空白标签的全新 profile
```

脚本会拒绝在已有 Min Next 运行时测量（实例叠加会让进程数与 RSS 翻倍）；输出启动耗时、各进程 RSS 与单核 CPU 百分比。

2026-11 基线：release、单空白标签、稳定 60 s：6 个进程 RSS 合计约 127 MB，30 s CPU 合计约 3.3% 单核。

## 11. CI

`.github/workflows/ci.yml`：

| 任务 | 内容 | 阻塞 |
| --- | --- | --- |
| `macos` | 运行 `./scripts/verify-m0.sh` | 是 |
| `cef-clippy` | `cargo clippy -p min-next -p browser-engine --features cef --all-targets -- -D warnings` | 是 |
| `windows` | `cargo check --workspace`（Mock 引擎） | 否（`continue-on-error`） |

## 12. 已知缺口

- 未签名、未公证、无自动更新。
- 网页内输入法、触控板滚动、resize/DPI 尚未人工验收（见 `docs/specs/page-capabilities.md` 第 14 节）。
- 崩溃恢复：强制杀渲染进程后偶发多出标签/任务，未定位。
- 后台标签不节流，多标签内存/电耗高于 Min。
