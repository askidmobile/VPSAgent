# tests — интеграционные тесты VPSAgent

## Purpose [coverage: high -- 7 sources]

Крейт `vpsagent-tests` — интеграционная test-suite, покрывающая ключевые свойства VPSAgent по фазам 1–8. Тестирует **всё через публичный API** крейтов (`vpsagent-storage`, `vpsagent-daemon`, `vpsagent-runtime`, `vpsagent-providers`, `vpsagent-core`), без mock-слоя поверх БД или RPC — используется реальная SQLite и реальные Unix-сокеты во временных путях.

Модули:
- `storage` — SQLite-хранилище: session create/list, message insert/list, event append + replay (FR-005)
- `daemon_rpc` — singleton-lock (FR-003), RPC клиент-сервер на Unix-сокете (FR-004), multi-client (FR-072), fire-and-forget error surfacing
- `runtime` — агентный цикл с `MockProvider` (без реального LLM): tool-call, thinking-then-text ordering, spawn субагента через task-инструмент (FR-010, FR-014)
- `skills` — парсер `SKILL.md` + строгий валидатор `validate_generated` (FR-040, FR-051)
- `phase8` — компактификация (FR-070), rewind (FR-071), hooks (FR-060)

От кого зависит: `vpsagent-core`, `vpsagent-storage`, `vpsagent-daemon`, `vpsagent-providers`, `vpsagent-runtime`, plus `tokio`, `tokio-util`, `serde_json`, `uuid`, `chrono`. Зависимых нет — это листовой крейт.

## Architecture [coverage: high -- 7 sources]

```
crates/tests/
├── Cargo.toml          # vpsagent-tests, path-deps на 5 внутренних крейтов
└── src/
    ├── lib.rs           # mod-объявления, doc-коммент про Фазу 1
    ├── storage.rs       # 3 #[tokio::test] + хелпер tmp_db()
    ├── daemon_rpc.rs    # 3 теста (1 sync, 2 async) + 3 хелпера
    ├── runtime.rs       # 4 теста (1 sync parse, 3 async agent_loop) + хелпер tmp_db()
    ├── skills.rs        # 5 sync #[test]
    └── phase8.rs        # 5 тестов (4 sync, 1 async) + хелпер msg()
```

Каждый модуль начинается с `#![allow(unused_imports)]` — под целью `--lib` (где `cfg(test)=false` и тела `#[test]`-функций вырезаются) импорты и хелперы становятся unused. Атрибут подавляет ложные warning'и, не влияя на `--tests`. Хелперы дополнительно помечены `#[allow(dead_code)]`.

Тесты изолированы через временные файлы: `tmp_db()` / `tmp_db_path()` создают уникальные пути через `uuid::Uuid::new_v4()` или `SystemTime::subsec_nanos()`. В `daemon_rpc` используется `/tmp/vp-{short_id}.sock` (Unix-сокет лимит ~104 символа — `std::env::temp_dir()` на macOS слишком длинный).

## Talks To [coverage: high -- 6 sources]

| Крейт | Что тестирует | Тип взаимодействия |
|-------|---------------|---------------------|
| `vpsagent-storage` | `Storage::open`, `create_session`, `list_sessions`, `insert_message`, `list_messages`, `append_event`, `events_since` | Прямые async-вызовы, реальная SQLite в `/tmp` |
| `vpsagent-daemon` | `DaemonLock::acquire`, `RpcServer::serve`, `RpcClient::connect`/`request`/`send`/`drain_events`, `SessionManager`, `EventBus` | Реальный Unix-сокет, spawn сервера в `tokio::spawn` |
| `vpsagent-runtime` | `run_agent`, `AgentDefinition::parse`, `SubagentManager`, `DefinitionRegistry::load_from`, `Skill::parse`, `SkillRegistry::load_from`, `validate_generated`, `estimate_tokens`, `compact`, `RewindStore`, `Hooks::fire` | Прямые вызовы |
| `vpsagent-providers` | `MockProvider`, `MockStep` (ToolCall / Thinking / Text / Done), `Provider` trait | Mock — `Arc<dyn Provider>` |
| `vpsagent-core` | `Config`, `Request`, `Response`, `EventKind`, `Role`, `ContentBlock`, `Message`, `Id`, `SessionStatus`, `AgentStatus`, `PermissionMode`, `TokenUsage`, `HookEvent` | Типы-значения |

