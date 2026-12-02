# 任务与工作区

> 读者：下一个会话的 AI。行为与数字均来自源码；行号为 2026-12-02 的工作区。
> 范围：Min 式任务（任务=命名标签组）、任务面板、启动策略、工作区持久化、任务相关 bang。
> 不在本规格：标签本身的渲染与快捷键见 `window-and-tabs.md`，SQLite 表结构见 `data-and-privacy.md`。

## 1. 任务模型

`Task`（`crates/app/src/types.rs:189-200`）：

| 字段 | 语义 | 持久化 |
| --- | --- | --- |
| `id` | 任务 id（u64，恢复时取 `max+1`） | 是 |
| `name` | 任务名，默认 `Task 1` / `Task {n}` | 是 |
| `tabs: Vec<TabInfo>` | 任务内标签，顺序即标签栏顺序 | 是（逐字段，见 data 规格） |
| `active: usize` | 选中标签的下标 | 是（存 `active_tab_id`） |
| `collapsed` | 任务面板里的折叠状态 | 是 |
| `created_at` | 创建时间（Unix 秒） | 是 |
| `closed: Vec<(String, String)>` | 任务级关闭标签栈（url, title），最旧在前 | 是 |
| `drop_hint` | 跨任务拖动后 600 ms 高亮 | 否 |

- 选中任务是全局单值 `Shell.selected`；同一时刻只有一个任务在前台（`crates/app/src/main.rs:140-141`）。
- 任务内标签按 `last_activity` 排序展示：最近活动的标签在前；新建或选中标签会刷新该时间（`crates/app/src/min_rules.rs:102-108`、`crates/app/src/tabs.rs:210`）。

## 2. 任务操作

- **新建**：`⌘N` 或 File 菜单 / 命令面板。先显示 600 ms overlay，再打开地址编辑框（对齐 Min `addTaskFromMenu`）（`crates/app/src/tasks.rs:9-40`、`crates/app/src/min_rules.rs:96-100`）。
- **切换**：`⌘]` 下一个、`⌘[` 上一个；直选 `⇧⌥⌘1`–`⇧⌥⌘9`，1 基编号，跳过折叠任务（`crates/app/src/tasks.rs:56-69`、`crates/app/src/min_rules.rs:55-65`）。
- **重命名**：任务面板中点任务名进入内联输入框，回车提交、Esc 取消（`crates/app/src/task_sheet.rs:87-105`）。
- **删除**：任务面板行右侧 Trash 图标。删除后若没有任务，新建 `Task 1` + 空标签；被删任务的标签一并丢弃（`crates/app/src/tasks.rs:121-152`）。
- **折叠**：任务名左侧 `▾` / `▸`，点击切换（`crates/app/src/task_sheet.rs:43`）。
- **打开面板**：`⇧⌘E`、`≡` 按钮、View 菜单 `Task Sheet`、命令面板 `Open Task Sheet`（`crates/app/src/tasks.rs:416`、`crates/app/src/menu.rs:42`、`crates/app/src/palette.rs:51`）。
- **跨任务移动**：把标签拖到任务面板中的另一任务；源任务被移空时自动补一个空标签（`crates/app/src/tab_move.rs:34-88`、`crates/app/src/tab_move.rs:66-70`）。
- **专注模式**：新建/切换/删除任务与 `!task` 类 bang 被拦截，只弹一次说明（`crates/app/src/menu.rs:57-66`）。

## 3. 任务面板

- 全窗口覆盖层，背景取 `page_bg`；顶部 36 px 条：左侧 `⌕` + 450×26 搜索框，右侧 `≡` 关闭（`crates/app/src/task_sheet.rs:253-300`）。
- 内容左右内边距 75 px；任务行 40 px，左侧标题、右侧 URL；私密标签前缀 `⊘ `（`crates/app/src/task_sheet.rs:156-208, 306`）。
- 任务头：17 px 半粗任务名、最近标签标题（40 字符 + `...`，最大 240 px 后省略）、日期、删除按钮（`crates/app/src/task_sheet.rs:95-147`）。
- 日期规则：仅当最后活动早于“今天 − 5 天”时显示 `Month D, YYYY`（`crates/app/src/min_rules.rs:111-120`）。
- 搜索：占位符 `Search tasks and tabs`；对 `url + " " + title` 做子串过滤；非空查询时无匹配标签的任务整段隐藏（`crates/app/src/shell.rs:45`、`crates/app/src/task_sheet.rs:35-42`）。
- 底部 `New Task` 按钮 44 px 高（`crates/app/src/task_sheet.rs:312-327`）。
- 行 ElementId 使用全局唯一的 `tab.id`，跨任务不会撞车（`crates/app/src/task_sheet.rs:168`）。

