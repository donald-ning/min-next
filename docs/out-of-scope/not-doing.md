# 明确不做（out of scope）

> 本文件只记录**已被否决**的产品范围决定；未实现但未否决的能力见 `docs/specs/page-capabilities.md` 第 13 节。
> 每条写一句理由；要重开某条，先在本文件删掉它并补一个 `docs/adr/` 记录。

## 1. 云同步与账号体系

不做：多设备同步、登录账号、服务端存储。

理由：Min Next 是单机单用户工具，引入账号会带来服务端运维、加密与隐私面，收益不抵成本。

## 2. 浏览器扩展（Chrome 扩展生态）

不做：加载/运行 Chrome 或自有格式扩展。

理由：需要完整的 extensions 子系统与权限模型，与“极简、可审计的 Rust 外壳”定位冲突；CEF 也不提供开箱即用的扩展宿主。

## 3. 广告与追踪拦截

不做：内置广告拦截、追踪防护、规则订阅。

理由：需要规则源、更新机制与逐站点例外，还要与站点权限模型一起设计；当前没有这套基础设施。

## 4. 自研网页引擎或 Chromium 分支

不做：自研渲染引擎、维护 Chromium fork。

理由：维护成本与安全响应不可承受；CEF 已提供 Chromium 兼容性，代价只是发行包体积。

## 5. 应用内明暗主题覆盖

不做：设置里强制 light / dark / 自定义主题。

理由：跟随 macOS 已覆盖日常；强制覆盖会与页面的 `prefers-color-scheme` 和站点主题冲突。当前只有 `MIN_NEXT_APPEARANCE` 环境变量用于调试。

## 6. 宣称 Windows / Linux 可用

不做：任何“跨平台已支持”的声明、跨平台发行包。

理由：只构建并运行验证过 macOS arm64；Windows CI 仅做 mock 引擎的 `cargo check` 且非阻塞。M0 未完成前不宣称跨平台（见 `docs/specs/page-capabilities.md` 验收状态）。

## 7. 直接读取 Apple Passwords 凭据

不做：通过 `ASAuthorizationPasswordProvider` 读取系统保存的密码。

理由：需要逐站点的 `com.apple.developer.associated-domains` entitlement 与网站 AASA 文件，通用浏览器无法满足；只提供“System Passwords…”设置深链。

## 8. 站点权限管理界面

不做：摄像头/麦克风/通知/地理位置等权限的设置页与逐站点授权 UI。

理由：当前没有权限模型，CEF 走默认行为；做完整权限系统需要先有站点身份与持久化授权，属于新的子系统。