Шаблон взаимодействия в `daemon_rpc`: `RpcServer` spawn'ится в `tokio::spawn`, даётся 100ms на старт (`tokio::time::sleep`), затем клиент подключается через `RpcClient::connect`. Shutdown через `server_handle.abort()` + `remove_file` сокета и БД.

В `runtime`: `run_agent` принимает `AgentParams` с `event_tx: mpsc::UnboundedChannel<EventKind>` — тесты читают события из `rx` после завершения. `inbox_tx` отправляет стартовое сообщение перед запуском.

## API Surface [coverage: high -- 6 sources]

### Из `vpsagent-storage`
- `Storage::open(&db) -> Result<Storage>` — открытие SQLite
- `Storage::create_session(cwd, model: Option<&str>) -> Result<Session>`
- `Storage::list_sessions() -> Result<Vec<Session>>` — newest first
- `Storage::insert_message(&msg) -> Result<()>`
- `Storage::list_messages(session_id) -> Result<Vec<Message>>`
- `Storage::append_event(session_id, agent_id, EventKind) -> Result<Event>` — возвращает `seq`
- `Storage::events_since(session_id, seq) -> Result<Vec<Event>>`

### Из `vpsagent-daemon`
- `DaemonLock::acquire(&path) -> Result<Option<DaemonLock>>` — `Some` если свободен, `None` если занят
- `RpcServer::new(manager, storage, bus, pid, shutdown) -> RpcServer`
- `RpcServer::serve(&socket) -> Result<()>`
- `RpcClient::connect(&socket) -> Result<RpcClient>`
- `RpcClient::request(&Request, callback) -> Result<Response>` — синхронный request-response
- `RpcClient::send(&Request) -> Result<()>` — fire-and-forget, ответ НЕ читается
- `RpcClient::drain_events(callback)` — читает server-push события из read-буфера
- `SessionManager::new(storage, config, bus) -> SessionManager`
- `EventBus::new() -> EventBus`

### Из `vpsagent-runtime`
- `run_agent(AgentParams) -> Result<()>` — агентный цикл
- `AgentDefinition::parse(md, path) -> Result<AgentDefinition>` — name, description, tools, fork, prompt
- `SubagentManager::new(storage, config) -> SubagentManager`
- `DefinitionRegistry::load_from(&[PathBuf]) -> DefinitionRegistry`
- `Skill::parse(md, path) -> Result<Skill>` — name, description, body
- `SkillRegistry::load_from(&[PathBuf]) -> SkillRegistry`
- `validate_generated(&Skill) -> Validation` — строгий валидатор (name 2..64 alphanumeric/-/_, description 10..500, body ≥50 с секцией `##`)
- `estimate_tokens(&[ContentBlock]) -> usize` — ~4 символа/токен
- `compact(&[Message], budget: usize) -> Vec<Message>` — head 20% + marker + tail 40%
- `RewindStore::new()`, `.snapshot(session_id, label, messages)`, `.rewind(index)`, `.len()`
- `Hooks { hooks: Vec<HookConfig> }`, `.fire(event, tool)` — async spawn внешних команд

### Из `vpsagent-providers`
- `MockProvider::new(Vec<MockStep>) -> MockProvider`
- `MockStep::ToolCall { name, input }`, `MockStep::Thinking(String)`, `MockStep::Text(String)`, `MockStep::Done`
- `Provider` trait — `Arc<dyn Provider>`

