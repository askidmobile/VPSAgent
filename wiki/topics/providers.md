# providers — vpsagent-providers

Crate `vpsagent-providers` — реализация LLM-провайдеров, роутера моделей и A/B-статистики. Фабрика `make_provider` по `EndpointKind` создаёт `Arc<dyn Provider>`, стримящего `StreamChunk` через `futures::Stream`.

## Purpose [coverage: high -- 8 sources]

Crate даёт агенту единый интерфейс к LLM:

- **OpenaiCompat** — OpenAI-compatible chat/completions (OpenAI, OpenRouter, OmniRoute, vLLM, llama.cpp) — FR-020.
- **OpenaiResponses** — нативный OpenAI Responses API (`/v1/responses`) для GPT-5/4.1 — FR-021.
- **Anthropic** — Messages API (`/v1/messages`) с tool_use и extended thinking — FR-022.
- **MockProvider** — тестовый провайдер без сети (последовательность `MockStep`).
- **Router** — правила «профиль задачи → модель» с fallback — FR-050.
- **ModelStatsRegistry** — агрегация A/B-метрик, `pass_rate`, `best_model`, `summary` — FR-054.

Крейт зависит от `vpsagent-core` (`Config`, `EndpointKind`, `Message`, `ContentBlock`, `Role`, `TokenUsage`, `Error`). На crate ссылаются `vpsagent-agent` (агентный цикл вызывает `Provider::stream`) и `vpsagent-tui` (через `make_provider`/`endpoint_for_model`). Команда `/router` в TUI использует `Router::resolve` и `ModelStatsRegistry::summary`.

## Architecture [coverage: high -- 8 sources]

Крейт — `lib`-crate с семью модулями, без feature-flags:

```
crates/providers/
├── Cargo.toml          # workspace deps + async-stream
└── src/
    ├── lib.rs          # Provider trait, ChatRequest, StreamChunk, make_provider, backoff_delay
    ├── openai.rs       # OpenaiCompat: chat/completions SSE + tool-calling + reasoning_content
    ├── openai_responses.rs # OpenaiResponses: /v1/responses SSE + function_call + reasoning summary
    ├── anthropic.rs    # Anthropic: /v1/messages SSE + tool_use + thinking_delta
    ├── mock.rs         # MockProvider: VecDeque<MockStep> для тестов
    ├── router.rs       # Router + RouteRule + TaskProfile (FR-050)
    └── stats.rs        # ModelStatsRegistry + ModelRunMetric + ModelStats (FR-054)
```

Точки входа:

- `make_provider(endpoint, api_key)` ([lib.rs:24](../../crates/providers/src/lib.rs)) — фабрика по `EndpointKind`.
- `Provider::stream(req)` ([lib.rs:103](../../crates/providers/src/lib.rs)) — возвращает `Pin<Box<dyn Stream<Item = Result<StreamChunk>>>>`.
- `Router::resolve(profile)` ([router.rs:69](../../crates/providers/src/router.rs)) — выбор endpoint+model.
- `ModelStatsRegistry::best_model()` ([stats.rs:69](../../crates/providers/src/stats.rs)) — рекомендация.

Каждый провайдер `Clone` (внутри `Arc`-не нужен — клонируется перед `async_stream::try_stream!`). HTTP-клиент — `reqwest::Client` с timeout 300s. SSE-парсинг — `eventsource_stream::Eventsource` поверх `resp.bytes_stream()`.

## Talks To [coverage: medium -- 3 sources]

