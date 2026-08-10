# daemon (vpsagent-daemon)

Статья о крейте `vpsagent-daemon` — headless-ядре системы: singleton-демон, JSON-RPC сервер на Unix-сокете, менеджер сессий/агент-тасок, шина событий pub/sub, RPC-клиент и само-демонизация.

## Purpose [coverage: high -- 4 sources]

Крейт `vpsagent-daemon` — демон-процесс, удерживающий агентов, сессии и LLM-стримы независимо от клиентских подключений. Реализует архитектурное решение №2 из [BRIEF.md](../../BRIEF.md): **headless-демон + thin TUI-клиент**, модель tmux/Zellij — пользователь отключается по SSH, агенты продолжают работу.

Покрывает требования:
- **FR-001**: Headless-демон, держащий агентов, сессии и LLM-стримы независимо от клиентов — [lib.rs](../../crates/daemon/src/lib.rs) `run()`.
- **FR-003**: Singleton-демон — повторный запуск подключается к существующему или отказывает — [lock.rs](../../crates/daemon/src/lock.rs) `DaemonLock`.
- **FR-004**: JSON-RPC поверх Unix-сокета, server-push для стриминга — [server.rs](../../crates/daemon/src/server.rs).
- **FR-005**: Хранение сессий, сообщений, событий в SQLite; resume — [session_manager.rs](../../crates/daemon/src/session_manager.rs) + [broadcast.rs](../../crates/daemon/src/broadcast.rs).
- **FR-006**: `Request::DaemonStop` — graceful stop через сокет — [server.rs:388](../../crates/daemon/src/server.rs).
- **FR-008**: Не-Unix платформы — foreground с предупреждением — [daemonize.rs](../../crates/daemon/src/daemonize.rs).
- **FR-020**: Провайдер OpenAI-compatible API — `make_provider` в [session_manager.rs:255](../../crates/daemon/src/session_manager.rs).
- **FR-011** (daemonize spec): SIGHUP игнорируется явно — [daemonize.rs:72](../../crates/daemon/src/daemonize.rs).

Зависимости: бинарарь `vpsagent` (crates/vpsagent) вызывает `vpsagent_daemon::run()`. TUI и headless-клиент используют `RpcClient`. Крейт зависит от `vpsagent-core` (протокол, типы, конфиг), `vpsagent-storage` (SQLite), `vpsagent-providers` (LLM-провайдеры), `vpsagent-runtime` (агент-цикл `run_agent`).

## Architecture [coverage: high -- 8 sources]

Крейт состоит из 6 модулей, экспортируемых через `lib.rs`:

```
crates/daemon/src/
├── lib.rs            — run() entry point, оркестрация shutdown
├── lock.rs           — DaemonLock: singleton pidfile (atomic hard-link, kill-0)
├── daemonize.rs      — fork + setsid + SIGHUP-ign + stdio→log
├── server.rs         — RpcServer: JSON-RPC на Unix-сокете 0600
├── session_manager.rs — SessionManager: агент-таски, inbox, find-or-spawn
├── broadcast.rs      — EventBus: pub/sub событий + replay
└── client.rs         — RpcClient: подключение, запросы, drain_events
```

Entry point — [`pub async fn run(config: Config)`](../../crates/daemon/src/lib.rs) в [lib.rs:31](../../crates/daemon/src/lib.rs). Последовательность запуска:

1. **Singleton-lock** — `DaemonLock::acquire(&lock_path)` где `lock_path = socket_path.with_extension("lock")`. `Ok(None)` → ошибка «демон уже запущен».
2. **Storage** — `Storage::open(&config.paths.db)`, `create_dir_all(data_dir)`.
3. **EventBus + SessionManager** — `EventBus::new()`, `SessionManager::new(storage, config, bus)`.
4. **Shutdown-токен** — `CancellationToken::new()`, отменяется SIGINT/SIGTERM или RPC `DaemonStop`.
5. **RpcServer** — `Arc::new(RpcServer::new(manager, storage, bus, pid, shutdown))`.
6. **`tokio::select!`** — `server.serve(&socket_path)` против `shutdown_signal`. Победивший ветвь → `shutdown.cancel()`.
7. **Cleanup** — `manager.shutdown_all()`, `remove_file(socket_path)`.

