# tui (vpsagent-tui)

Терминальный клиент VPSAgent: интерактивный TUI на ratatui + crossterm. Три режима: основной цикл сессии (`run`), мастер инициализации (`run_init`), менеджер провайдеров (`provider::run`). Реестр провайдеров грузится с models.dev.

## Purpose [coverage: medium — 3 sources]

Крейт `vpsagent-tui` — thin-клиент к демону (FR-002). Подключается к Unix-сокету, создаёт сессию, attachится к стриму событий, рендерит UI и обрабатывает клавиатуру. Не держит состояние агентов сам — только отображает события от демона.

Три публичных режима:
- `run()` — основной диалог: deck-обзор агентов (FR-031), фокус-стрим (FR-032), ввод (FR-033), permission-диалог (FR-012/FR-013).
- `run_init()` — мастер first-run настройки провайдера (источник: models.dev).
- `provider::run()` — менеджер настроенных endpoint'ов: список, live-модели, редактирование, удаление, добавление.

Зависимости от крейтов: `vpsagent-core` (типы: `Config`, `Event`, `Request`, `Response`, `AgentInfo`, `EventKind`, `Id`, `Session`, `TokenUsage`, `ModelEndpoint`, `EndpointKind`, `AgentStatus`), `vpsagent-daemon` (`RpcClient`). CLI-бинарь (`vpsagent` main) делегирует сюда.

## Architecture [coverage: high — 6 sources]

```
crates/tui/src/
├── lib.rs        — run(), main_loop(), handle_key(); re-exports
├── app.rs        — App (состояние), apply_event(), apply_text/thinking_delta()
├── ui/mod.rs     — render(): deck + focus + input + status; format_tokens()
├── init.rs       — run_init() мастер (4 шага), InitState, Row/Pick, rebuild_rows()
├── provider.rs   — run() менеджер, State, EditState, fetch_live_models(), apply_edit()
└── registry.rs   — load_registry() (models.dev), Category, provider_category(), endpoint_kind()
```

Точка входа `run()` ([lib.rs](../../crates/tui/src/lib.rs) L36):
1. Проверка сокета демона (`config.paths.socket`); bail если нет.
2. `RpcClient::connect` → `Arc` (разделяется UI-циклом и фоновой задачей).
3. `Request::SessionCreate { cwd, model }` → `Response::Session(s)`.
4. `Request::SessionAttach { session_id, last_seq: None }`.
5. `tokio::spawn` фоновая задача: `client.dain_events(|ev| event_tx.send(ev))` → `mpsc::unbounded_channel`.
6. `enable_raw_mode` + `EnterAlternateScreen` + `CrosstermBackend`.
7. `main_loop`: `tokio::select!` между `EventStream::next()` (клавиатура) и `event_rx.recv()` (события демона). Каждый кадр `terminal.draw(|f| ui::render(f, app))`.
8. Выход → `disable_raw_mode` + `LeaveAlternateScreen`.

`App` ([app.rs](../../crates/tui/src/app.rs) L19-52) — центральное состояние: `session`, `agents: Vec<AgentInfo>` (deck), `texts: HashMap<Id, String>` (стрим по агентам), `agent_text` (общий буфер), `input`, `input_history`, `status`, `agent_busy`, `auto_scroll`, `selected_agent`, `pending_permission: Option<PendingPermission>`, `current_model`, `current_provider`, `token_usage`.

`apply_event(EventKind)` ([app.rs](../../crates/tui/src/app.rs) L182-238) — редуктор: `TextDelta`/`ThinkingDelta` → буфер, `AgentSpawned` → upsert + model/provider, `TokenTick` → token_usage, `AgentFinished` → agent_busy=false, `PermissionRequest` → pending_permission, `Error` → status.

`ui::render` ([ui/mod.rs](../../crates/tui/src/ui/mod.rs) L12) — вертикальный layout: deck (динамическая высота) → focus-stream (`Min(3)`) → input (`Length(3)`) → status (`Length(1)`).

`init::run_init` ([init.rs](../../crates/tui/src/init.rs) L373) — 4 шага: выбор провайдера → ключ/url/протокол → модель → запись. `InitState` с `rows: Vec<Row>` (плоский список для List), `rebuild_rows()` пересчитывает при поиске/раскрытии категорий.

