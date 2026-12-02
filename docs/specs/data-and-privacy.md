# 数据与隐私

> 读者：下一个会话的 AI。表结构、路径与错误语义均来自源码；行号为 2026-12-02 的工作区。
> 范围：SQLite schema 与迁移、查询语义、设置键、工作区落库、Keychain、私密数据边界、存储故障降级。
> 不在本规格：界面如何展示这些数据见 `address-bar-and-search.md` / `tasks-and-workspace.md`。

## 1. 文件位置

| 数据 | 路径 | 依据 |
| --- | --- | --- |
| 历史 / 书签 / 任务 / 设置 / 密码元数据 | `$HOME/Library/Application Support/Min-Next/history.db` | `crates/app/src/platform.rs:79-84`、`crates/app/src/main.rs:287` |
| CEF profile / cache | `…/Min-Next/cef` | `crates/app/src/platform.rs:86-89` |
| 下载 | `$HOME/Downloads` | `crates/app/src/platform.rs:91-98` |
| 密码本体 | macOS 登录 Keychain，服务名 `dev.min-next.passwords:{origin}` | `crates/app/src/password.rs:32` |

- `HOME` 缺失时，应用数据目录退化为 `std::env::temp_dir()/min-next`，下载目录退化为临时目录（`crates/app/src/platform.rs:79-98`）。
- 单文件、单连接（`rusqlite` bundled），无 WAL、无 `busy_timeout`、无连接池、无 async（`crates/storage/src/lib.rs:95-97`）。

## 2. 打开与迁移

`Storage::open` 顺序：建父目录 → `Connection::open` → 注册 SQL 函数 → `PRAGMA foreign_keys=ON` → `migrate`（`crates/storage/src/lib.rs:119-128`）。

- 版本记在 `PRAGMA user_version`，当前 `SCHEMA_VERSION = 10`（`crates/storage/src/lib.rs:18`）。
- 版本高于支持值 → `StorageError::SchemaTooNew { found, supported }`，文案 `database schema v{found} is newer than supported v{supported}`，打开失败（`crates/storage/src/lib.rs:20-28`、`crates/storage/src/schema.rs:112-118`）。
- 每个版本一个事务：`execute_batch` + `pragma_update(user_version)`，失败停在上一版（`crates/storage/src/schema.rs:119-199`）。

| 版本 | 内容 |
| --- | --- |
| v1 | `history(id, url UNIQUE, title, visited_at, visit_count)` + `idx_history_visited_at` |
| v2 | FTS5 `history_fts`（外部内容，`unicode61`）+ `ai/ad/au` 触发器 + 初始 `rebuild` |
| v3 | `tasks` / `tabs` / `meta` + `idx_tabs_task` |
| v4 | `tasks.collapsed`、`tasks.created_at` |
| v5 | `bookmarks` + `idx_bookmarks_created` |
| v6 | `tabs.private` |
| v7 | `closed_tabs` + `idx_closed_tabs_task` |
| v8 | `bookmarks.tags`（JSON 文本，默认 `'[]'`） |
| v9 | `passwords` + `idx_passwords_origin` |
| v10 | `tabs.last_activity` |

- 迁移不是幂等的：v8/v9/v10 只靠 `user_version` 判断，结构落后但版本号已高时不会自愈。
- 测试用伪造旧库覆盖 v1→10、v3→10、v7→10、v8→10（`crates/storage/src/tests.rs:475-591`）。

## 3. 表与约束

| 表 | 字段 | 约束 / 索引 |
| --- | --- | --- |
| `history` | id, url, title, visited_at, visit_count | `url UNIQUE`；`idx_history_visited_at(visited_at DESC)` |
| `history_fts` | url, title | FTS5 `content='history'`、`content_rowid='id'` |
| `tasks` | id, name, position, active_tab_id, collapsed, created_at | `active_tab_id` 无外键 |
| `tabs` | id, task_id, url, title, position, private, last_activity | `task_id REFERENCES tasks(id) ON DELETE CASCADE` |
| `closed_tabs` | id, task_id, url, title, position | 同上，按任务整段重写 |
| `bookmarks` | id, url, title, created_at, tags | `url UNIQUE`；tags 为 JSON 数组文本 |
| `passwords` | id, origin, username, created_at | `UNIQUE(origin, username)` |
| `meta` | key, value | `key` 主键；设置与 `selected_task` 都放这里 |