`run()` НЕ делает daemonize — это обязанность caller'а (бинаря). Разделение: «отсоединение от терминала» (daemonize) и «работа демона» (run) — разные ответственности. Бинарь вызывает `daemonize::daemonize()` перед `run` при необходимости (см. [daemonize spec](../../docs/specs/2026-08-03-daemon-self-daemonize.md) FR-001/FR-002).

`Cargo.toml` ([Cargo.toml](../../crates/daemon/Cargo.toml)): edition из workspace, зависимости — `tokio`, `tokio-util` (feature `rt` для `CancellationToken`), `serde`/`serde_json`, `uuid`, `chrono`, `libc`, `tracing`, `anyhow`, `futures`. Внутренние крейты: `vpsagent-core`, `vpsagent-storage`, `vpsagent-providers`, `vpsagent-runtime`.

## Talks To [coverage: high -- 5 sources]

- **vpsagent-core**: `Config`, `Result`, `Error`, `Id`, `Session`, `Event`, `EventKind`, `JsonRpc`, `Request`, `Response`, `DaemonStatus`, `PermissionMode`, `AgentKind`, `AgentInfo`, `RpcError`. Протокол и типы — [server.rs:14](../../crates/daemon/src/server.rs), [session_manager.rs:15](../../crates/daemon/src/session_manager.rs).
- **vpsagent-storage**: `Storage` — SQLite-слой. Вызовы: `open`, `create_session`, `list_sessions`, `get_session`, `list_agents`, `list_messages`, `append_event`, `events_since`. Storage клонируется (`Clone`) и раздаётся в `SessionManager`, `RpcServer`, `spawn_forwarder`.
- **vpsagent-providers**: `Provider` trait, `make_provider(endpoint, &api_key)` — фабрика провайдеров (OpenAI-compat / Responses / Anthropic). Вызов в [session_manager.rs:255](../../crates/daemon/src/session_manager.rs) и [session_manager.rs:329](../../crates/daemon/src/session_manager.rs) (restart).
- **vpsagent-runtime**: `run_agent(params)`, `AgentParams`, `Permissions`, `PendingPermissions`, `SubagentManager`, `is_multiplex_command`, `classify`, `Route`, `pending::PendingRequests`. Главный агент и субагенты — tokio-таски через `tokio::spawn(run_agent(params))`.
- **libc**: `fork`, `setsid`, `signal`, `dup2`, `open`, `close` — FFI в [daemonize.rs](../../crates/daemon/src/daemonize.rs). В [lock.rs](../../crates/daemon/src/lock.rs) — собственная обёртка `libc_kill` через `extern "C"` (без зависимости от libc-crate).

Коммуникационные паттерны:
- **JSON-RPC построчно** — одна `JsonRpc` на строку, `\n`-разделитель. Запросы с `id`, ответы с тем же `id`, server-push — notifications (без `id`).
- **mpsc::unbounded_channel** — inbox агента (`String`) и event-канал (`EventKind`). Inbox — steering-сообщения от пользователя; event_tx — события от `run_agent` → `spawn_forwarder` → `EventBus`.
- **broadcast::channel** — `EventBus` внутри, буфер 256, fan-out живым подписчикам.
- **CancellationToken** — отмена агент-тасок и graceful shutdown.

## API Surface [coverage: high -- 7 sources]

### lib.rs
```rust path=../../crates/daemon/src/lib.rs start=31
pub async fn run(config: Config) -> Result<()>
```
Блокирует. Точка входа бинаря `vpsagent daemon`.

### lock.rs — DaemonLock
```rust path=../../crates/daemon/src/lock.rs start=23
pub fn acquire(path: &Path) -> Result<Option<Self>>
pub fn pid(&self) -> u32
```
`Ok(Some)` — мы демон; `Ok(None)` — занято другим. `Drop` удаляет pid-файл.

### daemonize.rs
```rust path=../../crates/daemon/src/daemonize.rs start=19
pub enum Daemonize { Child, Parent { child_pid: u32 }, Unsupported }
pub fn daemonize(log_file: &Path) -> Result<Daemonize>
```

### server.rs — RpcServer
```rust path=../../crates/daemon/src/server.rs start=21
pub struct RpcServer { manager, storage, bus, started_at, pid, shutdown }
pub fn new(manager, storage, bus, pid, shutdown) -> Self
pub async fn serve(self: Arc<Self>, socket_path: &Path) -> anyhow::Result<()>
```
Обрабатывает `Request` variant'ы: `DaemonStatus`, `SessionCreate`, `SessionList`, `SessionAttach`, `SessionDetach`, `MessageSend`, `AgentInterrupt`, `AgentSpawn`, `AgentList`, `UserInputAnswer`, `PermissionAnswer`, `DaemonRestart`, `DaemonStop`.

