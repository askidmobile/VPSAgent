# vpsagent-cli

## Purpose [coverage: high -- 4 sources]

`vpsagent` — единый статический бинарь CLI (crate `crates/vpsagent`, `[[bin]] name = "vpsagent"`). Это единственная точка входа для пользователя: один исполняемый файл содержит и демон, и клиент, и MCP-сервер, и TUI — режим выбирается подкомандой (`daemon`/`run`/`attach`/`mcp-serve`/`init`/`upgrade`/`provider`) или автоматически ([README.md](../../README.md) «Один статический бинарь», spec FR-001, FR-016, FR-058, NFR «Один бинарь»).

Daemon-first архитектура (spec §3 «Утверждённые решения», [README.md](../../README.md) «Ключевые особенности»): headless-демон держит агентов и сессии, переживает отключение SSH; thin-клиент подключается по Unix-сокету (attach/detach, модель tmux/Zellij). CLI отвечает за:
- запуск/остановку/статус/рестарт демона (FR-001, FR-006, FR-007, FR-020);
- headless-прогон задачи неинтерактивно (FR-016);
- attach к существующей сессии;
- MCP-серверный режим для внешних агентов (FR-058);
- первичную инициализацию (init-мастер провайдеров и ключей);
- самообновление из GitHub Releases (FR-073);
- управление провайдерами (`provider list/use/add/remove/models/edit`).

Клиент — тонкий: вся агентская работа и состояние — в демоне (`vpsagent-daemon`), CLI только парсит аргументы, поднимает/находит демона и гоняет RPC. На CLI ссылаются [README.md](../../README.md) (раздел «Использование») и spec FR-016/FR-058; от CLI зависят конечные пользователи, install-скрипт и `vpsagent upgrade`.

## Architecture [coverage: high -- 3 sources]

Единственный исходный файл — [crates/vpsagent/src/main.rs](../../crates/vpsagent/src/main.rs) (1166 строк). [Cargo.toml](../../crates/vpsagent/Cargo.toml) объявляет `[[bin]]` и зависимости на все внутренние crate'ы (`vpsagent-core`, `vpsagent-daemon`, `vpsagent-tui`, `vpsagent-runtime`, `vpsagent-providers`, `vpsagent-storage`) плюс `clap`, `tokio`, `anyhow`, `reqwest`, `serde_json`, `uuid`, `tracing`.

Структура `main.rs`:
- `Cli` / `Command` / `DaemonCmd` / `ProviderCmd` — clap-дерево подкоманд ([main.rs:20-133](../../crates/vpsagent/src/main.rs)).
- `fn main()` — диспетчер: специальный синхронный путь для `daemon`/`daemon restart` (до tokio runtime), затем общий tokio-runtime блок для остальных команд ([main.rs:135-307](../../crates/vpsagent/src/main.rs)).
- `run_daemon_sync` — запуск демона: daemonize (fork) ВНЕ runtime, затем child строит runtime ([main.rs:328-409](../../crates/vpsagent/src/main.rs)).
- `daemon_restart_sync` / `stop_for_restart` / `wait_socket_gone` — restart = stop + новый запуск ([main.rs:499-590](../../crates/vpsagent/src/main.rs)).
- `daemon_stop` / `daemon_status` / `format_uptime` — RPC-управление жизненным циклом ([main.rs:477-635](../../crates/vpsagent/src/main.rs)).
- `run_upgrade` / `version_is_newer` / `sha256_hex` — самообновление из GitHub Releases ([main.rs:642-857](../../crates/vpsagent/src/main.rs)).
- `run_headless` — FR-016 headless-прогон ([main.rs:861-995](../../crates/vpsagent/src/main.rs)).
- `run_attach` — упрощённый текстовый attach (Фаза 1) ([main.rs:998-1077](../../crates/vpsagent/src/main.rs)).
- `ensure_daemon` / `spawn_detached_daemon` — авто-подъём демона ([main.rs:1079-1151](../../crates/vpsagent/src/main.rs)).
- `provider_models` — live-список моделей провайдера ([main.rs:416-475](../../crates/vpsagent/src/main.rs)).
- `RoleText` trait — хелпер отображения роли сообщения ([main.rs:1153-1165](../../crates/vpsagent/src/main.rs)).

Точки входа: `main` → ветвление по `cli.command`. Подкоманды `daemon` (запуск) и `daemon restart` перехватываются **до** построения tokio runtime (критично для fork, см. Key Decisions); всё остальное — внутри `rt.block_on`.

## Talks To [coverage: high -- 3 sources]

