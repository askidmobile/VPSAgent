# core (vpsagent-core)

## Purpose [coverage: high -- 6 sources]

`vpsagent-core` — фундаментальный crate VPSAgent: общие типы данных, протокол JSON-RPC между TUI-клиентом и демоном, конфигурация (TOML) и иерархия ошибок. Не содержит бизнес-логики — только контракты и данные. На него опираются все остальные crate'ы: `vpsagent-daemon` (обработка `Request`, генерация `Event`), `vpsagent-tui` (отправка `Request`, рендеринг `Event`), `vpsagent-cli` (`Config::load`, `needs_init`, `save_secrets`).

## Architecture [coverage: high -- 6 sources]

Ключевые файлы (все в `crates/core/src/`):

- [lib.rs](../../crates/core/src/lib.rs) — реэкспорт (pub use) всех публичных типов. Модули: `config`, `error`, `protocol`, `types`.
- [config.rs](../../crates/core/src/config.rs) — `Config`, `Paths`, `ModelEndpoint`, `EndpointKind`, `PermissionMode`. Загрузка/сохранение TOML, управление секретами, `needs_init`.
- [protocol.rs](../../crates/core/src/protocol.rs) — `Request`, `Response`, `EventKind`, `Event`, `JsonRpc`, `RpcError`, `PROTOCOL_VERSION`.
- [types.rs](../../crates/core/src/types.rs) — `Message`, `ContentBlock`, `Session`, `AgentInfo`, `TokenUsage`, `DaemonStatus`, `Id`, `Role`, `AgentStatus`, `AgentKind`, `SessionStatus`.
- [error.rs](../../crates/core/src/error.rs) — `Error` (thiserror), `Result` type alias.
- [Cargo.toml](../../crates/core/Cargo.toml) — зависимости: `serde`, `serde_json`, `thiserror`, `anyhow`, `uuid`, `chrono`, `toml 0.8`, `dirs`.

Точка входа — `lib.rs`, чисто реэкспортный. Нет `main`, нет `tokio` — crate синхронный, не зависит от runtime.

## Talks To [coverage: medium -- 2 sources]

Зависимости (из [Cargo.toml](../../crates/core/Cargo.toml)): `serde`/`serde_json` (сериализация), `toml` (конфиг), `dirs` (пути home), `uuid` (`Id`), `chrono` (timestamps), `thiserror` + `anyhow` (ошибки). Workspace-наследованные версии.

Core не вызывает другие crate'ы VPSAgent. Обратное: daemon/tui/cli зависят от core. Коммуникация — через shared enum'ы `Request`/`Response`/`EventKind` по Unix-сокету в JSON-RPC 2.0.

## API Surface [coverage: high -- 6 sources]

### Config (config.rs)

- `PermissionMode` — enum: `Default` (спрашивать), `AcceptEdits` (авто-правки), `Plan` (только планирование), `BypassPermissions` (всё разрешено). FR-012. `#[default] = Default`.
- `EndpointKind` — enum: `OpenaiCompat` (OpenAI/OpenRouter/vLLM), `OpenaiResponses` (`/v1/responses`), `Anthropic` (Messages API).
- `ModelEndpoint` — struct: `name`, `kind`, `base_url`, `api_key_ref` (имя ключа в secrets.toml, не сам ключ), `models: Vec<String>`.
- `Config` — struct: `endpoints: Vec<ModelEndpoint>`, `default_model: String`, `permission_mode: PermissionMode`, `paths: Paths`.
- `Paths` — struct: `data_dir`, `socket` (`daemon.sock`), `db` (`vpsagent.db`), `sessions_dir`, `log_file` (FR-003, `#[serde(default)]`).
- Методы `Config`:
  - `load()` — иерархия: default → `~/.vpsagent/config.toml` → `CWD/.vpsagent/config.toml`. Первый найденный файл побеждает. Отсутствие файлов — не ошибка.
  - `secret(key_ref)` — загрузка секрета из `<data_dir>/secrets.toml`.
  - `endpoint_for_model(model)` — `Option<&ModelEndpoint>` — поиск endpoint по имени модели в списке `models`.
  - `needs_init()` — `bool`: `true` если нет secrets.toml или ни один endpoint не имеет непустого ключа.
  - `save()` — запись config.toml в `data_dir`.
  - `save_secrets(&HashMap)` — запись secrets.toml с правами 0600 (Unix).
  - `set_default_model(model)` — валидация + сохранение (для `vpsagent provider use`).
  - `remove_endpoint(name)` — для `vpsagent provider remove`.
  - `list_endpoints()` — `&[ModelEndpoint]` (для `vpsagent provider list`).
  - `endpoint_mut(name)` — `Option<&mut ModelEndpoint>` (для `vpsagent provider edit`).
  - `remove_secret(key_ref)` — idempotent удаление ключа из secrets.toml.