### session_manager.rs — SessionManager
```rust path=../../crates/daemon/src/session_manager.rs start=32
pub struct SessionManager { storage, config, bus, subagents, agents, spawn_locks, pending, pending_requests }
pub fn new(storage, config, bus) -> Self
pub fn subagents(&self) -> &SubagentManager
pub fn pending(&self) -> &PendingPermissions
pub async fn create_session(&self, cwd, model) -> anyhow::Result<Session>
pub async fn list_sessions(&self) -> anyhow::Result<Vec<Session>>
pub async fn send_message(&self, session_id, text) -> anyhow::Result<Id>
pub async fn interrupt_agent(&self, agent_id) -> anyhow::Result<()>
pub async fn shutdown_all(&self)
pub async fn list_agents(&self, session_id) -> anyhow::Result<Vec<AgentInfo>>
pub fn bus(&self) -> &EventBus
pub fn storage(&self) -> &Storage
pub fn config(&self) -> &Config
```

### broadcast.rs — EventBus
```rust path=../../crates/daemon/src/broadcast.rs start=16
pub struct EventBus { channels, buffer_size }
pub fn new() -> Self
pub async fn publish(&self, storage, session_id, agent_id, kind) -> anyhow::Result<()>
pub async fn subscribe(&self, storage, session_id, last_seq) -> anyhow::Result<(Vec<Event>, broadcast::Receiver<Event>)>
pub async fn close(&self, session_id)
pub fn spawn_forwarder(bus, storage, session_id, rx: mpsc::UnboundedReceiver<EventKind>)
```

### client.rs — RpcClient
```rust path=../../crates/daemon/src/client.rs start=18
pub struct RpcClient { read, write, last_seq }
pub async fn connect(socket_path: &Path) -> anyhow::Result<Self>
pub fn last_seq(&self) -> u64
pub async fn request(&self, req: &Request, on_event: &mut impl FnMut(Event)) -> anyhow::Result<Response>
pub async fn send(&self, req: &Request) -> anyhow::Result<()>
pub async fn drain_events(&self, on_event: impl FnMut(Event)) -> anyhow::Result<()>
```

## Data [coverage: high -- 4 sources]

Крейт **не владеет персистентным состоянием напрямую** — всё через `vpsagent_storage::Storage` (SQLite). Крейт владеет только in-memory структурами:

- **`SessionManager.agents`** — `Arc<Mutex<HashMap<Id, RunningAgent>>>`. `RunningAgent { inbox: mpsc::UnboundedSender<String>, cancel: CancellationToken, spawn_id: Uuid }`. Ключ — `agent_id`. In-memory, не персистентно — при рестарте демона агенты пересоздаются из SQLite-записей.
- **`SessionManager.spawn_locks`** — `Arc<Mutex<HashMap<Id, Arc<Mutex<()>>>>>`. Per-session мьютексы для find-or-spawn / restart (H5/H15). Растёт монотонно — запись не удаляется при завершении сессии (потенциальная утечка, см. Gotchas).
- **`EventBus.channels`** — `Arc<Mutex<HashMap<Id, broadcast::Sender<Event>>>>`. Sender создаётся лениво при первой публикации/подписке. `close(session_id)` удаляет запись.
- **PID-файл** — `{socket_path}.lock`, содержит PID процесс как текст. Создаётся `DaemonLock::acquire`, удаляется в `Drop`. При crash остаётся → следующий старт проверяет `kill(pid, 0)`.
- **Unix-сокет** — `{socket_path}`, права 0600. Удаляется при shutdown в [lib.rs:111](../../crates/daemon/src/lib.rs).

SQLite-таблицы (через Storage): sessions, messages, agents, events (seq — монотонный, для replay/dedup). `append_event` записывает событие и возвращает `Event` с присвоенным `seq`. `events_since(session_id, last_seq)` — инкрементальный replay.

## Key Decisions [coverage: high -- 4 sources]

