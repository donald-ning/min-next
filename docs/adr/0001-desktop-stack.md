# 0001 桌面栈：GPUI Kit + CEF + 原生子视图

- 状态：已采纳
- 日期：2026-12-02 记录（决定早于本轮文档整理）

一个 ADR 里记录三条互为依据的选择：UI 层、网页引擎、嵌入方式。

## 决定 A：UI 用 GPUI Kit 0.11

桌面 UI 使用 `gpui-kit` 0.11（经 `gpui-pre-macos` 0.3.14），不混用其他 GPUI 发行版。

- 好处：单一发行版，组件、焦点与浮层能力现成；Rust 内共享状态。
- 代价：混入第二套 GPUI 会产生不兼容类型，必须整体替换；Windows/Linux 未验证；macOS 依赖 `appkit.rs` 的 Objective-C 补丁，升级要重新核对。
- 替代：原生 AppKit/SwiftUI 要重写 UI；Tauri/WebView 外壳与 CEF 嵌入方式不匹配。

## 决定 B：网页引擎用 CEF / Chromium

`cef` crate 156.7.0（`default-features = false`，启用 `sandbox`），不自研引擎、不维护 fork。

- 好处：直接获得 Chromium 兼容性、多进程、macOS 输入法路径。
- 代价：发行包约 279–281 MB（CEF 约 263 MB）；必须按 Chromium 的 bundle/Helper 命名打包；只能从 `.app` 运行；未开 `cef` 或非 macOS 时只有 Mock 后端。
- 替代：自研引擎/fork 维护成本不可承受（见 `docs/out-of-scope/not-doing.md`）；WKWebView 无法满足多标签保活与进程模型的可控性。

## 决定 C：CEF 以原生子视图嵌入，不用 OSR

CEF 视图是 NSWindow content view 的兄弟视图，位于 GPUI 视图下方；窗口透明，GPUI 只画 chrome、面板与新标签页。

- 好处：直接获得输入法、滚动、GPU 合成，不必自己实现像素管线。
- 代价：页面区点击归属要靠 `hitTest:` 覆写；查找条 36 px 与下载面板 304 px 的捕获区域是硬编码；隐藏标签无法用 `WasHidden` 节流；页面与 GPUI 的合成效果仍需像素级验收。
- 替代：OSR 便于节流与统一合成，但要自己处理输入、IME、滚动与光标，风险高。

## 证据

`crates/app/Cargo.toml`、`crates/app/src/main.rs:311-352`、`crates/app/src/appkit.rs:1-11`、`crates/browser-engine/Cargo.toml:8-18`、`crates/app/src/platform.rs:110-132`、`crates/app/src/appkit_page.rs:24-68`、`crates/browser-engine/src/cef_backend/platform_view.rs:1-5`。
