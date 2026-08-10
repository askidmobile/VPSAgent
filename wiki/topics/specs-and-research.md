# Спецификации и исследования (specs-and-research)

## Purpose [coverage: high -- 6 sources]

Топик объединяет проектную документацию VPSAgent: бриф, спецификации, планы
реализации, архитектурное исследование codex-rs и инструкции по сборке musl.
Это «исходник правды» для всех остальных топиков wiki — здесь зафиксированы
16 архитектурных решений, 6 пользовательских сценариев, FR-001..FR-077, реестр
из 14 инструментов, дорожная карта из 8 фаз и референсные паттерны из codex-rs.

Вся кодовая база построена по этим документам. Каждый крейт/модуль трассируется
до конкретного FR-xxx. План `docs/plans/2026-08-03-vpsagent.md` — единственный
утверждённый план проекта; спека `docs/specs/2026-08-03-vpsagent.md` —
единственный утверждённый master-spec.

Зависимости: на эти документы ссылаются все реализации крейтов, README,
ретроспективы. Документы не зависят от кода (писались до кода), но планы
обновляются ретроспективами по мере реализации.

## Architecture [coverage: high -- 5 sources]

Структура документации:

```
VPSAgent/
├── BRIEF.md                                    # бриф: 16 решений, 8 фаз, риски
├── docs/
│   ├── build-musl-yttri-win.md                 # сборка musl на WSL yttri-win
│   ├── specs/
│   │   ├── 2026-08-03-vpsagent.md              # master spec: проблема, 6 сценариев, FR-001..077
│   │   └── 2026-08-03-daemon-self-daemonize.md # spec: само-демонизация daemon
│   ├── plans/
│   │   ├── 2026-08-03-vpsagent.md              # master plan: workspace, слои 1-9, фазы
│   │   └── 2026-08-03-daemon-self-daemonize.md # plan: daemonize (setsid), stop/status CLI
│   └── research/
│       └── codex-rs-architecture.md            # выжимка архитектуры codex-rs
└── research/
    └── codex/                                  # shallow clone openai/codex (Apache-2.0)
        └── README.md                           # оригинальный README Codex CLI
```

Поток документов:
1. `BRIEF.md` (discovery-опрос) → 16 решений
2. `docs/specs/2026-08-03-vpsagent.md` формализует бриф → FR-001..FR-077
3. `docs/plans/2026-08-03-vpsagent.md` превращает спеку в слои/фазы
4. `docs/research/codex-rs-architecture.md` валидирует выборы против codex-rs
5. `docs/specs/2026-08-03-daemon-self-daemonize.md` + план — дочерняя спека
   на конкретную подсистему
6. `docs/build-musl-yttri-win.md` — операционная инструкция сборки релиза

## Talks To [coverage: medium -- 3 sources]

Документы не имеют runtime-зависимостей (статичные markdown). Связи —
ссылочные:

- `BRIEF.md` → источник для `docs/specs/2026-08-03-vpsagent.md` (явная ссылка
  в заголовке спеки: «Источник: BRIEF.md»)
- `docs/specs/2026-08-03-vpsagent.md` → `docs/plans/2026-08-03-vpsagent.md`
  (план ссылается на спеку в шапке: `Спецификация: docs/specs/...`)
- `docs/specs/2026-08-03-daemon-self-daemonize.md` →
  `docs/plans/2026-08-03-daemon-self-daemonize.md` (план ссылается на спеку)
- `docs/research/codex-rs-architecture.md` → `research/codex/README.md`
  (выжимка построена по shallow clone репозитория)
- `docs/build-musl-yttri-win.md` → `scripts/build-musl.sh`, `scripts/install.sh`,
  `vpsagent upgrade` (операционные ссылки на код)
