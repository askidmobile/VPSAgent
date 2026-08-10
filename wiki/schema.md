# VPSAgent Wiki — Schema

Last updated: 2026-08-06

## Topics

- `vpsagent-cli` — единый бинарь CLI (clap subcommands: daemon/run/attach/mcp-serve/init/upgrade/provider)
- `core` — общие типы, JSON-RPC протокол, конфигурация (Config, Request/Response/EventKind, Message/Session)
- `daemon` — headless-демон (singleton-lock, RPC-сервер, SessionManager, EventBus, daemonize)
- `runtime` — агентный harness (agent_loop, subagents, skills, A/B, classifier, compact, MCP, permissions, tools)
- `tools` — инструменты агента (fs/shell/search/apply_patch/todo/web/task/ask_user/send_message/create_skill)
- `providers` — LLM-провайдеры (OpenAI-compat/Responses/Anthropic/Mock, Router, ModelStats)
- `storage` — SQLite (tokio-rusqlite, schema sessions/agents/messages/events, repos, migrations)
- `tui` — Ratatui TUI (deck-обзор, фокус-стрим, ввод, статус-бар, init-мастер, provider-менеджер)
- `tests` — интеграционные тесты (storage, daemon_rpc, runtime, skills, phase8)
- `specs-and-research` — документация (BRIEF, specs, plans, codex-rs research, musl-build)

## Concepts

- `daemon-first-architecture` — daemon переживает SSH-обрыв, fork-before-runtime, singleton-lock
- `json-rpc-event-protocol` — Request/Response/EventKind разделение, server-push, replay+live по seq
- `codex-rs-borrowing` — заимствованные паттерны (apply_patch, steering, fork-mode, SKILL.md, output_spill)

## Evolution Log

- 2026-08-06: Initial schema generated from 10 topics, 3 concepts (первая компиляция wiki, codebase mode)