Внутренние crate-зависимости (из [Cargo.toml](../../crates/vpsagent/Cargo.toml)):
- `vpsagent-core` — `Config`, `Request`, `Response`, `EventKind`, `Id`, `Message`, `Role`, `EndpointKind`. CLI грузит конфиг (`Config::load()`), формирует RPC-запросы и разбирает ответы/события.
- `vpsagent-daemon` — `Daemonize` (enum `Child`/`Parent`/`Unsupported`), `RpcClient`, `daemonize::daemonize`, `run`. CLI запускает демон (`vpsagent_daemon::run(config)`), делает fork через `daemonize`, и сам выступает RPC-клиентом (`RpcClient::connect` → `request`/`send`/`drain_events`).
- `vpsagent-tui` — `run`, `run_init`, `run_provider`, `fetch_live_models`, `kind_label`. TUI-диалог, init-мастер, менеджер провайдеров — весь интерактив в crate `tui`.
- `vpsagent-runtime` — `SubagentManager`, `serve_mcp`. Используется в `mcp-serve`.
- `vpsagent-storage` — `Storage::open`. Открывается напрямую в `mcp-serve` (MCP-серверу нужен storage для session).
- `vpsagent-providers` — подключён в [Cargo.toml](../../crates/vpsagent/Cargo.toml), но в `main.rs` напрямую не упоминается (используется транзитивно через `fetch_live_models`/runtime).

Внешние: `reqwest` (GitHub API + скачивание tarball), `tokio` (runtime, `UnixStream`, `process::Command`), `clap` (derive), `serde_json` (статус/стрим в JSON), `uuid` (`Uuid::nil()` для MCP), `tracing`/`tracing-subscriber` (`init_tracing`, env filter `vpsagent=info`).

Коммуникация с демоном — JSON-RPC поверх Unix-сокета (`config.paths.socket`, права 0600, spec FR-004): `RpcClient::connect` → `request`/`send` (fire-and-forget для `MessageSend`) → `drain_events` (server-push стрим событий). Подключение мимо демона идёт через `ensure_daemon` → `spawn_detached_daemon` (spawn `vpsagent daemon` с `stdin→null`).

## API Surface [coverage: high -- 2 sources]

Crate экспортирует только бинарь `vpsagent` (`[[bin]]`, библиотечного target нет — `main.rs` без `pub`). Внутренние элементы (не экспортируются, но определяют поведение CLI):

Подкоманды (`Command`, [main.rs:30-84](../../crates/vpsagent/src/main.rs)):
- `daemon [--foreground|--daemonize] [--log-file PATH]` — запуск демона; вложенные `stop`, `status [--output-format text|json]`, `restart`.
- `run <task> [--model M] [--output-format text|json|stream-json]` — headless-прогон (FR-016).
- `attach [session-id]` — подключение к сессии (без id — список).
- `mcp-serve` — MCP-сервер (FR-058).
- `init` — интерактивный init-мастер.
- `upgrade [--check] [--force]` — самообновление.
- `provider [list|use <model>|add|remove <name>|models <name> [--save]|edit [name]]` — управление провайдерами; без подкоманды — TUI-менеджер.

Глобальный флаг: `--model` (переопределяет `default_model` из конфига).

RPC-запросы, отправляемые CLI: `Request::DaemonStop` (FR-006), `Request::DaemonStatus` (FR-007), `Request::SessionCreate { cwd, model }`, `Request::MessageSend { session_id, text, target }`, `Request::SessionAttach { session_id, last_seq }`, `Request::SessionList`. Ответы: `Response::Ok`, `Response::DaemonStatus(s)`, `Response::Session(s)`, `Response::SessionList(v)`, `Response::SessionAttach { messages, .. }`, `Response::Error { code, message }`.

События (`EventKind`, стримятся через `drain_events`): `TextDelta`, `ThinkingDelta`, `UserMessage`, `ToolCallStart`, `ToolCallEnd`, `AgentFinished`, `Error`.

Константы самообновления: `UPD_OWNER = "askidmobile"`, `UPD_REPO = "VPSAgent"`, `UPD_ARCH = "x86_64-unknown-linux-musl"` ([main.rs:638-640](../../crates/vpsagent/src/main.rs)).

## Data [coverage: low -- 1 source]

CLI не владеет персистентным состоянием — всё в демоне (SQLite, см. `vpsagent-storage`). CLI работает с:
- `Config` (`vpsagent_core::Config`) — грузится через `Config::load()?` в `main`, мутируется в `provider use/remove/models` и сохраняется `config.save()?`. Пути: `config.paths.socket`, `config.paths.log_file`, `config.paths.db`, `config.paths.data_dir`.
- Секреты — через `config.remove_secret(&kr)` (при `provider remove`), `config.needs_init()` для автозапуска init.
- Временные файлы: `std::env::temp_dir().join("vpsagent-upgrade-{pid}")` — tarball + распакованный бинарь при `upgrade`, удаляется в конце.
- `tmpdir`/`exe.new`/`exe.bak` — атомарная замена бинаря рядом с `std::env::current_exe()`.