- `Paths::or_default_dirs(config_path)` — подставляет дефолты для пустых полей относительно каталога конфига.

### Protocol (protocol.rs)

`PROTOCOL_VERSION = "v1"`.

`Request` — enum, `#[serde(tag = "method", content = "params", rename_all = "snake_case")]`. Варианты:
1. `DaemonStatus` — статус демона.
2. `SessionCreate { cwd, model: Option<String> }` — новая сессия.
3. `SessionList` — список сессий.
4. `SessionAttach { session_id: Id, last_seq: Option<u64> }` — подписка на события. `last_seq` — инкрементальный replay (пока игнорируется сервером, TODO).
5. `SessionDetach { session_id }` — отписка.
6. `MessageSend { session_id, text, target: Option<Id> }` — сообщение в сессию. `target` — явный адресат или None (классификатор, Фаза 7).
7. `AgentSpawn { session_id, parent_agent_id, definition_name, task, fork: Option<bool> }` — спавн субагента (fork-режим по мотивам codex-rs).
8. `AgentInterrupt { agent_id }` — мягкая остановка.
9. `AgentList { session_id }` — список агентов (deck-обзор).
10. `UserInputAnswer { request_id, session_id, choice_index: Option<usize>, text: Option<String> }` — ответ на `UserInputRequest`.
11. `PermissionAnswer { call_id, allowed: bool }` — ответ на `PermissionRequest`.
12. `DaemonRestart` — graceful restart (D4).
13. `DaemonStop` — graceful stop (FR-006).

`Response` — enum, `#[serde(tag = "result", content = "data", rename_all = "snake_case")]`:
- `DaemonStatus(DaemonStatus)`
- `Session(Session)`
- `SessionList(Vec<Session>)`
- `SessionAttach { messages: Vec<Message>, agents: Vec<AgentInfo>, last_seq: u64 }`
- `AgentList(Vec<AgentInfo>)`
- `Ok`
- `Error { code: i32, message: String }`

`EventKind` — enum (server-push), `#[serde(tag = "kind", content = "data", rename_all = "snake_case")]`. Варианты:
1. `TextDelta { agent_id, text }` — дельта текста ответа модели.
2. `ThinkingDelta { agent_id, text }` — reasoning/thinking (Kimi K2, DeepSeek-R1, Claude thinking, GPT-5). Display-only, в историю не сохраняется. Идёт перед TextDelta.
3. `ToolCallStart { agent_id, call_id, name, input: Value }` — начало вызова инструмента.
4. `ToolCallEnd { agent_id, call_id, output: String, is_error: bool }` — завершение.
5. `AgentStatusChange { agent_id, status: AgentStatus, last_action }` — изменение статуса (deck).
6. `AgentSpawned(AgentInfo)` — спавн.
7. `AgentFinished { agent_id }` — завершение.
8. `TokenTick { agent_id, tokens: TokenUsage }` — обновление токенов.
9. `PermissionRequest { agent_id, call_id, name, summary }` — запрос разрешения (режим default).
10. `UserInputRequest { request_id, agent_id, prompt, options: Vec<String> }` — вопрос пользователю (ask_user).
11. `UserMessage { agent_id, text }` — ответ агента на ask_user.
12. `Error { agent_id: Option<Id>, message }` — ошибка агента.

`Event` — struct: `seq: u64`, `session_id: Id`, `kind: EventKind`, `created_at: DateTime<Utc>`.

`JsonRpc` — универсальная обёртка 2.0: `jsonrpc`, `id: Option<Value>`, `method`, `params`, `result`, `event: Option<Event>`, `error: Option<RpcError>`. Методы:
- `request(id, &Request)` — сериализация запроса с id.
- `response(id, &Response)` — ответ; `Response::Error` → `RpcError`.
- `notification(Event)` — server-push без id.
- `is_notification()` — `id.is_none() && event.is_some()`.