| Направление | Что | Где |
|---|---|---|
| → `vpsagent-core` | `Config`, `EndpointKind`, `Message`, `ContentBlock`, `Role`, `TokenUsage`, `Error`, `Result` | `use vpsagent_core::...` в каждом модуле |
| → reqwest | HTTP POST/GET, timeout 300s | `send()` в openai/openai_responses/anthropic |
| → eventsource-stream | SSE-парсинг `bytes_stream().eventsource()` | `stream()` во всех реальных провайдерах |
| → async-stream | `try_stream!` макрос для yield-стрима | `stream()` во всех провайдерах |
| → tokio | `time::sleep` для backoff, `sync::Mutex` для MockProvider | backoff в stream(), mock.rs |
| ← `vpsagent-agent` | вызывает `make_provider` + `Provider::stream` в агентном цикле | вне crate |
| ← `vpsagent-tui` | `endpoint_for_model`, `Router`, `ModelStatsRegistry::summary` | вне crate |

Провайдеры НЕ вызывают друг друга. `Router` и `ModelStatsRegistry` работают с `Config` из core, но не с провайдерами напрямую — роутер возвращает `(endpoint_name, model_name)`, а вызывающий код через `config.endpoint_for_model` + `make_provider` создаёт провайдер.

## API Surface [coverage: high -- 8 sources]

### Трейт и типы (lib.rs)

```rust path=null start=null
pub trait Provider: Send + Sync {
    fn name(&self) -> &str;
    fn stream(&self, req: ChatRequest)
        -> std::pin::Pin<Box<dyn Stream<Item = Result<StreamChunk>> + Send>>;
}
```

`ChatRequest` ([lib.rs:67](../../crates/providers/src/lib.rs)):
- `model: String`, `system: String`, `messages: Vec<Message>`, `tools: Vec<Value>` (JSON Schema, OpenAI-формат), `temperature: Option<f32>`.

`StreamChunk` ([lib.rs:78](../../crates/providers/src/lib.rs)):
- `TextDelta(String)` — дельта текста ответа.
- `ThinkingDelta(String)` — reasoning/thinking (Kimi K2 `reasoning_content`, Claude `thinking_delta`, GPT-5 `reasoning_summary_text`, Qwen3 `thinking`, DeepSeek-R1 `reasoning_content`). Display-only, в историю не сохраняется. Идёт **перед** `TextDelta`.
- `ToolCall { id, name, input }` — запуск инструмента.
- `Usage(TokenUsage)` — расход токенов на виток.
- `Done` — конец ответа.

### Фабрика (lib.rs)

- `make_provider(endpoint: &ModelEndpoint, api_key: &str) -> Arc<dyn Provider>` — match по `EndpointKind::OpenaiCompat | OpenaiResponses | Anthropic`.
- `endpoint_for_model(config, model) -> Option<&ModelEndpoint>` — обёртка над `config.endpoint_for_model`.
- `backoff_delay(attempt: u32) -> Duration` — `2^attempt * 100ms + jitter (base % 200)`, attempt capped at 6.

### OpenaiCompat (openai.rs)

- `OpenaiCompat::new(name, base_url, api_key)` → `POST {base_url}/chat/completions` с `stream: true`, `stream_options: { include_usage: true }`.
- `body()` — маппинг `Message` по `Role`: User → `content` массив (text/image_url), Assistant → `content` строка + `tool_calls[]`, Tool → отдельные `role: "tool"` сообщения с `tool_call_id`.
- `list_models()` → `GET {base_url}/models`, возвращает `Vec<String>` (для init-мастера Custom-провайдеров).
- SSE: `[DONE]` или `finish_reason` → слив `tool_acc` (аккумулятор по `index`), emit `ToolCall` + `Done`.

### OpenaiResponses (openai_responses.rs)

- `OpenaiResponses::new(name, base_url, api_key)` → `POST {base_url}/responses` с `stream: true`, `store: false`, `max_output_tokens: 4096`.
- `body()` — `input` массив: User → `{role, content}` (text/input_image), Assistant → `{role, content:[{type:"function_call", id, call_id, name, arguments}]}`, Tool → `{type:"function_call_output", call_id, output}`. `system` → `instructions`. Tools → `{type:"function", name, description, parameters}`.
- SSE: `response.output_text.delta` → `TextDelta`; `response.reasoning_summary_text.delta` / `response.reasoning_text.delta` → `ThinkingDelta`; `response.function_call_arguments.delta` → буфер по `item_id`; `response.output_item.done` с `FunctionCall` → `ToolCall` (полные `arguments` из done, fallback на буфер); `response.completed` → `Usage` + `Done`.