Состояние демона (читается CLI через RPC, не хранится): pid, uptime, version, sessions, agents (`Response::DaemonStatus`).

## Key Decisions [coverage: high -- 3 sources]

1. **Fork ДО tokio runtime (критичный ordering).** `vpsagent daemon` и `daemon restart` обрабатываются в синхронной `main` **до** построения tokio runtime ([main.rs:142-169](../../crates/vpsagent/src/main.rs), комментарии [main.rs:139-145](../../crates/vpsagent/src/main.rs) и [main.rs:321-327](../../crates/vpsagent/src/main.rs)). Причина: fork унаследует epoll/kqueue fd родительского runtime, и в child упадёт `"failed to wake I/O driver: Bad file descriptor"`. Поэтому `run_daemon_sync` сначала делает `daemonize` (fork+setsid+stdio→log), и только потом child строит собственный `multi_thread` runtime и зовёт `vpsagent_daemon::run`. Это явно отмечено в spec-контексте NFR «Один бинарь» и реализовано как специальный путь вне `#[tokio::main]`.

2. **Restart = stop + новый запуск на стороне CLI, не RPC.** `daemon_restart_sync` ([main.rs:512-535](../../crates/vpsagent/src/main.rs)) сначала останавливает демон через `DaemonStop` RPC в короткоживущем `current_thread` runtime, ждёт исчезновения сокета (`wait_socket_gone`, до 3 сек), затем зовёт `run_daemon_sync` (новый fork+runtime). Комментарий [main.rs:510-511](../../crates/vpsagent/src/main.rs): НЕ использует `Request::DaemonRestart` RPC (заглушка D4, сложный exec-в-демоне) — «проще и надёжнее». Если демон не был запущен, restart всё равно стартует новый (не ошибка). В `match` внутри runtime на `DaemonCmd::Restart` стоит `anyhow::bail!("restart должен обрабатываться в синхронной main до tokio runtime")` — защита от двойного пути ([main.rs:213-215](../../crates/vpsagent/src/main.rs)).

3. **Режим daemonize: --foreground > --daemonize > auto.** `run_daemon_sync` [main.rs:336-343](../../crates/vpsagent/src/main.rs): foreground имеет приоритет, затем явный `--daemonize`, иначе auto (терминал → foreground, pipe/no-TTY → daemonize). `Daemonize::Unsupported` (не-Unix) → foreground с предупреждением (FR-008).

4. **`ensure_daemon` — авто-подъём демона с переиспользованием общего пути (FR-010).** `ensure_daemon` ([main.rs:1080-1097](../../crates/vpsagent/src/main.rs)) проверяет сокет; если жив — Ok, если сокет мусорный — удаляет. Иначе `spawn_detached_daemon` spawn'ит `vpsagent daemon` с `stdin/stdout/stderr → null` (триггерит auto-daemonize в `run_daemon_sync`), делает `pre_exec setsid` для отсоединения spawn-родителя, reap'ит child через `tokio::spawn(child.wait())` (не зомби), polling сокета до 5 сек. Комментарий [main.rs:1099-1105](../../crates/vpsagent/src/main.rs): `ensure_daemon` и прямой `vpsagent daemon` делят один кодовый путь отсоединения — FR-010.

5. **Self-upgrade: GitHub Releases, SHA256, атомарный rename.** `run_upgrade` ([main.rs:648-810](../../crates/vpsagent/src/main.rs)): GitHub API `/releases/latest` → `tag_name` → semver-сравнение (`version_is_newer`, простая major.minor.patch). Скачивает `vpsagent-v{latest}-x86_64-unknown-linux-musl.tar.gz`, проверяет SHA256 (через внешний `shasum`/`sha256sum`, без SHA-крейта — [main.rs:836-857](../../crates/vpsagent/src/main.rs)). Атомарная замена: `extracted → exe.new → exe → exe.bak → exe.new → exe` (rename-стратегия обходит `ETXTBSY` на Linux при замене запущенного бинаря, [main.rs:777-804](../../crates/vpsagent/src/main.rs)), `chmod 0o755`, cleanup. `--check` — только проверить; `--force` — переустановить даже при совпадении версий. Соответствует README «Обновление» и FR-073.

6. **Автозапуск init при первом запуске.** [main.rs:178-195](../../crates/vpsagent/src/main.rs): для команд `None`/`run`/`attach`/`mcp-serve`/`init`, если `config.needs_init()` и `stdin().is_terminal()` — запускает `vpsagent_tui::run_init()`. Не запускается для `daemon stop/status` (не требуют секретов).

