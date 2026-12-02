# 0006 单窗口，关闭窗口即退出

- 状态：已采纳
- 日期：2026-12-02 记录

## 背景

Min 本身是多窗口浏览器；Min Next 需要一个可控的窗口生命周期。

## 决定

只开一个窗口；`⇧⌘W` / Close Window 直接 `cx.quit()`，不走 GPUI 的 `remove_window`。

## 后果

- 回避了 GPUI 在最后一个窗口上触发的 AppKit touch-bar observer 异常。
- `⇧⌘N`（addWindow）明确不支持，keymap 里带原因记录。
- 要支持多窗口，需先修 GPUI/AppKit 的窗口销毁路径，再改工作区模型。

## 替代方案

- 多窗口：工作区、焦点与 CEF 视图归属都要重做，且当前 GPUI 版本有已知崩溃点。

## 证据

`crates/app/src/shell_actions.rs:148-153`、`crates/app/src/keymap_spec.rs:172-176`。
