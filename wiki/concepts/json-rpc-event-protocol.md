---
concept: JSON-RPC запросы/события
last_compiled: 2026-08-06
topics_connected: [core, daemon, runtime, tui, vpsagent-cli]
status: active
---

# JSON-RPC запросы/события

## Pattern

Протокол клиент↔демон — JSON-RPC 2.0 поверх Unix-сокета (права 0600), с чётким разделением: команды (Request, с id) → ответы (Response, тот же id); server-push — notifications (без id) для стриминга событий. Это разделение «команды ядру / события наружу» заимствовано из codex-rs (Op / EventMsg) и подтверждено как правильный паттерн. События имеют монотонный seq в рамках сессии (уникальный индекс H25), что даёт инкрементальный replay + live-подписку без потерь и дубликатов.

## Instances

- **2026-08-03** в [../topics/core]: `protocol.rs` — `Request` (15+ вариантов: DaemonStatus/SessionCreate/List/Attach/Detach/MessageSend/AgentSpawn/Interrupt/List/UserInputAnswer/PermissionAnswer/DaemonRestart/Stop), `Response` (DaemonStatus/Session/SessionList/SessionAttach/AgentList/Ok/Error), `EventKind` (TextDelta/ThinkingDelta/ToolCallStart/End/AgentStatusChange/AgentSpawned/Finished/TokenTick/PermissionRequest/UserInputRequest/UserMessage/Error), `JsonRpc` envelope (VERSION 2.0), PROTOCOL_VERSION v1.
- **2026-08-03** в [../topics/daemon]: `server.rs` построчный JSON, request→handle_request→response; `broadcast.rs` — EventBus: subscribe ДО replay (H1), дедупликация по seq; `client.rs` — request (ждёт id), send (fire-and-forget), drain_events, ошибка fire-and-forget сурфейсится как синтетический EventKind::Error.
- **2026-08-03** в [../topics/runtime]: агент шлёт события в event_tx → spawn_forwarder → EventBus.publish (запись в SQLite + форвард подписчикам); ThinkingDelta идёт ПЕРЕД TextDelta, в историю не сохраняется (display-only).
- **2026-08-03** в [../topics/tui]: фон drain_events → mpsc канал → App.apply_event; permission y/n → PermissionAnswer RPC; F1 → one-shot AgentList.
- **2026-08-03** в [../topics/vpsagent-cli]: `run`/`attach`/`daemon status` используют RpcClient.request/drain_events; headless стримит TextDelta/ThinkingDelta/ToolCall.

## What This Means

Разделение команды/события — не косметика, а модель конкурентности. Запросы синхронны (request-response по id), события асинхронны (pub/sub). Это позволяет нескольким клиентам на одну сессию, инкрементальный re-attach (last_seq), rewind (события = журнал). Seq-уникальность (H25) критична при параллельных коннекциях (mcp-serve открывает вторую). Компромисс: fire-and-forget `send` не возвращает ошибку синхронно — пришлось добавлять сурфейсинг через drain_events как синтетический Error, иначе ошибки демона молча терялись в буфере.

## Sources
- [../topics/core]
- [../topics/daemon]
- [../topics/runtime]
- [../topics/tui]
- [../topics/vpsagent-cli]