`provider::run` ([provider.rs](../../crates/tui/src/provider.rs) L324) — экраны (`Screen::List/Models/ConfirmDelete/Edit`), отложенные сетевые действия через флаги `pending_*` (главный цикл выполняет async-вызовы после отрисовки статуса).

`registry::load_registry` ([registry.rs](../../crates/tui/src/registry.rs) L105) — `try_load()` (models.dev `api.json`, timeout 15s) → fallback на встроенный список (3 провайдера).

## Talks To [coverage: medium — 4 sources]

- **vpsagent-daemon** через `RpcClient`: `SessionCreate`, `SessionAttach`, `MessageSend`, `PermissionAnswer`, `AgentList`, `drain_events(callback)`. Клиент в `Arc` — read-half занят фоновой drain-задачей, поэтому F1 (обновить список агентов) открывает **отдельное одноразовое подключение** ([lib.rs](../../crates/tui/src/lib.rs) L219).
- **vpsagent-core**: типы `Config`, `Session`, `AgentInfo`, `EventKind`, `Event`, `Request`, `Response`, `TokenUsage`, `ModelEndpoint`, `EndpointKind`, `AgentStatus`, `Id`. `Config::load/save/save_secrets/remove_secret/endpoint_mut/list_endpoints/set_default_model/remove_endpoint`.
- **reqwest** (через workspace): `registry` → `GET https://models.dev/api.json`; `provider::fetch_live_models` и `init` → `GET {base_url}/models` (OpenAI-compat `/v1/models`).
- **ratatui + crossterm**: `CrosstermBackend`, `EventStream`, `Terminal`, `Layout`, `Paragraph`, `List`, `ListState`, `Block`, `Borders`, `Span`, `Line`, `Wrap`, `Style`, `Color`, `Modifier`. `enable_raw_mode`/`disable_raw_mode`, `EnterAlternateScreen`/`LeaveAlternateScreen`.

Между модулями крейта: `lib::run` → `app::App`, `ui::render`; `provider::run` → `init::run_init` (при `launch_add`), `init::mask`; `init::run_init` → `registry::load_registry/provider_category/endpoint_kind`.

## API Surface [coverage: medium — 4 sources]

Публичные re-exports из [lib.rs](../../crates/tui/src/lib.rs) L12-14:
- `pub use init::run_init`
- `pub use provider::{fetch_live_models, kind_label, run as run_provider}`
- `pub use registry::{endpoint_kind, load_registry, provider_category, Category, RegistryProvider}`

Функции:
- `pub async fn run(config: &Config, cwd: &str, model: Option<&str>) -> Result<()>` — основной TUI.
- `pub async fn run_init() -> Result<Config>` — мастер инициализации, возвращает сохранённый конфиг.
- `pub async fn run_provider(config: Config, edit_name: Option<&str>) -> Result<()>` — менеджер провайдеров.
- `pub async fn fetch_live_models(config: &Config, ep: &ModelEndpoint) -> Result<Vec<String>>` — live-список моделей (только `OpenaiCompat`).
- `pub fn kind_label(kind: EndpointKind) -> &'static str` — `"openai_compat"`/`"openai_responses"`/`"anthropic"`.
- `pub fn endpoint_kind(npm: Option<&str>) -> EndpointKind` — маппинг npm-пакета → тип.
- `pub fn provider_category(id: &str) -> Category` — классификация провайдера.
- `pub async fn load_registry() -> Vec<RegistryProvider>` — реестр с fallback.

Типы: `App`, `PendingPermission`, `Category` (`FirstParty`/`Cloud`/`Aggregator`/`Local`/`Other`), `RegistryProvider`, `EditOutcome` (`Saved`/`Noop`). `InitState`, `State`, `EditState`, `Screen`, `Pick`, `Row` — внутренние (не `pub`).

RPC-методы демона, используемые TUI: `SessionCreate`, `SessionAttach`, `MessageSend`, `PermissionAnswer`, `AgentList`.

## Data [coverage: medium — 3 sources]

TUI не владеет персистентностью — всё в демоне (SQLite) и конфиге (`vpsagent-core::Config`). TUI держит только in-memory состояние.