- 写入语义：history / bookmarks / passwords 用 `INSERT … ON CONFLICT DO UPDATE`（重复访问刷新标题、时间与计数）；tasks / tabs 按 id upsert；closed_tabs 先删该任务再全量插入（`crates/storage/src/lib.rs:143-221`）。
- 工作区保存是**单事务**：任务 upsert → 标签 upsert → 重写 closed_tabs → 删除工作区中已不存在的 tabs/tasks → 写 `selected_task`（`crates/storage/src/lib.rs:144-219`）。
- 删除任务依赖 `foreign_keys=ON` 级联清理 tabs / closed_tabs。
- `delete_missing` 在 ids 为空时清空整张表；占位符数等于行数，未分批，超大工作区可能触碰 SQLite 变量上限（`crates/storage/src/lib.rs:101-116`）。

## 4. 查询语义

| 方法 | 语义 | 依据 |
| --- | --- | --- |
| `record_visit` | 只接受 `http(s)`，空/`about:blank` 静默忽略；重复 URL 刷新 title 与时间、`visit_count+1` | `crates/storage/src/history.rs:8-27` |
| `suggest` | 空查询回退最近访问；非空走 FTS 前缀，排序 `URL 前缀 → bm25 → visit_count → id`；FTS 无结果回退 LIKE 扫描 | `crates/storage/src/history.rs:35-90` |
| `top_sites` | `WHERE url LIKE 'http%'`，按 `visit_count DESC, visited_at DESC, id DESC` | `crates/storage/src/history.rs:109-116` |
| `list_history` | 子串 `%q%`，按 `visited_at DESC, id DESC`，不走 FTS | `crates/storage/src/history.rs:130-147` |
| `visit_count` | 返回历史行数（去重后的 URL 数），不是累计访问次数 | `crates/storage/src/history.rs:171-174` |
| `list_bookmarks` | 空查询按 `created_at DESC`；有查询时 URL 前缀 / 标题前缀优先；多标签 AND、前缀、大小写不敏感 | `crates/storage/src/bookmarks.rs:167-197` |
| `all_tags` | 全表载入内存后合并去重，按 count DESC、名称 ASC；无上限 | `crates/storage/src/bookmarks.rs:79-101` |
| `password_usernames` | 按 origin 取用户名，自动填充只取最新一条 | `crates/storage/src/passwords.rs:35-43` |
| `clear_history` / `remove_history` | 前者返回删除行数，后者返回是否命中 | `crates/storage/src/history.rs:159-169` |

- FTS 查询构造：按空白切分、只保留字母数字、包成 `"tok"*`；全空则跳过 FTS（避免标点导致语法错误）（`crates/storage/src/schema.rs:207-224`）。
- LIKE 统一 `ESCAPE ''`，转义 `\ % _`（`crates/storage/src/schema.rs:251-263`）。
- 时间精度为 Unix 秒；同秒并列用 id 打破（`crates/storage/src/schema.rs:226-231`）。

## 5. 设置键

`meta` 表是设置唯一落点（`crates/storage/src/lib.rs:304-322`）。已使用的键：

| 键 | 默认 | 解析 |
| --- | --- | --- |
| `search_engine` | `DuckDuckGo` | 非法值回落 DDG |
| `startup_tab_option` | `2` | 1/2/3，其它按 2 |
| `record_history` | `true` | 只有字面 `"false"` 关闭 |
| `show_divider_between_tabs` | `false` | 只有字面 `"true"` 开启 |
| `passwords_never_save_domains` | `[]` | JSON 字符串数组 |
| `custom_bangs` | `[]` | JSON `CustomBang` 数组 |
| `bang_counts` | `{}` | JSON map |
| `selected_task` | 无 | 任务 id 字符串；解析失败视为无 |