## 4. 启动策略

设置键 `startup_tab_option`，默认 `2`（`crates/app/src/shell.rs:132-136`）：

| 值 | 含义 | 行为 |
| --- | --- | --- |
| `1` | Reopen previous task | 恢复上次选中任务 |
| `2`（默认） | New task, keep old tabs | 前台新建 `Task {n}`，旧任务留在后台 |
| `3` | New task, discard old tabs | 丢弃旧标签，重置为 `Task 1`，id 计数器复位为 2 |
| 其它 | 按 `2` 处理 | — |

规则在 `crates/app/src/min_rules.rs:43-52`（`StartupPlan`），调用在 `crates/app/src/shell.rs:221-240`。

## 5. 恢复与自动折叠

- 恢复时 id 取现有最大值 +1；任务的标签为空则补一个空标签；`active_tab_id` 找不到时回退下标 0；`last_activity <= 0` 时回退到任务 `created_at` 或当前时间（`crates/app/src/shell.rs:137-211`）。
- 自动折叠：非选中任务若最后活动超过 7 天（严格大于）→ 恢复时折叠；用户已存的 `collapsed` 优先（`crates/app/src/min_rules.rs:123-125`、`crates/app/src/shell.rs:196-210`）。
- 选中的任务 id 存在 `meta.selected_task`（`crates/storage/src/lib.rs:207-218`）。

## 6. 工作区持久化

- 写盘时机：host loop 每 480 ms 检查一次，只有签名变化才写（`crates/app/src/host_loop.rs:33,504-507`）。
- 签名覆盖：选中任务 id；每任务 `id:name:active_tab_id:collapsed`；每标签 `id:url:title:private:last_activity`；每条关闭栈 `url:title`（`crates/app/src/shell_workspace.rs:13-33`）。
- 写入内容：`Workspace { tasks, selected_task_id }`，任务是 `WorkspaceTask { id, name, tabs, active_tab_id, collapsed, created_at, closed }`（`crates/storage/src/lib.rs:59-93`）。
- 不持久化：`zoom`、`is_loading`、`can_go_back/forward`、`crashed`、`load_error`、`drop_hint`、所有 UI 开关（`crates/app/src/types.rs:82-99`）。
- 写盘失败只记 `workspace save: {error}`，签名不更新，下一周期重试（`crates/app/src/shell_workspace.rs:126-131`）。
- 没有 storage（打不开库）时不做任何持久化，UI 仍可用（`crates/app/src/shell_workspace.rs:86-88`）。

## 7. 任务相关 bang

命令 bang 定义在 `crates/app/src/suggestions/bangs.rs:118-220`，参数解析在 `crates/app/src/tasks.rs:183-285`：

| bang | 行为 | 参数匹配顺序 |
| --- | --- | --- |
| `!task` | 切到指定任务 | 1 基序号 → 精确名（不区分大小写）→ 子串 |
| `!movetotask` | 把当前标签移到指定任务 | 同上；无匹配时创建新任务 |
| `!closetask` | 删除指定任务 | 同上 |
| `!nametask` | 重命名当前任务 | 新名字 |

- `!task` / `!movetotask` 的建议列表最多 8 条并排除当前任务（`crates/app/src/tasks.rs:217-231`）。面板可见时 ↑/↓ 选中行，Enter 切到/移到该任务；`!movetotask` 无匹配时最后一行是 `New task “…”`，Enter 走同一路径创建。
- 四个任务 bang 在专注模式下都直接返回，不修改任务（`crates/app/src/tasks.rs:274-285`）。

## 8. 失败与边界

| 场景 | 行为 | 依据 |
| --- | --- | --- |
| 恢复的标签列表为空 | 补一个空标签 | `crates/app/src/shell.rs:144-176` |
| `active_tab_id` 找不到 | 取 0 | 同上 |
| 删除不存在的任务/标签 | 静默返回 | `crates/app/src/tasks.rs:78-80,130-132` |
| 关闭栈超过 25 条 | 丢弃最旧 | `crates/app/src/tabs.rs:266-270` |
| 工作区保存失败 | 仅日志，重试 | `crates/app/src/shell_workspace.rs:126-131` |
| 任务名过长 | 面板输入框固定 280×28，无滚动/省略处理 | `crates/app/src/task_sheet.rs:87` |

## 9. 验收状态（2026-11）

- 启动三选项均实机验证；`⌘N` 600 ms 后进入地址编辑框有日志与截图；任务日期/默认折叠/最近标签摘要由 `min_rules` 单测覆盖。
- 未验证：跨任务拖拽的点击路径（环境无法合成拖拽）、任务面板搜索的键盘路径、超过 50 个标签的任务行命中。