`App` ([app.rs](../../crates/tui/src/app.rs)):
- `texts: HashMap<Id, String>` — стримы по агентам, обрезаются до `MAX_AGENT_TEXT = 256 * 1024` байт по границе char ([app.rs](../../crates/tui/src/app.rs) L9).
- `agents: Vec<AgentInfo>` — deck, обновляется через `upsert_agent`.
- `events: VecDeque<String>` — лог последних 200 событий.
- `token_usage: TokenUsage` — из `EventKind::TokenTick`.

`InitState` ([init.rs](../../crates/tui/src/init.rs)): `registry`, `rows`, `expanded: HashSet<Category>`, `search`, `focus`, `pick`, custom-поля, `models`, `default_model`.

`State` (менеджер, [provider.rs](../../crates/tui/src/provider.rs)): `config: Config` (перечитывается с диска после каждого действия), `cursor`, `models`/`models_live`, `edit: Option<EditState>`, `pending_*` флаги.

`registry` ([registry.rs](../../crates/tui/src/registry.rs)): `RegistryProvider { id, name, api, npm, models }`. Источник — `https://models.dev/api.json` (кэш `HashMap<String, ApiProvider>`), fallback — встроенный список из 3 провайдеров (openai, anthropic, openrouter).

Данные на диске, которых касается TUI: `Config` (config-файл), `secrets.toml` (`config.paths.data_dir/secrets.toml`) — `load_existing_secrets`/`config.save_secrets`.

## Key Decisions [coverage: medium — 4 sources]

- **Thin-клиент (FR-002)**: TUI не хранит агентов, только отображает события. Обрыв TUI ≠ остановка демона. `run()` сразу attach'ится и читает стрим.
- **Фоновая задача drain + канал**: `tokio::spawn` + `mpsc::unbounded_channel` разделяют IO событий и UI-цикл. `Arc<RpcClient>` — общий read-half для drain, но F1 открывает **второе соединение** (`RpcClient::connect(socket)`) т.к. основной занят ([lib.rs](../../crates/tui/src/lib.rs) L215-228, комментарий: «основной read-half занят фоновой задачей drain_events»).
- **Курсор по char, не байтам**: кириллица = 2 байта на char; `cursor_x = input_area.x + 1 + (app.input.chars().count() as u16)` ([ui/mod.rs](../../crates/tui/src/ui/mod.rs) L39-45, комментарий: «Курсор (по символам, не байтам — кириллица 2 байта на char)»).
- **Маркер мышления «💭 » один раз на блок**: `apply_thinking_delta` ставит маркер только когда буфер пуст или заканчивается на `\n` — иначе дублировался бы «💭 The💭 user💭 just…» ([app.rs](../../crates/tui/src/app.rs) L137-142, тесты L266-318).
- **Обрезка буфера по границе char**: `while !buf.is_char_boundary(start) { start += 1; }` — не рвать многобайтные символы ([app.rs](../../crates/tui/src/app.rs) L116-119).
- **Deck FR-031**: карточки агентов со статус-символом (`●`/`✓`/`✗`/`○`), цветом, именем, `last_action`, суммой токенов. Высота deck — 1 строка на агента, максимум 5 ([ui/mod.rs](../../crates/tui/src/ui/mod.rs) L98-105).
- **Фокус FR-032**: `Tab` переключает `selected_agent` по кругу; `current_text()` показывает текст выбранного агента или общий буфер; авто-скролл вниз по `auto_scroll`.
- **Permission y/n (FR-012/FR-013)**: `pending_permission` перехватывает клавиши y/n в `handle_key`, отправляет `Request::PermissionAnswer { call_id, allowed }`.
- **Реестр models.dev**: открытый реестр AI SDK, fallback на встроенный список при сетевом сбое. Классификация по 5 категориям — ручной top-25 список ([registry.rs](../../crates/tui/src/registry.rs) L54-76).
- **ListState для скролла**: init-мастер рендерит провайдеров через `List` + `ListState::select` — авто-скролл курсора при 180 провайдерах (фикс бага ухода курсора за экран, [init.rs](../../crates/tui/src/init.rs) L621-623, L776-778).
- **TermGuard RAII** в provider.rs: raw mode + alternate screen, восстановление при Drop — гарантия возврата терминала даже при ошибке ([provider.rs](../../crates/tui/src/provider.rs) L31-47).

## Gotchas [coverage: medium — 4 sources]