- Спека daemonize ссылается на конкретные файлы кода: `crates/daemon/src/lib.rs:run`,
  `crates/vpsagent/src/main.rs:250-293` (ensure_daemon), `crates/daemon/src/lock.rs`,
  `crates/core/src/protocol.rs:21`, `crates/core/src/types.rs:128`,
  `crates/daemon/src/server.rs:159`, `crates/core/src/config.rs:60`,
  `crates/daemon/src/session_manager.rs:376` (shutdown_all)

## API Surface [coverage: high -- 3 sources]

Документы определяют API-контракты (не Rust-API, а требования):

### FR-требования (master spec, P0 = фазы 1-3, P1 = фазы 4-7, P2 = фаза 8)

- FR-001..FR-005 — архитектура/персистентность (демон, TUI, singleton, JSON-RPC, SQLite)
- FR-010..FR-019 — агентный рантайм (главный агент, инструменты, права, slash, субагенты,
  headless, todo, memory, web)
- FR-020..FR-024 — провайдеры (OpenAI-compat, Anthropic, endpoints, фоновые shell, harness)
- FR-027 — harness-цикл (параллельные tool calls, пайплайн прав, ретраи, отмена, truncation,
  steering)
- FR-030..FR-033 — TUI (диалог, deck, фокус, неблокирующий ввод)
- FR-040..FR-043 — скиллы и кастомные slash-команды
- FR-050..FR-061 — киллер-фичи (роутер, самогенерация, фабрика, A/B, мультипоток, MCP,
  план-режим, hooks, критики)
- FR-070..FR-077 — полировка (компактификация, rewind, multi-client, релизы, очередь,
  мультимедиа, плагины, output styles)

### Реестр инструментов (FR-024, master spec)

14 инструментов: `read`, `write`, `edit`, `multi_edit`, `ls`, `glob`, `grep`,
`shell`, `shell_bg`/`shell_output`/`shell_kill`, `web_fetch`/`web_search`,
`todo`, `task`, `task_list`/`task_output`/`task_stop`, `ask_user`,
`send_message`, `create_skill`, `ab_run`, `mcp__<server>__<tool>`.
Main-агенту доступны все; Sub — суженное подмножество по определению.

### JSON-RPC методы (plan, daemon ↔ client)

`daemon.status`, `daemon.restart`, `session.create`, `session.list`,
`session.attach`, `session.detach`, `message.send`, `agent.list`,
`agent.interrupt`, `skill.list`, `skill.invoke`, `ab.start`, `ab.verdict`,
`router.rules.get`, `router.rules.set`.

### Дополнительные решения (master spec §11, 2026-08-03)

- D1: SKILL.md — толерантное чтение, строгая запись
- D2: Классификатор мультипотока — эвристики + LLM-fallback
- D3: Rewind — git-интеграция + fallback в `~/.vpsagent/snapshots`
- D4: Обновление демона — graceful restart с resume (exec нового бинаря)
- D5: Тестовые задачи фабрики — генерация + одобрение

### Daemonize spec — FR-001..FR-008 (P0), FR-010..FR-012 (P1), FR-020..FR-021 (P2)

`vpsagent daemon` (отсединение), `vpsagent daemon stop` (DaemonStop),
`vpsagent daemon status` (DaemonStatus), флаги `--foreground`/`--daemonize`/`--log-file`.

## Data [coverage: medium -- 2 sources]

Документы сами не владеют данными, но описывают схему:

### Концептуальная модель данных (master spec §7)

Сущности: `Session`, `Agent`, `Message`, `AgentDefinition`, `Skill`,
`ModelEndpoint`, `RouteRule`, `ABRun`/`ABResult`, `PermissionRule`.

### SQLite-схема (plan, `crates/storage/src/schema.rs`)

`sessions`, `agents`, `messages`, `events` (INDEX session_id+seq для replay),
`agent_definitions`, `skills`, `model_endpoints`, `route_rules`, `ab_runs`,
`ab_results`, `permission_rules`.

### Daemonize spec — поля конфига

