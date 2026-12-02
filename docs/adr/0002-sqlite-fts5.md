# 0002 数据层用 SQLite + FTS5

- 状态：已采纳
- 日期：2026-12-02 记录

## 背景

需要持久化历史、书签、任务工作区、设置与密码元数据，并支持历史全文搜索。

## 决定

单个 SQLite 文件 `history.db` 是唯一权威数据源；历史全文搜索用 FTS5 外部内容表 + 触发器维护；迁移按 `PRAGMA user_version` 逐版本递增，当前 v10。

## 后果

- 事务一致、单文件、无外部服务，备份即复制文件。
- 全部写操作是同步阻塞的单连接；没有 WAL、连接池或后台写线程。
- 迁移只向前，版本过高直接拒绝打开；没有备份/降级路径。
- 搜索后端没有抽象 trait，迁移到 Tantivy 需要替换 `Storage::suggest` 的实现。

## 替代方案

- 键值库（sled/redb）：工作区与关系查询要自己拼，FTS 也要另找。
- PostgreSQL：单机工具引入服务端与运维成本，不符合定位。

## 证据

`crates/storage/src/lib.rs:18,119-128`、`crates/storage/src/schema.rs:77-199`、`docs/specs/data-and-privacy.md`。
