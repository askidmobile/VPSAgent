# План: CLI-команды, статус-бар, /v1/models, setup — приведение VPSAgent к уровню аналогов

## Диагноз (что не так)

Сопоставил VPSAgent с Claude Code, Aider, Open Interpreter, Goose, Codex CLI. Вот что отсутствует:

| Возможность | VPSAgent | Аналоги |
|---|---|---|
| **Список моделей с API** | Нет запроса к `/v1/models`, Custom всегда «введите вручную» | Aider: кеш LiteLLM JSON; Codex: статический список; **никто не делает живой запрос** — но список моделей всегда есть |
| **CLI-команды для провайдера/модели** | Только `vpsagent init` и `--model` в `run` | Goose: `configure`; Aider: `--model` + `/model`; Codex: `/model` slash |
| **Статус-бар с моделью/токенами** | Только `session:id ● работаю` | Codex: модель, токены, контекст %, анимации; Claude Code: конфигурируемый `/statusline` |
| **Управление провайдерами после init** | Только повторный `init` (перезаписывает) | Goose: `configure` с fuzzy-поиском, несколько провайдеров, переключение активного |
| **E2E-тесты полного пайплайна** | Только unit-тесты с MockProvider (4 шага) | Goose: record/replay с 18 провайдерами; Codex: snapshot-тесты TUI |

## Решения (4 фазы, по приоритету)

### Фаза 1: Статус-бар с провайдером, моделью и токенами

**Почему первым**: самое заметное улучшение — пользователь сразу видит, с кем общается и сколько потрачено.

**Изменения**:
- `crates/tui/src/app.rs`:
  - Добавить поля: `current_model: String`, `current_provider: String`, `token_usage: TokenUsage`
  - `apply_event`: `AgentSpawned(info)` → сохранить `info.model`; `TokenTick { tokens }` → обновить `token_usage`
- `crates/tui/src/ui/mod.rs`:
  - Статус-бар: `[kimi-for-coding] k3 · токены: 1.2K/456 · ● работаю`
  - Формат: `[provider] model · tokens: input/output · статус`
- Тесты: `applies_model_from_agent_spawned`, `updates_tokens_from_token_tick`

### Фаза 2: CLI-команды для управления провайдерами

**Почему вторым**: даёт контроль над конфигурацией без TUI-мастера.

**Новые подкоманды** (в `main.rs`):
```
vpsagent provider list              — таблица настроенных провайдеров (name, kind, url, models)
vpsagent provider use <name>        — установить провайдер по умолчанию (меняет default_model)
vpsagent provider add               — запустить init-мастер для добавления (без перезаписи)
vpsagent provider remove <name>     — удалить провайдер из config.toml
```

**Изменения**:
- `crates/core/src/config.rs`: `set_default_model(&mut self, model)`, `remove_endpoint(&mut self, name)`, `list_endpoints()`
- `crates/vpsagent/src/main.rs`: enum `ProviderCmd { List, Use { name }, Add, Remove { name } }` в `Command::Provider`
- `vpsagent run --model` уже работает — проверить, что модель из флага попадает в сессию
- `vpsagent --model <model>` (TUI) — передать модель в `SessionCreate` (сейчас всегда `None` в `lib.rs:48`)

### Фаза 3: `/v1/models` — подгрузка списка моделей для Custom

**Почему третьим**: улучшает опыт создания провайдера, но не блокирует работу.

**Изменения**:
- `crates/providers/src/openai.rs`: метод `list_models(&self) -> Result<Vec<String>>` — GET `/v1/models` с API-ключом, парсинг `data[].id`
- `crates/tui/src/init.rs`:
  - После ввода URL и ключа для Custom (шаг 1, field_idx=2→3): асинхронно запросить `/v1/models`
  - Если успех → заполнить `self.models`, на шаге 2 показать список для выбора (как для Registry)
  - Если ошибка/таймаут → `self.models` пуст, «введите вручную» (как сейчас)
- Тесты: `list_models_parses_openai_response`, `custom_fetches_models_on_key_enter`

### Фаза 4: E2E-тесты полного пайплайна

**Почему последней**: требует инфраструктуры (record/replay), но критично для качества.

**Изменения**:
- `crates/providers/src/testprovider.rs` (новый): `TestProvider` с record/replay как у Goose
  - В режиме записи: оборачивает реальный провайдер, сохраняет (SHA256-хэш запроса → ответ) в JSON
  - В режиме воспроизведения: ищет ответ по хэшу, возвращает записанный
- `crates/tests/src/scenarios.rs` (новый): сценарии
  - `hello_world`: «привет» → проверка ThinkingDelta + TextDelta + AgentFinished
  - `tool_call`: «echo hi» → проверка ToolCallStart + ToolCallEnd + TextDelta
  - `multi_turn`: «прочитай Cargo.toml» → read → «какая версия?» → ответ
- CI: `cargo test --workspace` включает сценарии (replay-режим, без API-ключей)

## Что НЕ делаем (out of scope)

- **Slash-команда `/model` в TUI** — требует переработки inbox/steering (сейчас inbox только для пользовательских сообщений, не для команд). Отдельная задача.
- **Конфигурируемый `/statusline`** как у Claude Code/Codex — оверхед для v0.2.x. Фиксированный формат статус-бара достаточен.
- **Группировка `vpsagent config`** (как `goose configure`) — пока оставляем `vpsagent provider` + `vpsagent init`. Объединение — косметика, не функциональность.

## Последовательность и сборка

1. Фаза 1 → `cargo test -p vpsagent-tui` → `cargo build` → коммит
2. Фаза 2 → `cargo test -p vpsagent-core -p vpsagent` → `cargo build` → коммит
3. Фаза 3 → `cargo test -p vpsagent-providers -p vpsagent-tui` → `cargo build` → коммит
4. Фаза 4 → `cargo test --workspace` → `cargo build` → коммит
5. Бамп 0.3.0 (минорная версия — новый функционал), сборка на yttri-win, релиз, обновление omni-fr

## Риски

- **Фаза 1**: низкие. Поля `model` и `tokens` уже есть в `AgentInfo` — просто отображаем.
- **Фаза 2**: низкие. Config уже поддерживает несколько endpoints — добавляем CLI-обвязку.
- **Фаза 3**: средние. Сетевой запрос в TUI-мастере — нужен таймаут (5с), чтобы не зависнуть на недоступном сервере. `reqwest::Client` уже используется в `registry.rs` для models.dev.
- **Фаза 4**: средние. Record/replay требует аккуратной сериализации `ChatRequest`/`StreamChunk`. Но паттерн проверен у Goose (18 провайдеров в CI).