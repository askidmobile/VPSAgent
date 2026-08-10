# runtime (vpsagent-runtime)

Краш-схема агентного харнеса VPSAgent — цикл «сообщения → провайдер → инструменты → повтор», субагенты, права, MCP, скиллы, компактификация, A/B-раннер, критики, rewind, hooks, slash-команды.

## Purpose [coverage: medium -- 3 источника]

Крейт `vpsagent-runtime` — исполнительное ядро агента. Получает `AgentParams`, крутит harness-цикл (FR-027), вызывает провайдера, исполняет tool calls, следит за правами (FR-012), лимитом витков (`MAX_TURNS=30`), компактификацией контекста (FR-070) и усечением вывода. Управляет субагентами через `SubagentManager` (спавн, лимит глубины 3, fork-контекст, сужение инструментов FR-015). Содержит A/B-раннер (FR-053), классификатор мультипотока (FR-055), реестр скиллов (FR-040), определения субагентов, MCP-клиент и MCP-сервер (FR-057/FR-058), критиков (FR-061), rewind (FR-071), hooks (FR-060), slash-команды (FR-043), memory (FR-018).

Зависимости: `tui` (через event-канал), `daemon` (через `PendingPermissions`/`PendingRequests`), `providers` (через `Provider` trait), `storage` (через `Storage`). Зависит от крейтов `vpsagent-core`, `vpsagent-storage`, `vpsagent-providers`.

## Architecture [coverage: high -- 20 источников]

Модульная структура (все модули объявлены в [lib.rs](../../crates/runtime/src/lib.rs)):

- [agent_loop.rs](../../crates/runtime/src/agent_loop.rs) — `run_agent` + `AgentParams`, главный harness-цикл (403 строки).
- [subagent.rs](../../crates/runtime/src/subagent.rs) — `SubagentManager`, спавн tokio-тасок, `depth_of`, `SubAgentHandle`.
- [ab.rs](../../crates/runtime/src/ab.rs) — `AbRunner`, `AbRun`, `AbResult`; A/B-прогоны (98 строк).
- [classifier.rs](../../crates/runtime/src/classifier.rs) — `Route`, `classify`, `is_multiplex_command`; маршрутизация сообщений.
- [compact.rs](../../crates/runtime/src/compact.rs) — `compact`, `estimate_tokens`, `COMPACT_THRESHOLD=60_000`.
- [skills.rs](../../crates/runtime/src/skills.rs) — `SkillRegistry`, `Skill`, парсер SKILL.md.
- [permissions.rs](../../crates/runtime/src/permissions.rs) — `Permissions`, `Decision`, `check_allowed`.
- [pending.rs](../../crates/runtime/src/pending.rs) — `PendingPermissions`, `PendingRequests`, `Answer`.
- [mcp.rs](../../crates/runtime/src/mcp.rs) — `McpClient`, `McpServerConfig`, `McpTool`, `full_tool_name`.
- [mcp_server.rs](../../crates/runtime/src/mcp_server.rs) — `serve_mcp`, `EXPOSED_TOOLS`.
- [definition.rs](../../crates/runtime/src/definition.rs) — `AgentDefinition`, `DefinitionRegistry`.
- [critic.rs](../../crates/runtime/src/critic.rs) — `run_review`, `code_reviewer_definition`, `MAX_REVIEW_ITERATIONS=3`.
- [rewind.rs](../../crates/runtime/src/rewind.rs) — `RewindStore`, `SessionSnapshot`.
- [hooks.rs](../../crates/runtime/src/hooks.rs) — `Hooks`, `HookConfig`, `HookEvent`.
- [commands.rs](../../crates/runtime/src/commands.rs) — `CommandRegistry`, `Command`, `$ARGUMENTS`.
- [context.rs](../../crates/runtime/src/context.rs) — `system_prompt` сборка.
- [memory.rs](../../crates/runtime/src/memory.rs) — `collect_memory`, иерархия AGENTS.md.
- [truncate.rs](../../crates/runtime/src/truncate.rs) — `apply`, `truncate_chars`, `LIMIT=30_000`.
- `tools` — `Registry`, `Tool`, `ToolContext`, `ToolOutput` (реэкспорт из lib.rs).
- `skills_validate` — `template`, `validate_generated`, `Validation` (реэкспорт).

Точка входа — `run_agent(params: AgentParams)`, блокирует до `Done`/`Failed`/`Interrupted`.

## Talks To [coverage: medium -- 4 источника]