`Paths.log_file: PathBuf` — НОВОЕ поле (default `data_dir.join("daemon.log")`),
`#[serde(default)]` для обратной совместимости. `Request::DaemonStop` — новый
вариант enum. Миграция БД не нужна.

### Статусы из ретроспективы

- master plan: статус «Реализовано (с фазой стабилизации после код-ревью)»
- daemonize plan: статус «Реализовано (ретроспектива 2026-08-04)»
- master spec §12: критерии успеха — 6 из 7 отмечены `[x]`, RSS-сравнение с
  Claude Code — `[ ]` (замер на живом VPS)

## Key Decisions [coverage: high -- 6 sources]

### 16 решений брифа (BRIEF.md §2)

1. Язык: Rust + tokio (Ratatui для TUI)
2. Персистентность: headless-демон + thin TUI-клиент, attach/detach
3. Провайдеры: свой роутер + OpenAI-compatible + Anthropic; OmniRoute как endpoint
4. Скиллы: совместимые SKILL.md (Claude Code) + executable-расширения
5. Субагенты: tokio-таски в демоне, изолированный контекст
6. Мультипоток: классификатор-роутер сообщений
7. UI: deck-обзор + фокус-режим
8. A/B: встроенный /ab-раннер, метрики → статистика роутера
9. Хранение: SQLite в демоне
10. MCP: клиент (stdio + HTTP) + серверный режим
11. Протокол: JSON-RPC поверх Unix-сокета, SSH-туннель удалённо
12. MVP: скелет end-to-end, фичи фазами
13. (default) Права: default/acceptEdits/plan/bypassPermissions + allow/deny
14. (default) Субагенты: markdown + frontmatter (совместимо с `~/.claude/agents`)
15. (default) Название: `vpsagent`
16. (default) Лицензия: приватная → MIT/Apache-2.0; musl static binary

### Почему Rust, не Node (master spec §1)

Codex CLI / Claude Code на Node.js/TS: тяжёлый рантайм (сотни МБ), медленный
старт, npm-зависимость. VPSAgent — Rust: десятки МБ, один бинарь, серверный
сценарий (переживание SSH). Полный контроль над архитектурой.

### Почему daemon-first (BRIEF, daemonize spec)

Модель tmux/Zellij: агент живёт на VPS, пользователь подключается по SSH,
отключается — агенты продолжают работать. Демон сам формирует среду через
`setsid`, без внешних обёрток (`setsid`, `tmux`, `systemd`).

### Почему один процесс + setsid, не double-fork (daemonize plan)

Классический double-fork избыточен для tokio: слушающие сокеты не открываются
до fork, `setsid()` достаточен для отрыва от tty и переживания SIGHUP.
`ensure_daemon` уже использует ровно этот паттерн (`pre_exec(setsid)` +
`Stdio::null()`) — план следует проверенному паттерну проекта.

### Почему SQLite, не JSONL+zstd (research §6)

Codex-rs использует JSONL+zstd с reconstruction. VPSAgent выбрал SQLite для
структурированных запросов (сессии, статистика, A/B). Заимствуется только
zstd-архивация старых сессий (P2) и reconstruction-подход (состояние = редукция
событий — `events` в SQLite это дают).

### Почему паттерны codex-rs, не архитектурная масса (research §13)

codex-rs — ~100 крейтов, сотни KLOC. VPSAgent MVP — 9 крейтов. Заимствуются
паттерны и отдельные файлы (с NOTICE по Apache-2.0), не масштаб. Фазовая
дисциплина против «переусложнить по образцу».

### Референсы (BRIEF)

Codex CLI, Claude Code, Hermes (самогенерация скиллов), dot-agent-deck (обзор
агентов). Warp — AGPL-3.0, читать можно, код заимствовать нельзя (UX-референс
deck-обзора, отложен).

## Gotchas [coverage: medium -- 4 sources]

### Риски (BRIEF §6)