### Anthropic (anthropic.rs)

- `Anthropic::new(name, base_url, api_key)` → `POST {base_url}/v1/messages` с `stream: true`, `max_tokens: 4096`, заголовки `x-api-key`, `anthropic-version: 2023-06-01`.
- `body()` — User → `content` массив (text/image с `source.base64`), Assistant → `content` массив (text/tool_use), Tool → **один** `role: "user"` с массивом `tool_result` (требование Anthropic, `is_error` если блок помечен). Tools → `{name, description, input_schema}`.
- SSE: `message_start` → `usage.input_tokens` (C9); `content_block_delta` → `text_delta`/`input_json_delta` (буфер)/`thinking_delta`/`signature_delta` (парсим, не эмитим); `content_block_start` с `tool_use` → `current_tool_id/name`; `content_block_stop` → emit `ToolCall`; `message_delta` → **кумулятивные** счётчики (присваиваем, не `+=`); `message_stop` → `Done`.

### MockProvider (mock.rs)

- `MockStep::Text(String)` / `Thinking(String)` / `ToolCall { name, input }` / `Done`.
- `MockProvider::new(sequence: Vec<MockStep>)` — общая очередь `Arc<Mutex<VecDeque>>`, `stream()` продолжает с места предыдущего вызова (мульти-виток: tool-call → результат → ответ).
- Хелперы: `text_only(text)`, `thinking_then_text(thinking, text)`, `tool_then_text(tool, input, final_text)`.

### Router (router.rs) — FR-050

- `TaskProfile { keywords: Vec<String>, flags: Vec<String> }` — вход.
- `RouteRule { pattern, endpoint, model, priority, source }` — сериализуемое правило (`source`: "manual" | "auto").
- `RouteRule::matches(profile)` — `pattern` как подстрока в любом `keyword` (case-insensitive).
- `Router { rules, default_endpoint, default_model }`.
- `Router::from_config(config, rules)` — fallback из `config.default_model`.
- `Router::resolve(profile) -> (endpoint, model)` — первое совпадение с максимальным `priority`, иначе fallback.
- `Router::sort()` — `sort_by_key(Reverse(priority))`.

### ModelStatsRegistry (stats.rs) — FR-054

- `ModelRunMetric { model, duration_ms, tokens_input, tokens_output, tests_passed, tests_total }`.
- `ModelStats { runs, total_duration_ms, total_tokens_input/output, tests_passed, tests_total }` — `add()`, `avg_duration_ms()`, `pass_rate()` (0 тестов → 1.0).
- `ModelStatsRegistry { by_model: HashMap<String, ModelStats> }`.
- `record(metric)` — добавляет прогон.
- `best_model() -> Option<String>` — max `pass_rate`, при равенстве — min `avg_duration_ms`.
- `summary() -> String` — для `/router`: `{model}: {passed}/{total} тестов, ср. {avg}мс, {runs} прогонов`.

## Data [coverage: medium -- 3 sources]

Crate **не владеет персистентным состоянием**:

- `ModelStatsRegistry` — in-memory `HashMap`, персистентность в SQLite заявлена на Фазу 5 (A/B-раннер). Сейчас `Default`-пустой реестр при старте.
- `Router` — правила из конфига/`Vec<RouteRule>`, передаются снаружи. `RouteRule` сериализуем (`Serialize`/`Deserialize`) — можно хранить в TOML/JSON.
- `MockProvider` — `Arc<Mutex<VecDeque>>`, живёт в тестовом процессе.
- HTTP-клиенты — stateless `reqwest::Client` (connection pool внутри reqwest).

Таблиц/БД в crate нет.

## Key Decisions [coverage: high -- 8 sources]