- **vpsagent-core** — типы `Message`, `ContentBlock`, `EventKind`, `AgentInfo`, `AgentKind`, `AgentStatus`, `TokenUsage`, `PermissionMode`, `Config`, `Id`.
- **vpsagent-providers** — `Provider` trait, `ChatRequest`, `StreamChunk` (`TextDelta`/`ThinkingDelta`/`ToolCall`/`Usage`/`Done`), `make_provider` фабрика, `ModelStatsRegistry`, `ModelRunMetric`.
- **vpsagent-storage** — `Storage` (`insert_message`, `upsert_agent`, `list_agents`, `get_session`).
- **Внешние MCP-серверы** — через stdio JSON-RPC 2.0 ([mcp.rs](../../crates/runtime/src/mcp.rs)).
- **Демон** — через `PendingPermissions` (C1) и `PendingRequests` (C15): oneshot-каналы, демон вызывает `resolve`/`answer`.
- **TUI/headless** — через `event_tx: mpsc::UnboundedSender<EventKind>`.

Коммуникация асинхронная (tokio), стриминг через `futures::StreamExt`. Субагенты — изолированные tokio-таски со своими `CancellationToken` и `inbox`.

## API Surface [coverage: high -- 18 источников]

Публичные реэкспорты из [lib.rs](../../crates/runtime/src/lib.rs):

```rust path=/Volumes/Askid Dev/Projects/VPSAgent/crates/runtime/src/lib.rs start=24
pub use ab::{AbResult, AbRun, AbRunner};
pub use agent_loop::{run_agent, AgentParams};
pub use classifier::{classify, is_multiplex_command, Route};
pub use commands::{Command, CommandRegistry};
pub use compact::{compact, estimate_tokens, COMPACT_THRESHOLD};
pub use critic::{code_reviewer_definition, run_review, ReviewResult, CODE_REVIEWER_PROMPT, MAX_REVIEW_ITERATIONS};
pub use definition::{AgentDefinition, DefinitionRegistry};
pub use hooks::{HookConfig, HookEvent, Hooks};
pub use mcp::{full_tool_name, McpClient, McpServerConfig, McpTool};
pub use mcp_server::serve_mcp;
pub use pending::{Answer, PendingPermissions, PendingRequests};
pub use permissions::{Decision, Permissions};
pub use rewind::{RewindStore, SessionSnapshot};
pub use skills::{Skill, SkillRegistry};
pub use skills_validate::{template, validate_generated, Validation};
pub use subagent::SubagentManager;
pub use tools::{Registry, Tool, ToolContext, ToolOutput};
```

`AgentParams` (поля из [agent_loop.rs:28-56](../../crates/runtime/src/agent_loop.rs)):

```rust path=/Volumes/Askid Dev/Projects/VPSAgent/crates/runtime/src/agent_loop.rs start=28
pub struct AgentParams {
    pub session_id: Id,
    pub agent_id: Id,
    pub model: String,
    pub provider_name: String,
    pub cwd: PathBuf,
    pub provider: Arc<dyn Provider>,
    pub storage: Storage,
    pub event_tx: mpsc::UnboundedSender<EventKind>,
    pub inbox: mpsc::UnboundedReceiver<String>,
    pub cancel: CancellationToken,
    pub permissions: Permissions,
    pub subagents: SubagentManager,
    pub initial_history: Vec<Message>,
    pub def_prompt: Option<String>,
    pub allowed_tools: Option<Vec<String>>,
    pub pending: PendingPermissions,
    pub pending_requests: PendingRequests,
}
```

`Route` enum ([classifier.rs:13-22](../../crates/runtime/src/classifier.rs)): `Main`, `ToAgent(Id)`, `SpawnNew { task }`, `Steer(Id, String)`.

`Decision` enum ([permissions.rs:10-17](../../crates/runtime/src/permissions.rs)): `Allow`, `Deny(String)`, `Ask`.

`Answer` enum ([pending.rs:49-54](../../crates/runtime/src/pending.rs)): `Permission(bool)`, `Text(String)`.

`SubagentManager` методы: `new`, `with_pending`, `with_pending_requests`, `spawn`, `depth_of`, `register_definition`, `get_definition`, `pending`, `definitions`.

`McpClient` методы: `spawn(cfg)`, `call_tool(tool, args)`. `Drop` убивает дочерний процесс.

`AbRunner` методы: `new`, `start(task, models)`, `record_real_result(run_id, metric)`, `set_verdict(run_id, winner)`.

`SkillRegistry` методы: `load_defaults`, `load_from`, `get`, `index`, `register`.

`DefinitionRegistry` методы: `load_defaults`, `load_from`, `get`, `names`.

`RewindStore` методы: `snapshot`, `rewind(index)`, `list`, `len`, `is_empty`.

`Hooks` методы: `load_defaults`, `fire(event, tool)`.

`CommandRegistry` методы: `load_defaults`, `load_from`, `get`, `names`; `Command::expand(args)`.

## Data [coverage: medium -- 4 источника]

