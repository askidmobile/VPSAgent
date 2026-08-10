---
concept: Daemon-first архитектура
last_compiled: 2026-08-06
topics_connected: [vpsagent-cli, daemon, core, storage, tui]
status: active
---

# Daemon-first архитектура

## Pattern

Headless-демон держит агентов, сессии и LLM-стримы независимо от клиентов. Thin TUI-клиент подключается по Unix-сокету (attach/detach). Отключение SSH не убивает демона — агенты продолжают работу (модель tmux/Zellij). Это ключевое архитектурное решение проекта (BRIEF решение №2), отличающее VPSAgent от Codex CLI / Claude Code, где процесс умирает при разрыве SSH.

Паттерн пронизывает весь стек: бинарь делает fork + setsid ДО создания tokio-runtime (иначе child наследует epoll fd и падает «failed to wake I/O driver»); singleton-lock через атомарный hard-link pidfile (kill-0 liveness check) гарантирует одного демона; SQLite в демоне хранит сессии/события для resume; TUI — тонкий клиент, только рендерит события.

## Instances

- **2026-08-03** в [../topics/vpsagent-cli]: `run_daemon_sync` делает daemonize (fork+setsid) ВНЕ tokio runtime; restart тоже вне runtime (`daemon_restart_sync`). Auto-daemonize через `spawn_detached_daemon` (stdin→null триггерит auto-detect).
- **2026-08-03** в [../topics/daemon]: `daemonize.rs` — fork + setsid + SIGHUP-ign (FR-011) + stdio→log 0600; `lock.rs` — atomic hard-link pidfile, kill-0 liveness, ghost cleanup; `run()` — singleton-lock → Storage → SessionManager → RpcServer, graceful shutdown по SIGINT/SIGTERM/DaemonStop.
- **2026-08-03** в [../topics/core]: `Paths` — socket/db/sessions/log по умолчанию в `~/.vpsagent/`; `Config` иерархия default→home→CWD; secrets.toml 0600 отдельно.
- **2026-08-03** в [../topics/storage]: SQLite (tokio-rusqlite, WAL, foreign_keys) — персистентность сессий/сообщений/событий/агентов для resume после рестарта демона.
- **2026-08-03** в [../topics/tui]: `run()` — connect→SessionCreate→attach→фон drain_events; Ctrl+C/D отключает, агент продолжает работать.

## What This Means

Daemon-first — не просто «процесс в фоне», а контракт: состояние живёт в демоне, клиент эфемерен. Это определяет весь протокол (server-push событий, replay по seq), хранение (события = source of truth, состояние = редукция), управление жизненным циклом (fork-before-runtime, singleton). Любая фича должна учитывать, что клиент может отключиться в любой момент, а демон — пережить это. Компромисс: сложнее отладка (нет inline-вывода), но ради серверного сценария это базовая цена.

## Sources
- [../topics/vpsagent-cli]
- [../topics/daemon]
- [../topics/core]
- [../topics/storage]
- [../topics/tui]