1. **Единый `StreamChunk` для всех провайдеров** ([lib.rs:78](../../crates/providers/src/lib.rs)) — агентный цикл не знает, какой backend за провайдером. `ThinkingDelta` — display-only, в историю не сохраняется (рассуждения — не контекст).

2. **C7: ретрай только до первого yield** ([openai.rs:228](../../crates/providers/src/openai.rs), [openai_responses.rs:205](../../crates/providers/src/openai_responses.rs), [anthropic.rs:215](../../crates/providers/src/anthropic.rs)) — после первой отданной `TextDelta`/`ToolCall` ретрай запрещён, иначе дубликат контента и двойной запуск инструмента. SSE-ошибка после yield → `yield Done` без ретрая.

3. **C5: аккумулятор tool_calls по `index`** (OpenaiCompat) — OpenAI шлёт `id`/`name` только в первом чанке вызова, `arguments` дополняется. Без `index` одиночный вызов → slot 0.

4. **C8: буфер аргументов по `item_id`** (OpenaiResponses) — `response.function_call_arguments.delta` копим по `item_id`, но `output_item.done` несёт **полные** `arguments` — берём как есть, буфер — fallback.

5. **C9: кумулятивные счётчики Anthropic** ([anthropic.rs:301](../../crates/providers/src/anthropic.rs)) — `message_delta` шлёт **total**, не дельту. Присваиваем, не `+=` (иначе квадратичный рост). `input_tokens` приходят один раз в `message_start`.

6. **C6: маппинг `ContentBlock` по `Role`** ([lib.rs:59](../../crates/providers/src/lib.rs)) — assistant-текст уходит как `assistant`, не `user`. Иначе контекст искажается, Anthropic → 400. Tool → `role: "tool"` (OpenAI) / `role: "user"` с `tool_result` (Anthropic, **один** user на шаг — требование API).

7. **reasoning_content alias `thinking`** ([openai.rs:375](../../crates/providers/src/openai.rs)) — `#[serde(default, alias = "thinking")]` покрывает Kimi K2/DeepSeek-R1 (`reasoning_content`) и Qwen3 (`thinking`). Без этого reasoning-чанки молча теряются — симптом «привет → агент завершил, но ответа нет».

8. **ThinkingDelta поднимает `yielded_any`** ([openai.rs:293](../../crates/providers/src/openai.rs), [openai_responses.rs:249](../../crates/providers/src/openai_responses.rs), [anthropic.rs:272](../../crates/providers/src/anthropic.rs)) — reasoning идёт перед content. Без флага ретрай-логика C7 перезапустила бы запрос и продублировала reasoning.

9. **FR-050: роутер — pattern matching по подстроке** ([router.rs:34](../../crates/providers/src/router.rs)) — простой `contains` по `keywords`, не regex. Приоритет — больше = раньше. Fallback — `config.default_model`. OmniRoute подключается как обычный OpenAI-compatible endpoint.

10. **FR-054: pass_rate при 0 тестов = 1.0** ([stats.rs:47](../../crates/providers/src/stats.rs)) — нет тестов → условно успешна. `best_model` при равенстве pass_rate выбирает меньшее `avg_duration_ms`.

11. **`backoff_delay`** ([lib.rs:110](../../crates/providers/src/lib.rs)) — `2^attempt * 100ms + (base % 200)` jitter, attempt capped at 6. Экспонента, не линейно. `MAX_ATTEMPTS = 4` во всех провайдерах.

## Gotchas [coverage: high -- 8 sources]

- **`max_output_tokens: 4096` хардкод** в OpenaiResponses ([openai_responses.rs:131](../../crates/providers/src/openai_responses.rs)) и `max_tokens: 4096` в Anthropic ([anthropic.rs:152](../../crates/providers/src/anthropic.rs)) — TODO: вынести в конфиг endpoint'а. Для длинных ответов GPT-5/Claude может обрезать.