### Из `vpsagent-core`
- `Request::SessionCreate { cwd, model }`, `Request::SessionList`, `Request::SessionAttach { session_id, last_seq }`, `Request::MessageSend { session_id, text, target }`
- `Response::Session(Session)`, `Response::SessionList(Vec<Session>)`, `Response::SessionAttach { messages, agents, last_seq }`, `Response::Error`
- `EventKind::TextDelta { agent_id, text }`, `EventKind::ThinkingDelta { .. }`, `EventKind::Error { message, .. }`
- `Config::default()` — с путями `config.paths.socket`, `config.paths.db`
- `PermissionMode::BypassPermissions` — используется во всех runtime-тестах

## Data [coverage: medium -- 3 sources]

Крейт **не владеет персистентным состоянием** — все данные временные, в `/tmp`.

Временные артефакты по модулям:
- `storage`: `tmp_db()` → `temp_dir/vpsagent-test-{uuid}/test.db`
- `daemon_rpc`: `/tmp/vp-{short_id}.sock` (Unix-сокет), `/tmp/vp-{short_id}/test.db`, `/tmp/vp-{short_id}.lock`
- `runtime`: `/tmp/vp-rt-{nanos}.db`, каталог определений `/tmp/vp-def-{uuid}/code-reviewer.md`
- `skills`: `/tmp/vp-skills-{uuid}/` с вложенными `.md` и `SKILL.md`
- `phase8`: in-memory `RewindStore`, `Hooks` — без файловых артефактов

Очистка: каждый тест удаляет свои файлы в конце через `std::fs::remove_file` / `remove_dir_all`. Тесты `daemon_rpc` также `remove_file` сокета и БД — для надёжности при перезапусках.

## Key Decisions [coverage: high -- 6 sources]