## Gotchas [coverage: medium -- 2 sources]

- **epoll/kqueue fd и fork** — главный подводный камень. Любой путь, где fork может произойти после построения tokio runtime, упадёт в child. Поэтому `daemon` и `daemon restart` вынесены из `#[tokio::main]`-блока. Не добавляйте fork внутрь runtime без пересмотра этого решения (комментарии [main.rs:139-145](../../crates/vpsagent/src/main.rs), [main.rs:321-327](../../crates/vpsagent/src/main.rs)).
- **`daemon restart` unreachable в runtime-match.** Если логика диспетчеризации сломается и `Restart` дойдёт до runtime-блока, `anyhow::bail!` сработает как assertion ([main.rs:213-215](../../crates/vpsagent/src/main.rs)).
- **Сокет-файл-мусор.** `ensure_daemon` удаляет сокет, если он существует, но демон не отвечает ([main.rs:1088-1091](../../crates/vpsagent/src/main.rs)). `wait_socket_gone` при restart ждёт до 3 сек; если сокет не исчез — не фатально, новый демон почистит ([main.rs:528-531](../../crates/vpsagent/src/main.rs), [main.rs:578-590](../../crates/vpsagent/src/main.rs)).
- **`upgrade` требует внешний `tar`.** Распаковка через `std::process::Command::new("tar")` ([main.rs:758-765](../../crates/vpsagent/src/main.rs)) — на минимальных образах без `tar` упадёт. SHA256 — через `shasum`/`sha256sum` (возвращает пустую строку, если ни одного нет; проверка пропускается с warn, [main.rs:750-752](../../crates/vpsagent/src/main.rs)).
- **`UPD_ARCH` захардкожен** в `x86_64-unknown-linux-musl` ([main.rs:640](../../crates/vpsagent/src/main.rs)) — `upgrade` не работает на macOS/других архитектурах (README: «macOS и другие архитектуры: установщик не поддерживает»).
- **`ETXTBSY` при замене бинаря** — Linux падает на `fs::copy` поверх запущенного бинаря; поэтому rename-стратегия с `.new`/`.bak` ([main.rs:777-804](../../crates/vpsagent/src/main.rs)). Откаты: если `exe → exe.bak` не вышел, `exe.new` возвращается в tmp; если `exe.new → exe` не вышел, старый бинарь возвращается на место.
- **`attach` — упрощённый текстовый вывод (Фаза 1).** Комментарий [main.rs:997](../../crates/vpsagent/src/main.rs): «Полноценный TUI — Фаза 2». Без `session_id` печатает список в `eprintln` и просит указать ID.
- **`run` exit codes.** `failed` → `exit(1)`; `!finished` (соединение закрыто) → `exit(1)`; успех → `Ok(())` ([main.rs:985-994](../../crates/vpsagent/src/main.rs)). FR-016 требует «осмысленные exit codes».
- **`provider models` live-запрос** — только для `EndpointKind::OpenaiCompat` (`GET {base_url}/models`, таймаут 10 с в `vpsagent_tui::fetch_live_models`); для остальных — модели из конфига ([main.rs:424-442](../../crates/vpsagent/src/main.rs)). `--save` без live-данных не меняет конфиг ([main.rs:469-471](../../crates/vpsagent/src/main.rs)).
- **`provider remove` удаляет API-ключ** из secrets вместе с endpoint ([main.rs:285-296](../../crates/vpsagent/src/main.rs)) — необратимо без бэкапа конфига.
- **`mcp-serve` открывает storage напрямую** (`vpsagent_storage::Storage::open`), а не через демона — но `ensure_daemon` всё равно вызывается ([main.rs:226-238](../../crates/vpsagent/src/main.rs)). `Uuid::nil()` передаётся как session id.

## Sources [coverage: high -- 4 sources]

- [crates/vpsagent/Cargo.toml](../../crates/vpsagent/Cargo.toml) — `[[bin]]`, зависимости.
- [crates/vpsagent/src/main.rs](../../crates/vpsagent/src/main.rs) — вся реализация (1166 строк).
- [README.md](../../README.md) — разделы «Использование», «Обновление», «Управление демоном», «Workspace».
- [docs/specs/2026-08-03-vpsagent.md](../../docs/specs/2026-08-03-vpsagent.md) — FR-001, FR-002, FR-003, FR-004, FR-005, FR-006, FR-007, FR-008, FR-010, FR-012, FR-016, FR-020, FR-058, FR-073; NFR «Один бинарь»; §3 утверждённые решения.