- **`store: false` в Responses API** ([openai_responses.rs:128](../../crates/providers/src/openai_responses.rs)) — OpenAI не сохраняет response на стороне API. Если нужен server-side state — убрать.

- **SSE-ошибка после yield → тихий `Done`** — стрим завершается без ретрая, но агент не видит ошибку. Логируется `tracing::warn!`. Если ответ обрывается на полуслове — проверить логи на «SSE ошибка ... после yield».

- **Битые SSE-чанки пропускаются** (`serde_json::from_str` → `warn + continue`) во всех провайдерах. Несколько битых подряд → стрим может завершиться без `Done` (OpenaiCompat эмитит `Done` в конце loop, OpenaiResponses/Anthropic — только по `response.completed`/`message_stop`).

- **`anthropic-version: 2023-06-01`** хардкод ([anthropic.rs:44](../../crates/providers/src/anthropic.rs)) — при обновлении API Anthropic потребуется правка.

- **`signature_delta` парсится, но не эмитится** ([anthropic.rs:277](../../crates/providers/src/anthropic.rs)) — нужен для multi-turn roundtrip extended thinking (future). Пока thinking не roundtrip'ится обратно.

- **`list_models` timeout 5s** ([openai.rs:172](../../crates/providers/src/openai.rs)) — медленный endpoint может не успеть. Только для init-мастера, не в основном цикле.

- **`reqwest::Client::builder().expect("reqwest client")`** — panic при создании клиента (маловероятно, но без `expect` не собрать). Только в `new()`.

- **`backoff_delay` jitter `base % 200`** — детерминированный «джиттер» (не random). Не предотвращает thundering herd при параллельных ретраях.

- **`Router::resolve` не использует `flags`** ([router.rs:69](../../crates/providers/src/router.rs)) — `TaskProfile.flags` есть, но матчинг только по `keywords`. TODO: добавить flag-матчинг.

- **`ModelStatsRegistry` in-memory** — данные теряются при рестарте. Фаза 5 — SQLite.

- **`MockProvider` — общая очередь** ([mock.rs:33](../../crates/providers/src/mock.rs)) — `stream()` мутирует `VecDeque`. Параллельные вызовы `stream()` в тестах будут races. Для мульти-витоков — фича, для параллельных тестов — осторожно.

- **`_ensure_error_variant`** ([lib.rs:115](../../crates/providers/src/lib.rs)) — `#[allow(dead_code)]` заглушка, гарантирует что `Error::Provider` вариант компилируется. Не влияет на логику.

- **OpenaiCompat: `_` блоки (ToolUse в User, ToolResult в Assistant)** ([openai.rs:75](../../crates/providers/src/openai.rs), [openai.rs:102](../../crates/providers/src/openai.rs)) — блоки не своего рода молча пропускаются. Если сообщение собрано некорректно — данные теряются без ошибки.

## Sources [coverage: high -- 8 sources]

- [lib.rs](../../crates/providers/src/lib.rs) — Provider trait, ChatRequest, StreamChunk, make_provider, backoff_delay
- [openai.rs](../../crates/providers/src/openai.rs) — OpenaiCompat, SSE, reasoning_content/thinking alias, tool_acc по index
- [openai_responses.rs](../../crates/providers/src/openai_responses.rs) — OpenaiResponses, /v1/responses, function_call, reasoning summary
- [anthropic.rs](../../crates/providers/src/anthropic.rs) — Anthropic, /v1/messages, tool_use, thinking_delta, signature_delta
- [mock.rs](../../crates/providers/src/mock.rs) — MockProvider, MockStep, хелперы text_only/thinking_then_text/tool_then_text
- [router.rs](../../crates/providers/src/router.rs) — Router, RouteRule, TaskProfile (FR-050)
- [stats.rs](../../crates/providers/src/stats.rs) — ModelStatsRegistry, ModelRunMetric, ModelStats (FR-054)
- [Cargo.toml](../../crates/providers/Cargo.toml) — зависимости (async-stream, eventsource-stream, reqwest, futures, vpsagent-core)