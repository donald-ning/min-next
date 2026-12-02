# 0004 页面聚焦时的宿主快捷键走白名单转发

- 状态：已采纳
- 日期：2026-12-02 记录

## 背景

页面获得焦点后键盘事件归 Chromium；但 ⌘T/⌘W/⌘L 等宿主命令仍必须可用。同时不能吞掉页面自己的快捷键（复制、撤销、Esc）。

## 决定

两条通道，同一张白名单：

1. 页面内的 Cmd/Ctrl 组合由 CEF `KeyboardHandler` 精确匹配 65 条白名单，命中后消费并发 `BrowserEvent::HostShortcut`。
2. CEF 成为 first responder 时，`NSEvent` 本地监视器在 AppKit 菜单快捷键之前拦截宿主键（`⌘T/⌘W/⇧⌘W/⌘Q` 任何焦点下都拦）。

宿主收到 token 后重新走 GPUI keymap，因此键位只有一份来源（`keymap_spec`）。

## 后果

- 页面聚焦时宿主命令仍可用，且不会误吞页面快捷键。
- 新增/修改快捷键必须同时更新 GPUI keymap 与 `shortcut.rs` 白名单，否则页面聚焦时失效；有测试断言两边一致（`escape/up/down` 除外）。
- AppKit 监视器只处理带 Command 的 keyDown，`ctrl-tab`/`F5`/`ctrl-m` 只能由 CEF 路径产生。

## 替代方案

- 全局 `NSEvent` 拦截所有按键再分发：会与输入法、页面快捷键冲突。
- 只用 CEF `KeyboardHandler`：菜单 key equivalent 会先吞掉 ⌘T/⌘W/⌘Q（已实测）。

## 证据

`crates/browser-engine/src/shortcut.rs:60-126`、`crates/app/src/appkit.rs:199-262`、`crates/app/src/keymap_spec.rs:220-262`。