`RpcError { code: i32, message: String }`. `RequestId = Uuid`.

### Types (types.rs)

- `Id = Uuid`.
- `Role`: `User`, `Assistant`, `Tool` (lowercase).
- `ContentBlock` — enum, `#[serde(tag = "type", rename_all = "snake_case")]`: `Text { text }`, `Image { data_base64, media_type }` (FR-075), `ToolUse { id, name, input: Value }`, `ToolResult { tool_use_id, content, is_error }`.
- `Message { id, session_id, agent_id: Option<Id>, role, content: Vec<ContentBlock>, tokens: Option<TokenUsage>, created_at }`. Метод `text()` — конкатенация всех Text-блоков.
- `TokenUsage { input: u32, output: u32 }` — `#[derive(Default)]`.
- `AgentStatus`: `Waiting` (default), `Working`, `Done`, `Failed`, `Interrupted`.
- `AgentKind`: `Main`, `Sub`.
- `AgentInfo { id, session_id, name, kind, status, last_action, tokens, model, provider: String (#[serde(default)]), parent_id: Option<Id> }` — карточка deck-обзора (FR-031).
- `SessionStatus`: `Active`, `Archived`.
- `Session { id, title, cwd, model: Option<String>, status, created_at, updated_at }`.
- `DaemonStatus { version, pid: u32, uptime_secs: u64, sessions: usize, agents: usize }`.

### Error (error.rs)

`Error` (thiserror):
- `Config(String)` — «ошибка конфигурации»
- `Storage(String)` — «ошибка хранилища»
- `Provider(String)` — «ошибка провайдера LLM»
- `Protocol(String)` — «ошибка протокола»
- `AgentNotFound(String)`
- `SessionNotFound(String)`
- `PermissionDenied(String)`
- `Cancelled` — «операция отменена»
- `Io(#[from] std::io::Error)`
- `Json(#[from] serde_json::Error)`
- `Other(#[from] anyhow::Error)`

`Result<T, E = Error>` — type alias.

## Data [coverage: medium -- 2 sources]

Core не владеет состоянием. Описывает контракты:

- Конфиг: `~/.vpsagent/config.toml` (TOML, права по умолчанию), `~/.vpsagent/secrets.toml` (TOML, 0600). Дефолтные пути в `Paths::default`: `data_dir = ~/.vpsagent`, `socket = daemon.sock`, `db = vpsagent.db`, `sessions_dir = sessions/`, `log_file = daemon.log`.
- DB (SQLite `vpsagent.db`) — owned daemon'ом, core только описывает путь.
- `Id` (Uuid) для сессий, агентов, сообщений — генерируются потребителями, не core.

## Key Decisions [coverage: medium -- 3 sources]

- **Секреты отдельно от конфига** ([config.rs:3](../../crates/core/src/config.rs)). `secrets.toml` с 0600, `config.toml` — без ключей. `api_key_ref` хранит имя ключа, не значение.
- **Иерархия конфига: дефолт → home → CWD** ([config.rs:112](../../crates/core/src/config.rs)). Первый найденный файл побеждает (break, не merge). Отсутствие — не ошибка.
- **`or_default_dirs` для обратной совместимости** ([config.rs:252](../../crates/core/src/config.rs)). Старый конфиг без `log_file` (до FR-003) десериализуется — `#[serde(default)]` даёт пустую PathBuf, `or_default_dirs` подставляет дефолт.
- **JSON-RPC 2.0 с tag/content serde** ([protocol.rs:18](../../crates/core/src/protocol.rs)). `Request` — `tag = "method", content = "params"`. `Response` — `tag = "result", content = "data"`. `EventKind` — `tag = "kind", content = "data"`. snake_case везде.
- **ThinkingDelta не сохраняется в историю** ([protocol.rs:108](../../crates/core/src/protocol.rs)). Display-only, идёт перед TextDelta. `ContentBlock::Thinking` — future.
- **`needs_init` — достаточен один непустой ключ** ([config.rs:170](../../crates/core/src/config.rs)). Проверяет, что хотя бы один endpoint имеет непустой секрет.
- **fork-режим субагентов** ([protocol.rs:49](../../crates/core/src/protocol.rs)). `AgentSpawn.fork: Option<bool>` — копировать контекст родителя (по мотивам codex-rs).
- **`last_seq` для инкрементального replay** ([protocol.rs:29](../../crates/core/src/protocol.rs)). Пока игнорируется сервером (TODO).