- **F1 — второе подключение**: основной `RpcClient` в `Arc` занят drain-задачей; `AgentList` идёт через `RpcClient::connect(socket)` заново. Если сокет недоступен — тихий `vec![]` ([lib.rs](../../crates/tui/src/lib.rs) L219-228).
- **ThinkingDelta после текста**: `TextDelta` после `ThinkingDelta` не несёт маркер `💭` — это финальный ответ. Тест `text_after_thinking_has_no_marker` ([app.rs](../../crates/tui/src/app.rs) L305-318).
- **MAX_AGENT_TEXT 256 КБ**: превышение → обрезка головы по границе char. Дублирование в `agent_text` если `selected_agent.is_none()` ([app.rs](../../crates/tui/src/app.rs) L111-134).
- **Курсор по char**: `app.input.chars().count()`, не `len()` — кириллица 2 байта. Кламп по `input_area.width.saturating_sub(2)` ([ui/mod.rs](../../crates/tui/src/ui/mod.rs) L43).
- **default_model должен быть в models эндпоинта**: в init шаг 2 если введённая модель не в списке — добавляется принудительно. Комментарий: без этого `endpoint_for_model` → `None` → «модель не найдена в конфиге» при спавне ([init.rs](../../crates/tui/src/init.rs) L321-328).
- **Live-модели только OpenaiCompat**: `fetch_live_models` bail'ит для `OpenaiResponses`/`Anthropic` ([provider.rs](../../crates/tui/src/provider.rs) L272-278). `GET {base_url}/models`, `Authorization: Bearer {key}`, парсит `body["data"][*]["id"]`.
- **Конфликт default_model при редактировании**: новый список моделей без текущей `default_model` → диалог y/n, замена на первую из нового списка ([provider.rs](../../crates/tui/src/provider.rs) L197-207, L688-718).
- **mask() для ключей**: первые/последние 3 символа, `len <= 6` → все звёздочки. Используется в init и provider edit ([init.rs](../../crates/tui/src/init.rs) L793-799).
- **`stream_area` — dead code** ([ui/mod.rs](../../crates/tui/src/ui/mod.rs) L176-182): заглушка для будущих компонент, `#[allow(dead_code)]`.
- **Phase 1 limitation**: `lib.rs` doc-comment (L3-4) — «Фаза 1: минимальный — фокус-панель стрима агента + ввод + статус-бар. Фаза 2 добавит deck-обзор, markdown-рендер, AskDialog, slash-команды». Deck уже реализован (FR-031), markdown-рендер/AskDialog/slash-команды — future.
- **Ctrl+C/Ctrl+D = выход** (`handle_key` возвращает `Ok(false)`). `Up` в input — recall последнего из `input_history` ([lib.rs](../../crates/tui/src/lib.rs) L194-198).
- **EventStream**: `crossterm::event::EventStream` + `futures::StreamExt::next` — async-чтение клавиатуры без блокировки.

## Sources [coverage: high — 8 sources]

- [lib.rs](../../crates/tui/src/lib.rs) — `run()`, `main_loop()`, `handle_key()`, re-exports.
- [app.rs](../../crates/tui/src/app.rs) — `App`, `PendingPermission`, `apply_event`, `apply_text_delta`, `apply_thinking_delta`, тесты мышления.
- [ui/mod.rs](../../crates/tui/src/ui/mod.rs) — `render`, `render_deck`, `render_focus`, `format_tokens`, `deck_height`.
- [init.rs](../../crates/tui/src/init.rs) — `run_init`, `InitState`, `Row`/`Pick`, `rebuild_rows`, `build_endpoint`, `save_config`, `mask`, тесты.
- [provider.rs](../../crates/tui/src/provider.rs) — `run`, `State`, `EditState`, `fetch_live_models`, `apply_edit`, `TermGuard`, `print_table`, `render`, тесты.
- [registry.rs](../../crates/tui/src/registry.rs) — `load_registry`, `try_load`, `fallback`, `Category`, `provider_category`, `endpoint_kind`, `RegistryProvider`.
- [Cargo.toml](../../crates/tui/Cargo.toml) — зависимости, workspace links.
- [docs/specs/2026-08-03-vpsagent.md](../../docs/specs/2026-08-03-vpsagent.md) — FR-002, FR-012, FR-013, FR-030–FR-033.