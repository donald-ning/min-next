# 开发指南

## 1. 工具链

- Rust：`rustup`，`rust-toolchain.toml` 固定 `stable` + `rustfmt` + `clippy`。
- Git。
- macOS：Xcode Command Line Tools；打包图标需要 Xcode 的 `actool`。
- Windows / Linux：尚未构建，所需依赖见文末“未验证”。

最近验证：macOS arm64（macOS 27.3，Xcode 27.0），Rust stable，2026-11-27。

## 2. 常用命令

```sh
./scripts/verify-m0.sh              # 行数守卫 + fmt/check/test
cargo fmt --all
cargo check --workspace
cargo test --workspace
cargo run -p min-next-app           # Mock 引擎，不需要 CEF

./scripts/build-macos-app.sh                    # Mock，debug
./scripts/build-macos-app.sh --cef              # CEF，debug bundle
./scripts/build-macos-app.sh --cef --release    # CEF，release bundle
./scripts/build-macos-app.sh --cef --run        # 构建并打开
./scripts/build-macos-app.sh --cef --release --verify
./scripts/package-dmg.sh
```

- `build-macos-app.sh` 输出到 `target/bundle/Min Next.app`；`--run` 对 Mock 直接执行二进制，对 CEF 用 `open`。
- `package-dmg.sh` 生成 `target/dmg/Min-Next-<version>-macos-<arch>.dmg`，运行 `hdiutil verify` 并打印 SHA-256。未签名/未公证。
- `verify-m0.sh` 先拒绝任何超过 750 行的 `crates/**/*.rs`，再执行 fmt、check、test。

> `CARGO_TARGET_DIR` 在本机被设为 `~/.cargo/shared-target`。手工打包时务必使用同一目录，否则会把旧二进制打进 bundle。

## 3. CEF 一次性准备

```sh
# 在 cef-rs 检出目录中
cargo run -p export-cef-dir -- --force "$HOME/.local/share/cef"

export CEF_PATH="$HOME/.local/share/cef"
```

`CEF_PATH` 只在构建期需要（`cef-dll-sys`）；打包脚本会把 framework 复制到 `Contents/Frameworks`。

## 4. 构建、bundle 与运行

```sh
export CEF_PATH="$HOME/.local/share/cef"
./scripts/build-macos-app.sh --cef --release
open "target/bundle/Min Next.app"
```

要求与事实：

- 必须从 `.app` 运行；裸二进制找不到 `icudtl.dat`。
- Bundle 名称必须贯穿始终：`Min Next.app`、`Contents/MacOS/Min Next`、`Min Next Helper*.app`。只改 Helper 名会让 sandbox 启动失败并崩溃。
- Bundle 里只有一份主二进制（`Contents/MacOS/Min Next`）；五个 `Min Next Helper*.app` 放的是 `min-next-helper` 薄启动器（debug 846 KB，release 更小），它只加载 libcef 并运行 `execute_process`。这正是 Chrome 的布局：Helper 文件很小，浏览器代码只有一份。五个 Helper 之间是硬链接，`du` 只计一次。
- Release bundle 约 279 MB，其中 CEF framework 约 263 MB；debug 约 394 MB（主二进制 130 MB）。
- CEF profile：`~/Library/Application Support/Min-Next/cef`。
- Helper 进程在 `main` 开头识别 `--type=`，走 CEF 的 `execute_process`，不启动 GPUI。
- 启动顺序：加载 libcef → 给 `GPUIApplication` 补 CEF 协议 → 创建 NSApp → `cef::initialize`。顺序错误会复现 NSApp 崩溃。

## 5. 日志与诊断

```sh
RUST_LOG=info  cargo run -p min-next-app
RUST_LOG=debug cargo run -p min-next-app
```

- 默认 `info`。
- `MIN_NEXT_APPEARANCE=dark|light` 强制调色板，用于主题诊断。
- `MIN_NEXT_LOG_STACK=1` 在 CEF 视图挂载后打印视图栈与 `hitTest:` 结果，release 也可用。
- `MIN_NEXT_PROFILE_LOOP=1` 每 ~125 tick 打印一次 `loop: N µs/tick (pump …, other …)`，把空闲 CPU 归因到 CEF message loop 还是 GPUI 每 tick 工作。
- macOS 裸二进制会提示 `system notifications disabled: not running from an app bundle`，属正常信息。

## 6. 脚本化验证

Debug 构建接受 `MIN_NEXT_SCRIPT`，步骤用 `;` 分隔，约 240 ms 一步，走真实窗口：

| 步骤 | 含义 |
| --- | --- |
| `cmd-l`、`shift-cmd-w`、`enter` | 裸 token 作为按键分发 |
| `type:niagara` | 逐字符输入 |
| `focus-location` | 等同点击当前标签打开编辑框 |
| `resize:900x600` | 调整窗口尺寸（诊断缩放/DPI） |
| `post:cmd-t` | 通过 AppKit 事件队列投递宿主快捷键（诊断菜单路径） |
| `eval:<base64>` | 在活动标签执行 JavaScript |
| `sleep:1500` | 等待 |
| `quit` | 退出 |

示例：

```sh
MIN_NEXT_SCRIPT="focus-location;type:example.com;enter;sleep:1500;cmd-f;sleep:800" \
  RUST_LOG=debug cargo run -p min-next-app
```