- 设置值无 schema 校验、无版本号，任意字符串原样存取；解析失败一律取默认（`crates/app/src/shell.rs:127-284`）。
- 设置写入失败只记 `debug!`，不提示用户（`crates/app/src/settings.rs:41-93`）。

## 6. 工作区落库

- 落库触发：host loop 每 480 ms 检查一次，签名不变就不写（`crates/app/src/host_loop.rs:33,504-507`、`crates/app/src/shell_workspace.rs:13-33`）。
- 保存失败：`workspace save: {error}`，签名不更新，下个周期重试（`crates/app/src/shell_workspace.rs:126-131`）。
- 恢复语义：tasks 按 `position ASC`，tabs 按 `(task_id, position)`；closed_tabs 按 position 追加；空任务列表返回 `None`（`crates/storage/src/lib.rs:223-296`）。
- 不持久化：每标签缩放、loading、前进/后退能力、崩溃与加载错误、UI 开关。

## 7. 密码与 Keychain

- SQLite 只存 `origin / username / created_at`；密码本体在登录 Keychain（`crates/storage/src/lib.rs:48-55`）。
- 写入用 `security add-generic-password -U … -w`，密钥经 stdin 写两遍，不出现在进程参数；读取用 `find-generic-password -w`；删除用 `delete-generic-password`（`crates/app/src/password.rs:93-153`）。
- Keychain 写失败 → 删除刚插入的元数据行并记 `passwords: keychain save failed for {origin}`（`crates/app/src/password.rs:247-256`）。
- 自动填充前重新校验当前标签 origin 与请求一致，避免串站（`crates/app/src/host_loop.rs:408-424`、`crates/app/src/password.rs:59-61`）。

## 8. 私密数据边界

- 私密标签不写历史、不进建议、不保存密码、不取 favicon；拦截发生在 app 层，storage 的 history 表没有 private 列（`crates/app/src/navigation.rs:160-171`、`crates/storage/src/schema.rs:100-109`）。
- 私密标签使用内存 request context，paint 与网络缓存不落盘；每个私密标签一个独立 context，标签关闭时释放，因此私密标签之间也不共享登录态（`crates/browser-engine/src/cef_backend/mod.rs`）。
- 不写遥测、无账号、无云同步。

## 9. 故障与降级

| 场景 | 行为 | 依据 |
| --- | --- | --- |
| 数据库打不开（IO / SQLite / 版本过高） | `warn!("history storage unavailable: {error}")`，`storage = None`，浏览器继续可用但全部不持久化 | `crates/app/src/main.rs:287-293` |
| 工作区读取失败 | `warn!("workspace restore failed: {error}")`，按无工作区启动 | `crates/app/src/main.rs:294-303` |
| 单条写入失败 | 只记 `debug!`，界面不变 | 各处 |
| tags JSON 损坏 | 解码为空，下次保存覆盖 | `crates/storage/src/schema.rs:247-249` |
| 时间取不到 | 时间戳落 0 | `crates/storage/src/schema.rs:226-231` |

## 10. 已知缺口

- 没有历史容量上限、按时间清理、VACUUM 或归档；只有显式删除与清空（`crates/storage/src/history.rs:159-169`）。
- `add_bookmark` 是“读 tags → 内存合并 → 写回”，没有事务包裹；并发写会丢标签（当前单连接单线程未触发）（`crates/storage/src/bookmarks.rs:20-43`）。
- 无升级前备份、无降级路径；旧版本代码打开新库会静默失去全部持久化。
- `SCHEMA_VERSION` 与 `migrate` 末尾硬编码的 `10` 需人工同步；迁移块是 10 段重复代码。
- 测试缺口：`SchemaTooNew`、`open` 的 IO 失败、`save_workspace` 回滚、以 v2/v4/v5/v6/v9 为起点的迁移、`limit = 0`。

## 11. 验收状态

`cargo test -p storage` 20 项通过（2026-11-30）：历史 upsert/FTS 触发器、top sites 排序、前缀优先、空查询回退、迁移 v1/v3/v7/v8→v10、工作区往返与删行、书签标签 AND 过滤与 LIKE 转义、密码唯一性、清空历史后 FTS 无残留。
