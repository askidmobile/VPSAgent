# tools — инструменты агента (vpsagent-runtime)

## Purpose [coverage: high -- 11 sources]

Подмодуль `crates/runtime/src/tools/` — реализация всех инструментов агента Фазы 1/2. Каждый инструмент — структура, реализующая трейт `Tool`. Инструменты получают контекст сессии (`ToolContext`), выполняют действие и возвращают текстовый результат модели.

Покрытие функциональных требований:
- **FR-011** — система инструментов: трейт `Tool`, реестр `Registry`, OpenAI-формат схем.
- **FR-016** — файловые операции: `read`, `write`, `edit`, `multi_edit`, `ls`.
- **FR-017** — todo-трекер: `todo` (create/update/list/clear).
- **FR-018** — shell: `shell` (sh -c, таймаут).
- **FR-019** — поиск: `grep` (ripgrep-семантика через `ignore`).
- **FR-020** — `apply_patch` (unified diff / список замен).
- **FR-021** — `web_fetch` (URL → текст, SSRF-защита C3).
- **FR-022** — `task` (спавн субагента).
- **FR-023** — `task_list`, `task_output`, `task_stop`.
- **FR-024** — `send_message` (межагентные сообщения).
- **FR-051** — `create_skill` (только главный агент).
- **FR-075** — чтение изображений: **не реализовано** в текущей `Read` (только `read_to_string`, текст).

Зависимости: используется `vpsagent-core` (Error, EventKind, Id, AgentStatus), `vpsagent-storage` (Storage), `crate::pending` (PendingPermissions, PendingRequests), `crate::subagent` (SubagentManager), `crate::skills` / `crate::skills_validate`.

## Architecture [coverage: high -- 11 sources]

```
tools/
├── mod.rs          — Tool trait, ToolContext, ToolOutput, Registry
├── fs.rs           — Read, Write, Edit, MultiEdit, Ls + resolve_checked/check_bounds (C2)
├── shell.rs        — Shell
├── search.rs       — Grep (ignore crate)
├── apply_patch.rs  — ApplyPatch (unified diff / edits)
├── todo.rs         — Todo, TodoState, TodoItem, TodoStatus, TodoPriority
├── web.rs          — WebFetch + SSRF-защита (check_ssrf, is_private_ip)
├── task.rs         — TaskSpawn, TaskList, TaskOutput, TaskStop
├── ask_user.rs     — AskUser (main-only)
├── send_message.rs — SendMessage
└── create_skill.rs — CreateSkill (main-only)
```

Точка входа — `Registry::phase1(is_main)` в [mod.rs](../../crates/runtime/src/tools/mod.rs). Регистрирует все встроенные инструменты; при `is_main=true` добавляет `AskUser` и `CreateSkill`.

## Talks To [coverage: high -- 11 sources]

- **SubagentManager** (`ctx.subagents`): `task`, `task_list`, `task_output`, `task_stop`, `send_message` — спавн, листинг, чтение вывода, прерывание, отправка сообщений субагентам.
- **PendingRequests** (`ctx.pending_requests`): `ask_user` — регистрирует oneshot-канал для ответа пользователя (C15), ждёт до 120 сек.
- **PendingPermissions** (`ctx.pending`): объявлен в `ToolContext`, используется外围 permission-флоу (C1), не напрямую инструментами.
- **event_tx** (`ctx.event_tx`): `ask_user` отправляет `EventKind::UserInputRequest`; `task` клонирует канал для субагента.
- **Storage** (`ctx.storage`): для записи сообщений субагента (используется в subagent-менеджере, не напрямую инструментами).
- **TodoState** (`ctx.todo_state`): `todo` — единственный инструмент, мутирующий разделяемое состояние (`Arc<AsyncMutex<Vec<TodoItem>>>`).
- **crate::skills / skills_validate**: `create_skill` — парсинг и валидация сгенерированного скилла (D1).
- **crate::truncate**: `web_fetch` — char-safe обрезка до 30k символов (C4).

## API Surface [coverage: high -- 11 sources]

### Tool trait ([mod.rs:80](../../crates/runtime/src/tools/mod.rs))
```rust path=../../crates/runtime/src/tools/mod.rs start=79
pub trait Tool: Send + Sync {
    fn name(&self) -> &'static str;
    fn description(&self) -> &'static str;
    fn schema(&self) -> Value;
    async fn run(&self, input: Value, ctx: &ToolContext) -> ToolOutput;
}
```

### ToolContext ([mod.rs:28](../../crates/runtime/src/tools/mod.rs))
Поля: `cwd`, `session_id`, `agent_id`, `subagents`, `event_tx`, `storage`, `pending` (C1), `pending_requests` (C15), `todo_state` (C14), `allow_paths` (C2).