- 每步日志前缀 `[script]`；Type 步骤同时打印地址框值与当前模式。
- `MIN_NEXT_LOG_INPUT=1` 在每个页面加载后注入输入诊断：记录 `compositionstart/update/end`、`beforeinput`、`focusin`、`wheel`、`scroll` 到页面 console，再由 CEF display handler 写入应用日志。仅用于测试，不上传数据。
- Release 构建默认忽略脚本；同时设置 `MIN_NEXT_ALLOW_SCRIPT=1` 才启用。
- 通过 `open --env NAME=VALUE` 给 bundle 传环境变量并重定向 stdout/stderr；脚本化与监控都走这条路径。

## 7. 基准

```sh
./scripts/build-macos-app.sh --cef --release
./scripts/benchmark-macos.sh --settle 60 --sample 10
HOME=$(mktemp -d) ./scripts/benchmark-macos.sh --settle 60   # 单空白标签
```

`benchmark-macos.sh` 先拒绝“已有 Min Next 在运行”的情况（两个实例会让进程数、RSS、CPU 全部翻倍）；`ps` 偶发返回空表时重试并回退到 `pgrep` 枚举，再测量启动到首个 `view attached` 的墙钟时间，稳定 `--settle` 秒后按进程列出 RSS，再用 `top` 的第二个样本给出 `--sample` 秒内的 CPU（占单核百分比）与合计。`--home`/`HOME` 指向空目录时是单空白标签的全新 profile；不传时恢复已保存工作区，比较不同版本要固定同一条件。它不与 Min/Electron 做自动对比。

## 8. 图标

```sh
./scripts/generate-icons.sh   # 需要 librsvg（brew install librsvg）
```

- 母版：`assets/icons/min-next-dark.svg` / `min-next-light.svg`（1024 px）。
- 产出：PNG 16–1024、`.icns`、`AppAssets.xcassets`。
- Bundle：`bundle-macos-app.py` 用 `actool` 编译资源目录，写入 `Assets.car` 与 `AppIcon.icns`。
- `assetutil` 少于 4 个 rendition、或 `actool` 报 `unassigned` 时打包失败，避免静默生成无图标的包。
- 未打包运行由 `crates/app/src/icon.rs` 设置 Dock 图标，并跟随系统明暗切换。

## 9. 源码布局

详见 [ARCHITECTURE.md](ARCHITECTURE.md)。维护规则：

- 新功能放独立模块；单文件不超过 750 行。
- `crates/app/src/main.rs` 只放启动、主循环、action 列表与 `Shell` 字段。
- 测试与实现同 crate；建议插件逻辑保持纯函数，UI 只做拼装。
- 新快捷键只改 `crates/app/src/keymap_spec.rs`；页面聚焦可用的组合还必须加进 `browser-engine/src/shortcut.rs` 白名单，`keymap_spec` 测试会强制检查。

## 10. 依赖策略

- UI 唯一入口是 [GPUI Kit](https://github.com/longbridge/gpui-kit)：`gpui-kit = "0.11"`，`Cargo.lock` 锁定 `0.11.0`。
- 禁止同时引入 `gpui-ce`、`gpui_ce_platform` 或其他 GPUI 发行版；类型不兼容。
- 直接依赖写在根 `Cargo.toml` 的 `[workspace.dependencies]`，crate 用 `.workspace = true` 继承。
- 升级：

```sh
cargo update
./scripts/verify-m0.sh
cargo run -p min-next-app   # 确认窗口仍能打开
```

GPUI 升级按 UI 变更处理，必须实际启动检查。

## 11. 验证矩阵

| 项目 | 状态 |
| --- | --- |
| `cargo fmt --check` / `check` / `test`（macOS） | 通过 |
| Mock 窗口启动 | 通过 |
| CEF bundle 加载 HTTPS 页面 | 通过（日志/截图） |
| 标签保活、切换不重载 | 通过（日志） |
| 焦点切换、页面内宿主快捷键 | 日志/单测；真实按键注入受环境限制 |
| 查找栏、建议面板、空查询 top sites | 截图 |
| Release 空闲基线（单空白标签，60 s） | 127 MB RSS / 3.3% CPU（ROADMAP 记录） |
| 网页内输入法、滚动、resize、DPI | **未人工验收** |
| 渲染进程崩溃 → 崩溃页 → Reload | 日志 + 截图；强制杀进程后有偶发多余标签/任务待查 |
| Windows / Linux 构建 | 未验证 |
| CI | macOS：GitHub Actions 运行 `verify-m0.sh`；Windows：非阻塞 `cargo check --workspace` |

## 12. 常见问题

- **页面黑/白屏**：确认 CEF 视图在 `GPUIView` 下方、`Root` 背景已清空（`make_page_transparent`），并检查 bundle 内 `icudtl.dat`。
- **关闭窗口崩溃**：GPUI 的 `remove_window()` 在最后一个窗口上会触发 AppKit touch bar observer 异常；当前单窗口实现改为退出应用。
- **Keychain 弹窗**：低版本/损坏的 `login.keychain-db` 会触发 Chromium 频繁请求；检查文件权限（`600`）并修复 Keychain，而不是加 `--password-store=basic`。
- **打包了旧代码**：检查 `CARGO_TARGET_DIR` 与脚本解析的产物路径。