## Gotchas [coverage: medium -- 3 sources]

- **`Config::load` не мержит, а заменяет** ([config.rs:128](../../crates/core/src/config.rs)). `cfg = loaded` — полный override. Нет layering дефолт + override полей.
- **`endpoint_for_model` — линейный поиск** ([config.rs:148](../../crates/core/src/config.rs)). `find` по `models.iter().any()`. O(endpoints × models). При множестве endpoints может быть медленно, но для типичного конфига (3–5 endpoints) пренебрежимо.
- **`needs_init` читает файл синхронно** ([config.rs:162](../../crates/core/src/config.rs)). `std::fs::read_to_string` — блокирующий I/O. В async-контексте daemon'а может блокировать runtime (вызывается из CLI, не daemon).
- **`SessionAttach.last_seq` игнорируется** ([protocol.rs:29](../../crates/core/src/protocol.rs)). TODO — сервер пока всегда полный replay.
- **`ThinkingDelta` не сохраняется** ([protocol.rs:108](../../crates/core/src/protocol.rs)). `ContentBlock::Thinking` не реализован (future). TUI должен рендерить thinking live, но не ожидать его в `SessionAttach.messages`.
- **`PermissionAnswer` без `session_id`** ([protocol.rs:66](../../crates/core/src/protocol.rs)). Только `call_id` + `allowed`. Daemon должен маппить `call_id` → session/agent. Если два агента в разных сессиях используют одинаковый `call_id` (генерируется провайдером) — коллизия.
- **`Config` использует `anyhow::Result`, не `error::Result`** ([config.rs:114](../../crates/core/src/config.rs)). `Error` из error.rs не используется в config.rs — несоответствие. CLI/daemon должны конвертировать.
- **`log_file` пустая строка vs отсутствует** ([config.rs:75](../../crates/core/src/config.rs)). `#[serde(default)]` даёт пустую PathBuf. `or_default_dirs` проверяет `as_os_str().is_empty()`. Явная пустая строка в TOML тоже триггерит дефолт — может удивить.
- **`save_secrets` перезаписывает весь файл** ([config.rs:189](../../crates/core/src/config.rs)). Принимает `&HashMap`, пишет целиком. `remove_secret` читает, удаляет, пишет всё. Нет partial update — гонка при конкурентной записи (но CLI однопоточный).
- **Тесты в config.rs** ([config.rs:278](../../crates/core/src/config.rs)) — 4 теста: `paths_without_log_file_deserializes`, `paths_with_explicit_log_file`, `or_default_dirs_fills_log_file`, `endpoint_for_model_finds_custom`. Контракт: модель должна попасть в `models` эндпоинта, иначе `endpoint_for_model` → None → агент не спавнится.
- **Тесты в protocol.rs** ([protocol.rs:283](../../crates/core/src/protocol.rs)) — 7 тестов: serde round-trip для `DaemonStop`, `DaemonStatus`, `DaemonRestart`, `DaemonStatus` struct, `Response::DaemonStatus`, `EventKind::ThinkingDelta`. Фиксируют имена методов (`daemon_stop`, `daemon_status`, `daemon_restart`) и `kind` (`thinking_delta`).

## Sources [coverage: high -- 6 sources]

- [lib.rs](../../crates/core/src/lib.rs) — реэкспорт, структура модулей
- [config.rs](../../crates/core/src/config.rs) — Config, Paths, ModelEndpoint, EndpointKind, PermissionMode, load/save/secrets, needs_init, тесты
- [protocol.rs](../../crates/core/src/protocol.rs) — Request, Response, EventKind, Event, JsonRpc, RpcError, PROTOCOL_VERSION, тесты
- [types.rs](../../crates/core/src/types.rs) — Message, ContentBlock, Session, AgentInfo, TokenUsage, DaemonStatus, Role, AgentStatus, AgentKind, SessionStatus, Id
- [error.rs](../../crates/core/src/error.rs) — Error, Result
- [Cargo.toml](../../crates/core/Cargo.toml) — зависимости, версия