- **История диалога** — `Vec<Message>` в `run_agent` ([agent_loop.rs:130](../../crates/runtime/src/agent_loop.rs)). Не персистируется в крейте runtime; дублируется в `Storage` через `insert_message`.
- **Субагенты** — `Arc<Mutex<HashMap<Id, Arc<SubAgentHandle>>>>` в `SubagentManager` ([subagent.rs:52](../../crates/runtime/src/subagent.rs)). In-memory.
- **Снапшоты rewind** — `Vec<SessionSnapshot>` в `RewindStore` ([rewind.rs:21](../../crates/runtime/src/rewind.rs)). In-memory, файловая персистентность — следующая итерация.
- **Pending-реестры** — `Arc<Mutex<HashMap<String, oneshot::Sender<...>>>` для разрешений и ответов ([pending.rs:15](../../crates/runtime/src/pending.rs), [pending.rs:60](../../crates/runtime/src/pending.rs)).
- **A/B-статы** — `Arc<tokio::sync::Mutex<ModelStatsRegistry>>` в `AbRunner` ([ab.rs:45](../../crates/runtime/src/ab.rs)). In-memory.
- **Скиллы/определения/команды** — `Vec<Skill>`/`Vec<AgentDefinition>`/`Vec<Command>`, загружаются из ФС при старте.
- **БД (через Storage)** — `agents` (статус, токены, parent_id), `messages`. Runtime пишет через `upsert_agent`/`insert_message`.

## Key Decisions [coverage: medium -- 4 источника]

- **MAX_TURNS=30** — защита от бесконечных циклов ([agent_loop.rs:58](../../crates/runtime/src/agent_loop.rs)). Превышение → `EventKind::Error` + `break`.
- **Компактификация без LLM** (FR-070) — эвристическая: первые 20% + последние 40%, середина заменяется user-маркером ([compact.rs:32-63](../../crates/runtime/src/compact.rs)). LLM-суммаризация — Фаза 8. `COMPACT_THRESHOLD=60_000` токенов.
- **A/B без синтетических метрик** (FR-053) — `start` создаёт прогон в статусе `pending_manual` и НЕ пишет в stats. Единственная точка записи — `record_real_result` ([ab.rs:60-87](../../crates/runtime/src/ab.rs)). Комментарий в коде: «отравляет роутер».
- **Сужение инструментов субагента** (FR-015) — `allowed_tools: Option<Vec<String>>`, `Registry::filter(keep)` отсекает неразрешённые ([agent_loop.rs:83-86](../../crates/runtime/src/agent_loop.rs)).
- **MCP на собственном транспорте** — без внешней библиотеки, «дерево зависимостей лёгким» ([mcp.rs:5](../../crates/runtime/src/mcp.rs)). JSON-RPC 2.0 по stdio.
- **Thinking не в историю** — `StreamChunk::ThinkingDelta` эмитится в event-канал, но НЕ сохраняется в `ContentBlock` ([agent_loop.rs:215-220](../../crates/runtime/src/agent_loop.rs)). Комментарий: «ContentBlock::Thinking для multi-turn roundtrip — future».
- **Последовательные tool calls** в Фазе 1; параллельные — Фаза 2 ([agent_loop.rs:258](../../crates/runtime/src/agent_loop.rs)).
- **Финализация статуса на любом выходе** (C11) — async-блок + проверка `cancel.is_cancelled()`/`loop_result.is_err()` после ([agent_loop.rs:149-373](../../crates/runtime/src/agent_loop.rs)).
- **Срез по символам, не байтам** (C4) — `truncate_chars` через `char_indices`, `&s[..n]` паникует на UTF-8 ([truncate.rs:12-15](../../crates/runtime/src/truncate.rs)).
- **Классификатор без LLM** в Фазе 7 — эвристики (`/tell`, `/new`, `/steer`, `@`), fallback `Route::Main` ([classifier.rs:64-65](../../crates/runtime/src/classifier.rs)). LLM-fallback — Фаза 8.
- **Толерантный парсер скиллов** (D1) — обязательны только `name` и `description`, неизвестные поля frontmatter игнорируются с warning ([skills.rs:5-6](../../crates/runtime/src/skills.rs)).
- **Совместимость с `~/.claude/agents`** — `DefinitionRegistry` грузит из `~/.claude/agents` и `~/.vpsagent/agents` ([definition.rs:111-116](../../crates/runtime/src/definition.rs)).
- **Критик fork=true** — видит контекст автора ([critic.rs:36](../../crates/runtime/src/critic.rs)).

## Gotchas [coverage: high -- 6 источников]

