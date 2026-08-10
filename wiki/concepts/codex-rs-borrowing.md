---
concept: Заимствования из codex-rs
last_compiled: 2026-08-06
topics_connected: [specs-and-research, runtime, tools, daemon, tui]
status: active
---

# Заимствования из codex-rs

## Pattern

codex-rs (OpenAI Codex CLI, Rust, ~100 крейтов) — боевой референс. Архитектура 1-в-1 совпала с выбранной: клиент-сервер по JSON-RPC, thin TUI, Op/EventMsg разделение. VPSAgent заимствует паттерны и отдельные файлы (с NOTICE), а не архитектурную массу — MVP 9 крейтов vs ~100. Заимствования зафиксированы в `docs/research/codex-rs-architecture.md` и явно разнесены: «берём» vs «не берём» (OpenAI-специфика: realtime audio, connectors, cloud-tasks, ChatGPT login, guardian, Responses-API wire-форматы).

## Instances

- **2026-08-03** в [../topics/specs-and-research]: `Op`/`EventMsg` разделение → наш Request/EventKind; JSON-RPC daemon + UDS + stdio-мост; steering через input_queue между витками (FR-027); CancellationToken + child tokens; `apply_patch`-формат правок (устойчивее к ошибкам модели); `output_spill` (вывод→файл) → наш `truncate.rs`; SKILL.md loader+injection (D1 подтверждён); fork-режим субагентов (`SpawnAgentForkMode`, копия контекста родителя); rollout JSONL+zstd + reconstruction для rewind; `markdown_stream` инкрементальный парсер.
- **2026-08-03** в [../topics/runtime]: SubagentManager fork-режим (`fork: bool` в AgentDefinition, initial_history копия); steering через inbox между витками; RewindStore снапшоты (ThreadRolledBack + reconstruction); hooks (PreTool/PostTool); compact (run_pre_sampling_compact); MAX_TURNS лимит витков с эскалацией.
- **2026-08-03** в [../topics/tools]: `apply_patch.rs` — patch-формат вместо точной замены строк; `truncate.rs` — усечение больших выводов с меткой (output_spill); `ask_user` = `request_user_input`; `task` = InterAgentCommunication/spawn.
- **2026-08-03** в [../topics/daemon]: JSON-RPC 2.0 over Unix-socket (app-server-protocol/rpc.rs); stdio-to-uds мост (аналог SSH-туннеля); daemon management.
- **2026-08-03** в [../topics/tui]: ratatui + crossterm event-stream; markdown streaming (инкрементный парсинг неполного markdown — «наша боль»); deck-обзор (карточки агентов как LiveAgent).

## What This Means

Референсы экономят месяцы проектирования — вместо «изобрести с нуля» берём проверенные решения. Но есть риск «переусложнить по образцу»: codex-rs — продукт команды с сотнями KLOC, наш MVP — 9 крейтов. Фазовая дисциплина (скелет end-to-end, фичи фазами) смягчает: заимствуем паттерн сейчас, массу — когда понадобится. Ключевое отличие: мы делаем OpenAI-compatible + Anthropic (не Responses-API), daemon-first (не stdio-first), single-user. AGPL-референсы (warp) — только UX, код не заимствуем.

## Sources
- [../topics/specs-and-research]
- [../topics/runtime]
- [../topics/tools]
- [../topics/daemon]
- [../topics/tui]