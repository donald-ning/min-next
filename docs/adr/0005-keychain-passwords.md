# 0005 密码存自有 Keychain 条目，不接 Apple Passwords

- 状态：已采纳
- 日期：2026-12-02 记录

## 背景

需要保存/自动填充登录凭据。macOS 有系统密码（Apple Passwords），但通用浏览器无法直接读取。

## 决定

密码本体写登录 Keychain 的通用密码项，服务名 `dev.min-next.passwords:{origin}`；SQLite 只存 origin/username/created_at 元数据；写入只经 `security` CLI，密钥从 stdin 传入，不进进程参数。

## 后果

- 不依赖 entitlement，任何开发签名的构建都能用。
- 与系统密码库分离，用户要在两处管理凭据；只提供“System Passwords…”深链。
- 自动填充只覆盖主 frame 登录表单，取该 origin 最新一个用户名。

## 替代方案

- `ASAuthorizationPasswordProvider`：需要逐站点 `com.apple.developer.associated-domains` entitlement 与 AASA 文件，通用浏览器无法满足（已确认）。
- 明文/自建加密库：安全性与系统集成都更差。

## 证据

`crates/app/src/password.rs:18-30,93-153`、`crates/storage/src/lib.rs:48-55`、`docs/out-of-scope/not-doing.md` 第 7 条。