### ToolOutput ([mod.rs:58](../../crates/runtime/src/tools/mod.rs))
`ToolOutput { content: String, is_error: bool }` + конструкторы `ok()` / `err()`.

### Registry ([mod.rs:95](../../crates/runtime/src/tools/mod.rs))
- `phase1(is_main: bool) -> Registry` — встроенный набор Фазы 1/2.
- `register(Arc<dyn Tool>)` — добавить инструмент.
- `get(&str) -> Option<Arc<dyn Tool>>` — по имени.
- `schemas() -> Vec<Value>` — все инструменты в OpenAI tool-use формате (`{type: "function", function: {name, description, parameters}}`).
- `filter(&HashSet<&str>) -> Registry` — сужение набора (для субагентов).
- `run(&str, Value, &ToolContext) -> Result<ToolOutput>` — вызов по имени; неизвестное имя → `Error::PermissionDenied`.

### Инструменты и схемы

| Имя | Файл | FR | Параметры |
|---|---|---|---|
| `read` | fs.rs | FR-016 | `path` (req), `offset` (1-индекс, default 1), `limit` (default 2000) |
| `write` | fs.rs | FR-016 | `path` (req), `content` (req) |
| `edit` | fs.rs | FR-016 | `path` (req), `old_string` (req), `new_string` (req), `replace_all` (bool, default false) |
| `multi_edit` | fs.rs | FR-016 | `path` (req), `edits` (req, array of `{old_string, new_string}`) |
| `ls` | fs.rs | FR-016 | `path` (default ".") |
| `shell` | shell.rs | FR-018 | `command` (req), `timeout_secs` (default 120) |
| `grep` | search.rs | FR-019 | `pattern` (req, Rust regex), `path` (default "."), `mode` (content/files/count), `include` (glob) |
| `apply_patch` | apply_patch.rs | FR-020 | `path` (req), `patch` (unified diff) ИЛИ `edits` (array), `anyOf: [patch, edits]` |
| `todo` | todo.rs | FR-017 | `action` (req, create/update/list/clear), `todos` (для create), `index`+`status` (для update) |
| `web_fetch` | web.rs | FR-021 | `url` (req, http(s)://) |
| `task` | task.rs | FR-022 | `definition` (req), `task` (req), `fork` (bool, default false) |
| `task_list` | task.rs | FR-023 | (без параметров) |
| `task_output` | task.rs | FR-023 | `id` (req, UUID) |
| `task_stop` | task.rs | FR-023 | `id` (req, UUID) |
| `send_message` | send_message.rs | FR-024 | `agent_id` (req), `message` (req) |
| `ask_user` | ask_user.rs | — | `prompt` (req), `options` (array, maxItems 4) — **main-only** |
| `create_skill` | create_skill.rs | FR-051 | `name` (req), `description` (req), `body` (req) — **main-only** |

## Data [coverage: medium -- 3 sources]

- **TodoState** ([todo.rs:41](../../crates/runtime/src/tools/todo.rs)) — `Arc<AsyncMutex<Vec<TodoItem>>>`, одно на агента, живёт между витками. Не персистится — теряется при рестарте сессии.
- **TodoItem** — `{content: String, status: TodoStatus (pending/in_progress/completed), priority: TodoPriority (high/medium/low)}`.
- **Скиллы** — `create_skill` пишет `.vpsagent/skills/{name}.md` в `ctx.cwd`. Файлы персистентны.

Инструменты stateless (кроме `todo` и `create_skill`): `read`/`write`/`edit`/`shell`/`grep`/`web_fetch`/`task*`/`ask_user`/`send_message` не хранят состояние между вызовами.

## Key Decisions [coverage: medium -- 4 sources]

- **OpenAI-формат схем** ([mod.rs:147](../../crates/runtime/src/tools/mod.rs)): `Registry::schemas()` упаковывает каждый инструмент в `{type: "function", function: {name, description, parameters}}` — совместимость с OpenAI tool-use API.
- **Сужение прав субагентов** (`filter()`): реестр можно урезать до подмножества имён — субагенты не получают `ask_user`, `create_skill` и др.
- **C2 sandboxing** ([fs.rs:9](../../crates/runtime/src/tools/fs.rs)): `resolve_checked` каноникализует путь, `check_bounds` проверяет `starts_with(cwd)` или `starts_with(allow_paths)`. Защита от path traversal, симлинков. Для несуществующих файлов (write) — каноникализация родителя + создание каталогов.
- **SSRF-защита C3** ([web.rs:79](../../crates/runtime/src/tools/web.rs)): `check_ssrf` резолвит хост, отклоняет private/loopback/link-local/multicast IP (v4 и v6). Редиректы ограничены 3, каждый проверяется.
- **Atomicity apply_patch**: unified diff или список замен — либо все применяются, либо ни одна (ошибка на первой неработающей замене).
- **Todo single in_progress** ([todo.rs:68](../../crates/runtime/src/tools/todo.rs)): `enforce_single_in_progress` оставляет первый in_progress, остальные → pending. update на in_progress сбрасывает прежний.

## Gotchas [coverage: high -- 8 sources]

- **FR-075 не реализован**: `Read` использует `std::fs::read_to_string` — бинарные/изображения упадут. Нет image-handling.
- **shell timeout не применяется** ([shell.rs:31](../../crates/runtime/src/tools/shell.rs)): `timeout_secs` распарсен в `_timeout`, но `tokio::time::timeout` не используется. Команда может работать дольше 120с. `kill_on_drop(true)` есть, но таймаута нет.
- **apply_patch unified diff — упрощённая реализация** ([apply_patch.rs:123](../../crates/runtime/src/tools/apply_patch.rs)): `apply_unified_diff` не учитывает номера строк из `@@`-маркеров, ищет по `trim()`-совпадению, вставляет `+`-строки в конец. Неполный diff может примениться некорректно. Режим `edits` надёжнее.
- **grep include-glob — примитивный** ([search.rs:112](../../crates/runtime/src/tools/search.rs)): `matches_glob` поддерживает только `*.ext` (suffix) и точное имя. Полноценный glob — Фаза 2.
- **grep лимиты**: обрезка на 500 совпадений, режим `content` — 200 строк. Большие репозитории могут не показать все результаты.
- **strip_html — грубая** ([web.rs:138](../../crates/runtime/src/tools/web.rs)): split_whitespace + флаг in_tag. Комментарий: "В Фазе 2 заменим на нормальный конвертер". Может ломать контент внутри `<pre>`, атрибуты.
- **ask_user таймаут 120с** ([ask_user.rs:19](../../crates/runtime/src/tools/ask_user.rs)): `ASK_USER_TIMEOUT` жёстко зашит. Нет пользовательской настройки. При таймауте — `pending_requests.cancel()`.
- **MultiEdit не проверяет уникальность old_string** ([fs.rs:359](../../crates/runtime/src/tools/multi_edit.rs)): применяет `replacen(old, new, 1)` — первое вхождение. В отличие от `Edit`, не требует уникальности.
- **TaskStop / TaskOutput — UUID parse** ([task.rs:108](../../crates/runtime/src/tools/task.rs)): некорректный id → `ToolOutput::err("некорректный id")` без подробностей.
- **create_skill не регистрирует в runtime** ([create_skill.rs:57](../../crates/runtime/src/tools/create_skill.rs)): пишет файл, валидирует, но не добавляет в активный реестр скиллов — потребуется перезагрузка/реинициализация.
- **ToolContext::default() паникует** ([mod.rs:52](../../crates/runtime/src/tools/mod.rs)): `panic!("ToolContext требует инициализации полей")` — нельзя создать через `Default`.

## Sources [coverage: high -- 11 sources]

- [mod.rs](../../crates/runtime/src/tools/mod.rs) — Tool trait, ToolContext, ToolOutput, Registry, phase1
- [fs.rs](../../crates/runtime/src/tools/fs.rs) — Read, Write, Edit, MultiEdit, Ls, resolve_checked, check_bounds
- [shell.rs](../../crates/runtime/src/tools/shell.rs) — Shell
- [search.rs](../../crates/runtime/src/tools/search.rs) — Grep, matches_glob
- [apply_patch.rs](../../crates/runtime/src/tools/apply_patch.rs) — ApplyPatch, apply_unified_diff
- [todo.rs](../../crates/runtime/src/tools/todo.rs) — Todo, TodoState, TodoItem, TodoStatus, TodoPriority, render
- [web.rs](../../crates/runtime/src/tools/web.rs) — WebFetch, check_ssrf, is_private_ip, strip_html
- [task.rs](../../crates/runtime/src/tools/task.rs) — TaskSpawn, TaskList, TaskOutput, TaskStop
- [ask_user.rs](../../crates/runtime/src/tools/ask_user.rs) — AskUser
- [send_message.rs](../../crates/runtime/src/tools/send_message.rs) — SendMessage
- [create_skill.rs](../../crates/runtime/src/tools/create_skill.rs) — CreateSkill