1. **Тесты через публичный API, без mock-слоёв** — реальная SQLite, реальные Unix-сокеты, реальный `run_agent`. Это даёт высокую уверенность в end-to-end-сценариях ценой скорости (каждый `daemon_rpc`-тест spawn'ит сервер и ждёт 100ms).

2. **`MockProvider` вместо реального LLM** ([runtime.rs](../../crates/tests/src/runtime.rs)) — `MockStep` enum (`ToolCall` / `Thinking` / `Text` / `Done`) задаёт детерминированную последовательность шагов. `PermissionMode::BypassPermissions` — чтобы не блокироваться на запросах прав.

3. **`#![allow(unused_imports)]` в каждом модуле** — компромисс для `--lib` target. Под `--lib` тела `#[test]` вырезаются (`cfg(test)=false`), импорты и хелперы становятся unused. Атрибут подавляет warning'и без `#[cfg(test)]`-обёрток.

4. **Fire-and-forget error surfacing через `drain_events`** ([daemon_rpc.rs:158-241](../../crates/tests/src/daemon_rpc.rs)) — `RpcClient::send()` не читает ответ. До фикса ошибка `MessageSend` на несуществующей сессии молча оставалась в read-буфере клиента — пользователь не видел «модель не найдена» и подобные ошибки. Тест `rpc_message_send_error_surfaced` guards этот регресс: `send` → poll `drain_events` до 1с → assert `EventKind::Error` с осмысленным сообщением.

5. **Thinking display-only, не в history** ([runtime.rs:114-207](../../crates/tests/src/runtime.rs)) — reasoning-модели (Kimi K2, DeepSeek-R1, Claude thinking, GPT-5) шлют thinking-дельту перед content. Тест `agent_loop_emits_thinking_then_text` проверяет: (a) `ThinkingDelta` идёт **перед** `TextDelta` в стриме событий, (b) thinking **не** попадает в `list_messages` (display-only). Симптом до фикса: «привет → агент завершил, но ответа нет».

6. **`compact` — head 20% + marker + tail 40%** ([compact.rs:37-63](../../crates/runtime/src/compact.rs)) — эвристическая суммаризация без LLM. Маркер `[... N сообщений сжато компактификацией ...]` как `user`-сообщение (не ломает чередование ролей). Тест `compact_reduces_large_context` проверяет сжатие 100×1000 символов → меньше сообщений + маркер присутствует. `compact_keeps_small_context` — если контекст ≤ budget, возвращается как есть.

7. **`validate_generated` строже loader'а** ([skills_validate.rs](../../crates/runtime/src/skills_validate.rs)) — loader толерантен к чужим скиллам; валидатор для самогенерированных требует: name 2..64 alphanumeric/`-`/`_`, description 10..500, body ≥50 символов с секцией `## `. Тесты: `validate_generated_accepts_good` / `rejects_short_body` / `rejects_bad_name`.

## Gotchas [coverage: medium -- 4 sources]

1. **Unix-сокет лимит ~104 символа** ([daemon_rpc.rs:16-20](../../crates/tests/src/daemon_rpc.rs)) — `std::env::temp_dir()` на macOS даёт путь длиннее лимита. Решение: `/tmp/vp-{short_id}.sock` с `short_id()` из `subsec_nanos()` в hex.

2. **`spawn_subagent_with_task_tool` — smoke-тест, не full e2e** ([runtime.rs:273-275](../../crates/tests/src/runtime.rs)) — `SubagentManager` использует дефолтные каталоги, тест подменяет через `DefinitionRegistry::load_from`, но `SubagentManager` в `run_agent` не видит подмену. task-инструмент вернёт «не найден», но агент завершится `Done`. Это acceptable для smoke — full spawn тестируется отдельно.

3. **`drain_events` блокирующая** ([daemon_rpc.rs:208-225](../../crates/tests/src/daemon_rpc.rs)) — тест spawn'ит `drain_events` в отдельную таску и poll'ит `errors` до 20×50ms = 1с, затем `abort()`. Прямой `await` завис бы.

4. **`hooks_fire_matching_event` — smoke, не matching-check** ([phase8.rs:78-92](../../crates/tests/src/phase8.rs)) — `fire` async-spawn'ит внешние команды через `tokio::process::Command`. Тест проверяет «не паникует» для matching/non-matching/non-pattern событий, но не проверяет фактическое выполнение. `sleep(20ms)` даёт spawn'у время.

5. **`RewindStore` in-memory в Фазе 8** ([rewind.rs:18-19](../../crates/runtime/src/rewind.rs)) — тест `rewind_snapshots_and_rollback` проверяет snapshot/rewind/len, но файловое持久化 — следующая итерация. `rewind(1)` возвращает `&SessionSnapshot` по индексу (0 = самый старый).

6. **`estimate_tokens` ≈ 4 символа/токен** ([compact.rs:10-21](../../crates/runtime/src/compact.rs), [phase8.rs:27-33](../../crates/tests/src/phase8.rs)) — грубая эвристика. Тест `estimate_tokens_counts_blocks`: 800 символов → 200 токенов. Для `Image` — `data_base64.len() / 4` (base64 ≈ 0.75 байт/символ).

## Sources [coverage: high -- 7 sources]

- [lib.rs](../../crates/tests/src/lib.rs) — mod-объявления, doc-коммент
- [storage.rs](../../crates/tests/src/storage.rs) — 3 теста хранилища
- [daemon_rpc.rs](../../crates/tests/src/daemon_rpc.rs) — singleton-lock + RPC + error surfacing
- [runtime.rs](../../crates/tests/src/runtime.rs) — agent_loop, thinking, subagent
- [skills.rs](../../crates/tests/src/skills.rs) — parse + validate_generated
- [phase8.rs](../../crates/tests/src/phase8.rs) — compact, rewind, hooks, estimate_tokens
- [Cargo.toml](../../crates/tests/Cargo.toml) — зависимости
- [compact.rs](../../crates/runtime/src/compact.rs) — impl `compact` / `estimate_tokens`
- [rewind.rs](../../crates/runtime/src/rewind.rs) — impl `RewindStore`
- [hooks.rs](../../crates/runtime/src/hooks.rs) — impl `Hooks` / `HookEvent`
- [skills_validate.rs](../../crates/runtime/src/skills_validate.rs) — impl `validate_generated`
- [vpsagent spec](../../docs/specs/2026-08-03-vpsagent.md) — FR-003, FR-004, FR-005, FR-010, FR-014, FR-040, FR-051, FR-060, FR-070, FR-071, FR-072