- **`Main_id()` — заглушка `Uuid::nil()`** ([classifier.rs:71-75](../../crates/runtime/src/classifier.rs)). `/steer` направляет на nil-ID; реальная маршрутизация — в `SessionManager`.
- **`find_agent_by_name` всегда `None`** ([classifier.rs:83-88](../../crates/runtime/src/classifier.rs)). `@упоминание` по имени не работает в Фазе 7 — только `/tell <id>`.
- **`tools/call` в `serve_mcp` — заглушка** ([mcp_server.rs:65-78](../../crates/runtime/src/mcp_server.rs)). Возвращает `«MCP-вызов '{name}' обработан»`, не исполняет реально. `EXPOSED_TOOLS` перечислены, но не реализованы.
- **`run_review` не собирает вывод** ([critic.rs:77-81](../../crates/runtime/src/critic.rs)). Возвращает `«критик запущен (id ...); отчёт будет доступен в Фазе 5»`. `has_issues=false` всегда.
- **`Hooks::fire` — fire-and-forget** ([hooks.rs:75-81](../../crates/runtime/src/hooks.rs)). `tokio::spawn` без ожидания, результат игнорируется. Модификация аргументов не реализована.
- **`AbRunner::start` не спавнит субагентов** ([ab.rs:57-74](../../crates/runtime/src/ab.rs)). Только создаёт `AbRun` в `pending_manual`. Параллельный спавн по worktree — «отдельная итерация».
- **`AbRunner::set_verdict` — no-op** ([ab.rs:90-93](../../crates/runtime/src/ab.rs)). Только лог, не сохраняет.
- **Оценка токенов грубая** — 4 символа на токен, без учёта изображений корректно ([compact.rs:10-21](../../crates/runtime/src/compact.rs)). `Image`: `data_base64.len() / 4`.
- **`Permissions::default` — `AcceptEdits`** ([permissions.rs:29-38](../../crates/runtime/src/permissions.rs)). Комментарий: «в Фазе 1 для скелета — разрешаем» shell. Deny-лист пуст.
- **`Risk::Unknown` → `Ask`** в `AcceptEdits`/`Default` ([permissions.rs:62-73](../../crates/runtime/src/permissions.rs)). Любой неизвестный инструмент потребует подтверждения.
- **`McpClient::call` id нестабилен** — `format!("mcp-{}", self.name.len())` ([mcp.rs:77](../../crates/runtime/src/mcp.rs)). При одинаковой длине имени сервера — коллизия. Простой id, не thread-safe (мутабельный `&mut self`).
- **Steering — только drain inbox** ([agent_loop.rs:359-369](../../crates/runtime/src/agent_loop.rs)). `try_recv` в конце витка, не прерывает текущий стрим. Полный steering — Фаза 7.
- **`RewindStore` — in-memory** ([rewind.rs:19-22](../../crates/runtime/src/rewind.rs)). При перезапуске сессии снапшоты теряются. `rewind(index)` возвращает снапшот, но не восстанавливает состояние.
- **`compact` может ломать парность tool_use/tool_result** — режет по границам сообщений, но маркер вставляется как `User` между head и tail ([compact.rs:44-61](../../crates/runtime/src/compact.rs)). Если head/tail попадают на `Tool` без пары — провайдер может ругаться.
- **`todo_state` в `ToolContext`** — `TodoState::default()` ([agent_loop.rs:99](../../crates/runtime/src/agent_loop.rs)). Не разделяется между витками? На самом деле создаётся один раз на цикл и живёт в `ctx`.

## Sources [coverage: high -- 20 источников]

- [Cargo.toml](../../crates/runtime/Cargo.toml)
- [lib.rs](../../crates/runtime/src/lib.rs)
- [agent_loop.rs](../../crates/runtime/src/agent_loop.rs)
- [subagent.rs](../../crates/runtime/src/subagent.rs)
- [ab.rs](../../crates/runtime/src/ab.rs)
- [classifier.rs](../../crates/runtime/src/classifier.rs)
- [compact.rs](../../crates/runtime/src/compact.rs)
- [skills.rs](../../crates/runtime/src/skills.rs)
- [permissions.rs](../../crates/runtime/src/permissions.rs)
- [pending.rs](../../crates/runtime/src/pending.rs)
- [mcp.rs](../../crates/runtime/src/mcp.rs)
- [mcp_server.rs](../../crates/runtime/src/mcp_server.rs)
- [definition.rs](../../crates/runtime/src/definition.rs)
- [critic.rs](../../crates/runtime/src/critic.rs)
- [rewind.rs](../../crates/runtime/src/rewind.rs)
- [hooks.rs](../../crates/runtime/src/hooks.rs)
- [commands.rs](../../crates/runtime/src/commands.rs)
- [context.rs](../../crates/runtime/src/context.rs)
- [memory.rs](../../crates/runtime/src/memory.rs)
- [truncate.rs](../../crates/runtime/src/truncate.rs)