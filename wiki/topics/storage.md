# storage — vpsagent-storage

Крейт персистентного хранилища: SQLite-база сессий, сообщений, агентов и событий. Асинхронный доступ через одну `tokio-rusqlite`-коннекцию (call-паттерн). Покрывает FR-005 (хранилище сессий/сообщений/событий).

## Purpose [coverage: medium -- 3 sources]

`vpsagent-storage` инкапсулирует всю работу с SQLite: открытие базы, миграции схемы, CRUD-операции над сессиями, агентами, сообщениями и событиями. Крейт предоставляет тип `Storage` — `Clone`-обёртку над `tokio_rusqlite::Connection`, через которую остальные крейты проекта (демон, mcp-serve) читают и пишут состояние.

Крейт зависит от `vpsagent-core` (доменные типы: `Session`, `AgentInfo`, `Message`, `Event`, `Id`, enum'ы статусов/ролей). Внешние потребители — daemon-крейт и mcp-serve, открывающий вторую коннекцию к той же базе (см. H25 ниже).

Покрывает требование FR-005: персистентное хранилище сессий, истории сообщений и лога событий для replay.

## Architecture [coverage: high -- 7 sources]

Структура крейта:

```
crates/storage/
├── Cargo.toml
└── src/
    ├── lib.rs          — Storage::open, call-паттерн
    ├── schema.rs       — MIGRATIONS: CREATE TABLE/INDEX, idempotent
    └── repos/
        ├── mod.rs      — pub mod re-exports
        ├── sessions.rs — create/list/get session
        ├── agents.rs   — upsert/list agents
        └── events.rs   — insert/list messages, append_event, events_since
```

Точка входа — [lib.rs](../../crates/storage/src/lib.rs) `Storage::open`. Схема — [schema.rs](../../crates/storage/src/schema.rs), массив `MIGRATIONS: &[&str]` выполняется batch'ем при открытии. Репозитории реализованы как `impl Storage` блоки в отдельных файлах, подключённых через [repos/mod.rs](../../crates/storage/src/repos/mod.rs).

Call-паттерн: каждый метод репозитория вызывает `self.call(|conn| { ... })`, где замыкание работает с raw `rusqlite::Connection` и возвращает `tokio_rusqlite::Result<T>`. `Storage::call` ([lib.rs:40](../../crates/storage/src/lib.rs)) делегирует в `conn.call(f).await` и мапит ошибку через `anyhow`.

## Talks To [coverage: medium -- 2 sources]

Зависимости ([Cargo.toml](../../crates/storage/Cargo.toml)):

- `vpsagent-core` (path `../core`) — доменные типы: `Session`, `SessionStatus`, `AgentInfo`, `AgentKind`, `AgentStatus`, `TokenUsage`, `Message`, `Role`, `ContentBlock`, `Event`, `EventKind`, `Id` (= `uuid::Uuid`).
- `tokio-rusqlite` + `rusqlite` — асинхронный и синхронный SQLite-драйвер.
- `serde` / `serde_json` — сериализация `ContentBlock` в `messages.content`, `EventKind` в `events.payload`.
- `chrono` — `Utc::now()`, RFC3339-форматирование timestamp'ов.
- `uuid` — генерация и парсинг ID сессий/агентов/сообщений.
- `anyhow` — тип ошибок всех методов.
- `tracing` — объявлен в зависимостях, но в исходниках репозиториев не используется.

Межкрейт-вызовы: `vpsagent-storage` → `vpsagent-core` (только чтение типов). Обратных вызовов нет. Внешние крейты (daemon, mcp-serve) создают `Storage` через `Storage::open` и вызывают методы репозиториев.

## API Surface [coverage: medium -- 4 sources]

### Storage ([lib.rs](../../crates/storage/src/lib.rs))

- `pub struct Storage` — `#[derive(Clone)]`, поле `conn: Connection` (private).
- `pub async fn open(path: impl AsRef<Path>) -> anyhow::Result<Self>` — открывает базу, включает WAL + foreign_keys, применяет миграции, выполняет v0.2→v0.3 миграцию колонки `provider`.
- `pub(crate) async fn call<F, T>(&self, f: F) -> anyhow::Result<T>` — внутренний API, выполняет замыкание на raw-коннекции. `F: FnOnce(&mut rusqlite::Connection) -> tokio_rusqlite::Result<T> + Send + 'static`, `T: Send + 'static`.

### Sessions ([sessions.rs](../../crates/storage/src/repos/sessions.rs))

- `pub async fn create_session(&self, cwd: &str, model: Option<&str>) -> anyhow::Result<Session>` — генерирует `Uuid::new_v4()`, title = `"Session {YYYY-MM-DD HH:MM}"`, status `active`.
- `pub async fn list_sessions(&self) -> anyhow::Result<Vec<Session>>` — `ORDER BY updated_at DESC`.
- `pub async fn get_session(&self, id: Id) -> anyhow::Result<Option<Session>>` — по `id`.

### Agents ([agents.rs](../../crates/storage/src/repos/agents.rs))

- `pub async fn upsert_agent(&self, agent: &AgentInfo) -> anyhow::Result<()>` — `INSERT ... ON CONFLICT(id) DO UPDATE` (обновляет `status`, `last_action`, `tokens_input`, `tokens_output`, `provider`).
- `pub async fn list_agents(&self, session_id: Id) -> anyhow::Result<Vec<AgentInfo>>` — `ORDER BY created_at`.

### Events / Messages ([events.rs](../../crates/storage/src/repos/events.rs))

- `pub async fn insert_message(&self, msg: &Message) -> anyhow::Result<()>` — сериализует `content: Vec<ContentBlock>` в JSON.
- `pub async fn list_messages(&self, session_id: Id) -> anyhow::Result<Vec<Message>>` — `ORDER BY created_at`, десериализует content из JSON.
- `pub async fn append_event(&self, session_id: Id, agent_id: Option<Id>, kind: EventKind) -> anyhow::Result<Event>` — присваивает `seq = MAX(seq)+1` в транзакции, возвращает `Event` с заполненным `seq`.
- `pub async fn events_since(&self, session_id: Id, last_seq: u64) -> anyhow::Result<Vec<Event>>` — `WHERE seq > last_seq ORDER BY seq`, для replay при attach.

## Data [coverage: medium -- 4 sources]

Четыре таблицы, схема в [schema.rs](../../crates/storage/src/schema.rs):

### sessions
| Колонка | Тип | Примечание |
|---|---|---|
| `id` | TEXT PRIMARY KEY | UUID |
| `title` | TEXT NOT NULL | |
| `cwd` | TEXT NOT NULL | |
| `model` | TEXT | nullable |
| `status` | TEXT NOT NULL DEFAULT `'active'` | `active` / `archived` |
| `created_at` | TEXT NOT NULL | RFC3339 |
| `updated_at` | TEXT NOT NULL | RFC3339 |

### agents
| Колонка | Тип | Примечание |
|---|---|---|
| `id` | TEXT PRIMARY KEY | UUID |
| `session_id` | TEXT NOT NULL | FK → sessions(id) |
| `parent_id` | TEXT | nullable, UUID |
| `name` | TEXT NOT NULL | |
| `kind` | TEXT NOT NULL | `main` / `sub` |
| `status` | TEXT NOT NULL DEFAULT `'waiting'` | `working`/`waiting`/`done`/`failed`/`interrupted` |
| `last_action` | TEXT NOT NULL DEFAULT `''` | |
| `tokens_input` | INTEGER NOT NULL DEFAULT 0 | |
| `tokens_output` | INTEGER NOT NULL DEFAULT 0 | |
| `model` | TEXT NOT NULL | |
| `provider` | TEXT NOT NULL DEFAULT `''` | добавлена в v0.3 |
| `created_at` | TEXT NOT NULL | RFC3339 |
| `finished_at` | TEXT | nullable |

Индекс: `idx_agents_session ON agents(session_id)`.

### messages
| Колонка | Тип | Примечание |
|---|---|---|
| `id` | TEXT PRIMARY KEY | UUID |
| `session_id` | TEXT NOT NULL | FK → sessions(id) |
| `agent_id` | TEXT | nullable, UUID |
| `role` | TEXT NOT NULL | `user` / `assistant` / `tool` |
| `content` | TEXT NOT NULL | JSON `Vec<ContentBlock>` |
| `tokens_input` | INTEGER | nullable |
| `tokens_output` | INTEGER | nullable |
| `created_at` | TEXT NOT NULL | RFC3339 |

Индекс: `idx_messages_session ON messages(session_id, created_at)`.

### events
| Колонка | Тип | Примечание |
|---|---|---|
| `id` | INTEGER PRIMARY KEY AUTOINCREMENT | |
| `session_id` | TEXT NOT NULL | FK → sessions(id) |
| `agent_id` | TEXT | nullable |
| `seq` | INTEGER NOT NULL | монотонный per-session |
| `kind` | TEXT NOT NULL | JSON-строка kind |
| `payload` | TEXT NOT NULL | JSON `EventKind` |
| `created_at` | TEXT NOT NULL | RFC3339 |

Индексы: `idx_events_session_seq` (неуникальный, удалён в H25), `ux_events_session_seq` — **UNIQUE** `(session_id, seq)`.

Все таблицы создаются через `CREATE TABLE IF NOT EXISTS` — идемпотентно. Состояние owned: одна SQLite-база (файл по path). WAL-режим для конкурентного чтения при параллельных коннекциях.

## Key Decisions [coverage: medium -- 2 sources]

- **One async connection, call-паттерн.** `tokio-rusqlite` держит одну коннекцию в spawn'нутой задаче; все вызовы идут через `conn.call(|c| ...)`. Это серилизует доступ и делает each-операцию атомарной с точки зрения Rust-кода. См. [lib.rs:22-34](../../crates/storage/src/lib.rs).

- **WAL + foreign_keys при открытии.** `PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON;` — WAL для конкурентного чтения (mcp-serve открывает вторую коннекцию), foreign_keys для каскадной целостности sessions→agents/messages/events.

- **Идемпотентные миграции.** `MIGRATIONS` — массив `&str`, каждый выполняется `execute_batch`. Все используют `IF NOT EXISTS`, повторное выполнение `Storage::open` безопасно. Нет версионной системы миграций — просто повторяемый batch.

- **v0.2→v0.3 миграция `provider`.** В SQLite нет `ALTER TABLE ADD COLUMN IF NOT EXISTS`. Решение: `let _ = c.execute_batch("ALTER TABLE agents ADD COLUMN provider TEXT NOT NULL DEFAULT ''")` — ошибка (колонка уже есть) игнорируется. См. [lib.rs:28-31](../../crates/storage/src/lib.rs).

- **H25: unique seq index.** Старый неуникальный `idx_events_session_seq` заменён на `ux_events_session_seq` UNIQUE `(session_id, seq)`. Защита от гонки при параллельных коннекциях (mcp-serve). Миграция: `DROP INDEX IF EXISTS` + `CREATE UNIQUE INDEX IF NOT EXISTS` — идемпотентно. См. [schema.rs:59-63](../../crates/storage/src/schema.rs).

- **seq присваивается в транзакции.** `append_event` открывает `conn.transaction()`, делает `SELECT COALESCE(MAX(seq), 0)`, вставляет `max+1`, коммитит. Гарантирует монотонность в рамках одной коннекции. При параллельных коннекциях UNIQUE-индекс — вторая линия обороны.

- **Сериализация content/payload в JSON.** `messages.content` — `serde_json::to_string(&Vec<ContentBlock>)`, `events.payload` — `serde_json::to_value(&EventKind)` затем `to_string`. Хранение структурированных данных в TEXT-колонке SQLite без JSON1-расширения.

## Gotchas [coverage: medium -- 4 sources]

- **`Uuid::parse_str(...).unwrap_or_default()`** — во всех `list_*`/`get_*`/`events_since` методах. Если в базе битый UUID, тихо подставляется `Uuid::nil()` (нулевой UUID). Не падает, но может вернуть невалидный ID. См. [sessions.rs:60](../../crates/storage/src/repos/sessions.rs), [agents.rs:79-81](../../crates/storage/src/repos/agents.rs), [events.rs:150](../../crates/storage/src/repos/events.rs).

- **`parse_from_rfc3339(...).unwrap_or(now())`** — битые timestamp'ы тихо заменяются на `Utc::now()`. В `list_sessions` и `get_session` используется `now()` ([sessions.rs:70-73](../../crates/storage/src/repos/sessions.rs)), в `list_messages` и `events_since` — `Utc::now()` через `unwrap_or_else`. Может маскировать повреждение данных.

- **`append_event`: `query_row` `unwrap_or(0)`** — если `SELECT MAX(seq)` падает (не `NULL`-результат, а ошибка), `max` = 0, `seq` = 1. Транзакция не прерывается. См. [events.rs:94-100](../../crates/storage/src/repos/events.rs).

- **`events_since`: десериализация `EventKind` с fallback.** Битое событие → `EventKind::Error { agent_id: None, message: "битое событие" }` ([events.rs:143-147](../../crates/storage/src/repos/events.rs)). Не падает, но подменяет kind на Error.

- **`append_event`: `kind_str` vs `payload`.** `kind` колонка хранит `serde_json::to_string(&payload["kind"])` — JSON-заключённую строку kind. `payload` хранит весь `EventKind` как JSON. При чтении `events_since` десериализует `payload` (полный объект), колонку `kind` не использует. Расхождение: `kind` колонка избыточна, при изменении схемы `EventKind` может рассинхронизироваться с `kind` колонкой.

- **`upsert_agent` не обновляет `model` и `name`.** `ON CONFLICT DO UPDATE` обновляет только `status`, `last_action`, `tokens_input`, `tokens_output`, `provider`. Если модель или имя агента изменились — не перезапишутся. См. [agents.rs:37-42](../../crates/storage/src/repos/agents.rs).

- **`upsert_agent` перезаписывает `created_at`.** INSERT-часть использует `Utc::now()` в `created`. На UPDATE-конфликте `created_at` не обновляется (нет в SET), но при каждом вызове `created` вычисляется заново — бесполезный оверхед. `finished_at` вообще не записывается.

- **`tracing` объявлен, не используется.** В `Cargo.toml` есть `tracing.workspace = true`, но ни один `tracing::`-вызов в исходниках. Логи отсутствуют — отладка проблем хранилища только через SQLite-клиент.

- **H25 миграция: `DROP INDEX` + `CREATE UNIQUE INDEX` каждый старт.** Выполняется при каждом `Storage::open`. `IF EXISTS`/`IF NOT EXISTS` делает это безопасным, но это лишние два statement'а на каждый запуск демона.

## Sources [coverage: high -- 7 sources]

- [Cargo.toml](../../crates/storage/Cargo.toml)
- [src/lib.rs](../../crates/storage/src/lib.rs)
- [src/schema.rs](../../crates/storage/src/schema.rs)
- [src/repos/mod.rs](../../crates/storage/src/repos/mod.rs)
- [src/repos/sessions.rs](../../crates/storage/src/repos/sessions.rs)
- [src/repos/agents.rs](../../crates/storage/src/repos/agents.rs)
- [src/repos/events.rs](../../crates/storage/src/repos/events.rs)