### Singleton lock: atomic hard-link вместо create_new+write (C12)
[lock.rs](../../crates/daemon/src/lock.rs): наивная схема `create_new + write` неатомарна — между ними файл пуст, конкурент может принять за призрак и удалить чужой lock. Решение: PID пишется во временный файл `{path}.tmp.{pid}`, затем `std::fs::hard_link(tmp, path)` — `link(2)` не перезаписывает существующий файл, одновременно арбитраж «кто первый» и атомарная публикация. Liveness через `kill(pid, 0)` — если процесс мёртв, pid-файл удаляется и lock захватывается заново. `spawn_id: Uuid` в `RunningAgent` — watcher удаляет только свою запись (C10), не чужую после restart.

### Per-session mutex: find-or-spawn и restart атомарны (H5/H15)
[session_manager.rs:76](../../crates/daemon/src/session_manager.rs): `session_lock(session_id)` возвращает `Arc<Mutex<()>>` из `spawn_locks`. `send_message` и `handle_multiplex` берут guard перед find-or-spawn — иначе два Main-агента на сессию (H5). `restart_agent` делает remove+insert под одним захватом `agents.lock()` — протухшая запись не уходит из-под замка между операциями (H15).

### spawn_watcher: cleanup по завершении таски (C10)
[session_manager.rs:86](../../crates/daemon/src/session_manager.rs): `spawn_watcher` — tokio-таска, await'ит `JoinHandle`, затем удаляет запись из `agents` только если `spawn_id` совпадает. Без этого send падает навсегда и restart недостижим — мёртвый inbox блокирует сессию. `restart_agent` вызывается из `send_message` когда `inbox.send()` вернул `Err` (receiver дропнут — таска умерла, watcher ещё не сработал).

### EventBus: live-подписка ДО replay (H1)
[broadcast.rs:62](../../crates/daemon/src/broadcast.rs): `subscribe` сначала создаёт `broadcast::Receiver`, потом читает `events_since` из SQLite. События, опубликованные между replay и подпиской, попадают в буфер broadcast — не теряются. Дубликаты отсекаются потребителем по `seq`: в [server.rs:249](../../crates/daemon/src/server.rs) `last_sent` отслеживает max seq replay; live-события с `seq <= last_sent` пропускаются.

### Lagged recovery: replay из SQLite (H2)
[server.rs:269](../../crates/daemon/src/server.rs): если `broadcast::Receiver` отстал (буфер 256 переполнен) — `RecvError::Lagged(skipped)`. Молча завершать нельзя — дочитываем пропущенное из SQLite через `storage.events_since(session_id, last_sent)`.

### daemonize: fork ДО runtime (FR-001, FR-011)
[daemonize.rs](../../crates/daemon/src/daemonize.rs): один `fork` + `setsid` + `SIG_IGN` на SIGHUP + stdio → log. Double-fork избыточен — слушающие сокеты не открываются до отсоединения, `setsid` достаточно отрывает от управляющего терминала. fork делается ДО старта tokio runtime — иначе fork унаследовал бы runtime-состояние (см. BRIEF §2, решение №1 «Rust + tokio»). SIGHUP игнорируется явно после `setsid` (FR-011) — мы лидер сессии, но явный `SIG_IGN` гарантирует защиту от случайного HUP. Лог-файл 0600 — не утекают пути/токены.

### DaemonStop: ответ ДО shutdown (FR-006)
[server.rs:388](../../crates/daemon/src/server.rs): `DaemonStop` отвечает `Response::Ok`, затем `tokio::spawn` с `sleep(150ms)` → `shutdown.cancel()`. Задержка даёт время на запись/доставку ответа перед отменой сервера. Тот же graceful-путь что SIGTERM — `manager.shutdown_all()` + чистка сокета в `run()`.

### Error surfacing через синтетический EventKind::Error
[client.rs:129](../../crates/daemon/src/client.rs): `send` (fire-and-forget) не читает ответ. Если демон вернёт RPC-ошибку (например «модель не найдена в конфиге»), она останется в буфере read-half. `drain_events` держит read-half и при `rpc.error` формирует синтетический `Event { seq: 0, session_id: Uuid::nil(), kind: EventKind::Error { ... } }` — TUI/headless уже умеют рендерить. seq=0 / session_id=nil — Event не пишется в БД, формируется на стороне клиента.

## Gotchas [coverage: medium -- 3 sources]