- Масштаб в одиночку — смягчается фазовой стратегией: работающий скелет с 1-й недели
- Совместимость SKILL.md — формат неформализован, нужен толерантный парсер (D1)
- Классификатор мультипотока — риск неверной маршрутизации; явные команды
  (`/tell`, `/new`, `/steer`) как fallback
- Ratatui-сложность — deck-UI со сплитами и фокусом потребует Component-паттерна
  (как ratatui-templates)

### Что НЕ заимствуется из codex-rs (research §12)

OpenAI-специфика: realtime audio (`realtime_conversation*`), connectors,
cloud-tasks, ChatGPT login, `guardian`, `code_mode`/v8, attestation,
OTel/analytics (достаточно `tracing`), Responses-API wire-форматы
(VPSAgent делает OpenAI-compatible + Anthropic напрямую).

### Незакрытые критерии успеха (master spec §12)

- `[ ]` Потребление памяти в 5+ раз ниже Claude Code — бинарь 7.5 МБ (цель по
  размеру достигнута), точный замер RSS — на живом сравнении
- `[ ]` План-режим — следующая итерация (отмечено в §12)
- A/B — каркас `AbRunner` + stats реализован, реальный параллельный прогон —
  следующая итерация
- End-to-end прогоны сценариев — на живом LLM (архитектура готова)

### Daemonize — платформенные ограничения (spec FR-008)

`setsid(2)`, `fork(2)`, `daemon(3)` — Unix-only. На Windows/macOS при
разработке `vpsagent daemon` запускается в foreground с предупреждением в лог.
Сборка не ломается (`#[cfg(unix)]`).

### Musl-сборка — macOS arm64 кросс-сборка затруднена (build-musl)

`rusqlite/bundled` компилирует SQLite из исходников и требует C-кросс-тулчейн
под target. На macOS arm64 кросс-сборка `x86_64-unknown-linux-musl` сложна.
Решение: WSL на yttri-win даёт нативный Linux-тулчейн с `musl-tools`.

### Codex-rs fork-mode субагентов (research §9)

Их модель «агент = thread» тяжелее нашей (tokio-task), но fork-режим
(субагент с копией контекста родителя vs чистый контекст) — отличная идея.
Действие: добавить опцию `fork: bool` в `AgentDefinition` (фаза 2).

### Tool_search / dynamic_tool (research §5, §11)

Динамическое открытие инструментов (модель ищет инструменты по описанию,
снижает размер контекста при множестве MCP-инструментов). В backlog (P2+), не
в MVP.

## Sources [coverage: high -- 8 sources]

- [BRIEF.md](../../BRIEF.md) — бриф проекта, 16 решений, 8 фаз, риски, референсы
- [docs/specs/2026-08-03-vpsagent.md](../../docs/specs/2026-08-03-vpsagent.md) — master spec: проблема, 6 сценариев, FR-001..FR-077, реестр инструментов, модель данных, 8 фаз
- [docs/specs/2026-08-03-daemon-self-daemonize.md](../../docs/specs/2026-08-03-daemon-self-daemonize.md) — spec само-демонизации daemon (FR-001..FR-021)
- [docs/plans/2026-08-03-vpsagent.md](../../docs/plans/2026-08-03-vpsagent.md) — master plan: workspace-структура, 9 слоёв, JSON-RPC API, SQLite-схема, фазы
- [docs/plans/2026-08-03-daemon-self-daemonize.md](../../docs/plans/2026-08-03-daemon-self-daemonize.md) — plan daemonize: setsid-модель, DaemonStop, stop/status CLI
- [docs/research/codex-rs-architecture.md](../../docs/research/codex-rs-architecture.md) — выжимка codex-rs: 13 разделов, что заимствуем / не берём
- [docs/build-musl-yttri-win.md](../../docs/build-musl-yttri-win.md) — сборка musl на WSL yttri-win, публикация релизов, install/upgrade
- [research/codex/README.md](../../research/codex/README.md) — оригинальный README openai/codex (Apache-2.0), источник shallow clone