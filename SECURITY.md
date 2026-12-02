# 安全说明

Min Next 是本地单用户 macOS 桌面应用，没有服务端、没有账号、没有遥测。本文件记录安全边界与已知限制；威胁模型按“攻击者已在本机”设计，不依赖隐藏。

## 1. 信任边界

| 边界 | 说明 |
| --- | --- |
| 进程内 | `crates/app`（GPUI 外壳）、`crates/browser-engine`（CEF）、`crates/storage`（SQLite）同属一个用户会话 |
| 渲染进程 | CEF 多进程，开启 Chromium sandbox；没有 `--no-sandbox` 开关 |
| 页面 ↔ 宿主 | 唯一通道是 CEF 原生消息 router（`window.minNextPassQuery`）；密码查询只接受主 frame，origin 取真实 frame URL，页面不能冒充其他站点 |
| 网络 | 页面流量走 CEF；宿主直连请求（favicon、DuckDuckGo 即时答案与补全）走 `ureq`，**不读系统代理、不带 CEF cookies**，UA 固定 `Min-Next/0.1` |
| 磁盘 | SQLite 明文保存在 `~/Library/Application Support/Min-Next/history.db`；CEF profile 在 `…/cef`；下载写 `~/Downloads` |

## 2. 密钥与凭据

- 仓库不提交 `.env`、私钥或凭据文件；`.gitignore` 覆盖 `.env`、`.env.*`（保留 `.env.example`）、`*.pem`、`*.key`、`*.p12`、`*.pfx`、`credentials.json`。
- 项目没有必需的启动环境变量：`RUST_LOG`、`MIN_NEXT_* ` 都是可选的诊断开关；构建期只需可选的 `CEF_PATH`。因此没有“缺键拒绝启动”的检查。
- 密码本体只写 macOS 登录 Keychain（服务名 `dev.min-next.passwords:{origin}`），SQLite 只存 origin / username / created_at。
- Keychain 写入通过 `security` CLI，密码从 stdin 传入两遍，不出现在进程参数或日志里；`PasswordPayload` 的 `Debug` 输出固定为 `<redacted N bytes>`。
- 日志里不打印密码、cookie 或页面内容；`BrowserEvent::log_label()` 对密码事件单独脱敏。

## 3. 数据与隐私

- 私密标签：独立的内存 request context，不写历史、不保存密码、不取 favicon；同一次运行内共享，退出丢弃。
- 历史/书签/工作区都是明文 SQLite；这是本地单用户工具的取舍，不是加密存储。整机被攻破时这些数据可被读取。
- 不收集遥测；不发账号信息；没有云同步（见 `docs/out-of-scope/not-doing.md`）。
- `Clear History` 只删历史行；书签与密码需分别删除。

## 4. 危险操作

- 本项目没有 `DROP TABLE`、`rm -rf`、`git reset --hard` 或强推脚本。
- 任何删除/覆盖数据库或强制重写历史的分支，必须经用户明确同意后才执行。
- 迁移只向前；数据库版本高于代码支持版本时拒绝打开，不尝试降级或重建。

## 5. 已知限制

- 发行包未签名、未公证；Gatekeeper 在其他机器上会警告。用 `scripts/package-dmg.sh` 产出的 DMG 带 SHA-256，但签名需自备开发者证书。
- 没有自动更新，也没有崩溃上报。
- 页面权限（摄像头/麦克风/定位）走 CEF 默认行为，没有逐站点授权 UI（见 out-of-scope 第 8 条）。
- 远程补全与即时答案会把地址栏输入发给 DuckDuckGo；仅在该引擎下启用，私密标签跳过。

## 6. 报告问题

发现安全问题请开 issue 或直接联系仓库所有者，不要在公开 issue 里贴可复现的凭据或用户数据。