- **`SessionAttach` игнорирует `last_seq`** — [server.rs:204](../../crates/daemon/src/server.rs): TODO комментарий — `last_seq: _` отбрасывается, всегда полный replay с 0. Инкрементальный re-attach не реализован. `RpcClient.last_seq` отслеживается, но не передаётся.
- **`DaemonRestart` — заглушка** — [server.rs:381](../../crates/daemon/src/server.rs): только логирует и возвращает `Ok`. TODO: фиксация состояния в SQLite + exec нового бинаря. D4 из spec — Фаза 8.
- **`UserInputAnswer` — заглушка** — [server.rs:366](../../crates/daemon/src/server.rs): «В Фазе 8 — заглушка; полная доставка ответа ask_user — Фаза 7». Возвращает `Response::Ok` без действия.
- **`spawn_locks` не очищается** — `HashMap<Id, Arc<Mutex<()>>>` растёт монотонно, записи не удаляются при завершении сессии. Утечка памяти на длинном аптайме с многими сессиями. Мелочь per-session, но для «недель аптайма» (Сценарий 1) копится.
- **`DaemonStatus.agents` всегда 0** — [server.rs:183](../../crates/daemon/src/server.rs): `agents: 0` захардкожено. Счётчик активных агент-тасок не вычисляется — только `sessions` из `list_sessions().len()`.
- **`handle_multiplex` отправляет пустую строку в inbox** — [session_manager.rs:176](../../crates/daemon/src/session_manager.rs): `Route::ToAgent` и `Route::Steer` шлют `String::new()` — реальный текст команды идёт через отдельный `MessageSend`. Заглушка, комментарий «реальный текст команды — через MessageSend».
- **`daemonize` unit-тест не запускает fork** — [daemonize.rs:148](../../crates/daemon/src/daemonize.rs): «Не запускаем реальный fork в unit-тесте». Полный end-to-end покрывается интеграционным smoke-тестом Фазы 5.
- **`restart_agent` пересоздаёт провайдера и читает сессию дважды** — [session_manager.rs:306](../../crates/daemon/src/session_manager.rs): дублирует логику `spawn_main_agent` (get_session, endpoint_for_model, make_provider). Не вынесено в общий хелпер — код duplication.
- **`AgentList` смешивает in-memory и SQLite** — [server.rs:355](../../crates/daemon/src/server.rs): активные субагенты из `subagents.list()` + главные из `storage.list_agents()`. Если главный агент завершён, но запись в БД есть — он попадёт в список как «активный». Различия статусов не отражены.
- **broadcast буфер 256 фиксирован** — [broadcast.rs:26](../../crates/daemon/src/broadcast.rs): `buffer_size: 256`. При интенсивном стриминге (8 субагентов × события) подписчик может отстать → `Lagged` → replay из SQLite. Не настраивается через конфиг.

## Sources [coverage: high -- 11 sources]

- [lib.rs](../../crates/daemon/src/lib.rs) — `run()`, shutdown-оркестрация, module exports
- [server.rs](../../crates/daemon/src/server.rs) — `RpcServer`, JSON-RPC handler, SessionAttach replay/Lagged, DaemonStop
- [session_manager.rs](../../crates/daemon/src/session_manager.rs) — `SessionManager`, find-or-spawn, spawn_watcher, restart_agent, multiplex
- [broadcast.rs](../../crates/daemon/src/broadcast.rs) — `EventBus`, publish/subscribe, `spawn_forwarder`
- [client.rs](../../crates/daemon/src/client.rs) — `RpcClient`, request/send/drain_events, synthetic Error
- [daemonize.rs](../../crates/daemon/src/daemonize.rs) — fork+setsid+SIGHUP+stdio→log
- [lock.rs](../../crates/daemon/src/lock.rs) — `DaemonLock`, atomic hard-link, kill-0
- [Cargo.toml](../../crates/daemon/Cargo.toml) — зависимости, features
- [BRIEF.md](../../BRIEF.md) — архитектурные решения №1/№2, фазы
- [docs/specs/2026-08-03-vpsagent.md](../../docs/specs/2026-08-03-vpsagent.md) — FR-001..FR-008, FR-020, H1/H5/H15/C10/C12, модель данных
- [docs/specs/2026-08-03-daemon-self-daemonize.md](../../docs/specs/2026-08-03-daemon-self-daemonize.md) — FR-001/FR-002/FR-005/FR-006/FR-008/FR-011, daemonize-специфика