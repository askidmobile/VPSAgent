//! Интерактивный менеджер провайдеров (`vpsagent provider` без подкоманды).
//!
//! Экран списка настроенных endpoint'ов: навигация стрелками, действия —
//! u (модель по умолчанию), m (live-список моделей с API), e (редактировать),
//! d (удалить, с подтверждением), a (добавить — init-мастер), q/Esc — выход.
//!
//! Изменения применяются немедленно (конфиг/секреты сохраняются в момент
//! действия), экран перечитывает конфиг после каждого действия.

use std::collections::HashMap;
use std::io::{stdout, IsTerminal};

use anyhow::Result;
use crossterm::event::{Event as CrosstermEvent, EventStream, KeyCode, KeyEvent};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use futures::StreamExt;
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout};
use ratatui::style::{Color, Modifier, Style};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap};
use ratatui::Terminal;
use vpsagent_core::{Config, EndpointKind, ModelEndpoint};

use crate::init::mask;

/// Терминал RAII: raw mode + alternate screen, восстановление при Drop.
/// Гарантирует возврат терминала в норму даже при ошибке/раннем выходе.
struct TermGuard;

impl TermGuard {
    fn enter() -> Result<Terminal<CrosstermBackend<std::io::Stdout>>> {
        enable_raw_mode()?;
        let mut out = stdout();
        execute!(out, EnterAlternateScreen)?;
        Ok(Terminal::new(CrosstermBackend::new(out))?)
    }
}

impl Drop for TermGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(stdout(), LeaveAlternateScreen);
    }
}

/// Человекочитаемое имя типа endpoint'а.
pub fn kind_label(kind: EndpointKind) -> &'static str {
    match kind {
        EndpointKind::OpenaiCompat => "openai_compat",
        EndpointKind::OpenaiResponses => "openai_responses",
        EndpointKind::Anthropic => "anthropic",
    }
}

/// Экраны менеджера.
enum Screen {
    /// Список провайдеров.
    List,
    /// Просмотр моделей выбранного провайдера (из конфига или live с API).
    Models,
    /// Подтверждение удаления (y/n).
    ConfirmDelete,
    /// Редактирование полей endpoint'а (мультишаг).
    Edit,
}

/// Состояние менеджера.
struct State {
    screen: Screen,
    /// Текущий конфиг (перечитывается с диска после каждого действия).
    config: Config,
    /// Курсор в списке провайдеров.
    cursor: usize,
    /// Статусная строка / последняя ошибка.
    status: String,
    /// screen=Models: имя провайдера и список моделей.
    models_name: String,
    models: Vec<String>,
    models_live: bool,
    /// Просьба сохранить live-список в конфиг (s на экране Models).
    pending_save_models: bool,
    /// Просьба загрузить live-модели с API (m на экране List).
    pending_fetch_models: bool,
    /// screen=Edit: мультишаг по полям.
    edit: Option<EditState>,
    /// Сигнал главному циклу: выйти (терминал восстановится) и запустить init-мастер.
    launch_add: bool,
    /// Завершить работу менеджера.
    quit: bool,
}

/// Поля мастера редактирования.
const EDIT_LABELS: [&str; 3] = [
    "base_url (пусто — оставить текущий)",
    "API-ключ (пусто — оставить, '-' — удалить)",
    "модели через запятую (пусто — оставить, '-' — подгрузить с API)",
];

/// Состояние мастера редактирования endpoint'а.
struct EditState {
    /// Имя редактируемого провайдера.
    name: String,
    /// Снимок оригинала (для подстановки при пустом вводе).
    orig: ModelEndpoint,
    /// Текущий шаг (0=url, 1=key, 2=models).
    step: usize,
    /// Буфер ввода текущего поля.
    input: String,
    /// Новое значение url (после шага 0).
    url: String,
    /// Новый ключ: None = оставить, Some("") = удалить, Some(k) = заменить.
    key: Option<String>,
    /// Новые модели: None = оставить, Some(v) = заменить (пустой вектор = запросить с API).
    models: Option<Vec<String>>,
    /// Новый список моделей не включает default_model — ждём решения пользователя (y/n).
    pending_default: Option<String>,
}

impl EditState {
    fn new(ep: &ModelEndpoint) -> Self {
        Self {
            name: ep.name.clone(),
            orig: ep.clone(),
            step: 0,
            input: String::new(),
            url: String::new(),
            key: None,
            models: None,
            pending_default: None,
        }
    }

    /// Подсказка под полем ввода для текущего шага.
    fn hint(&self) -> String {
        match self.step {
            0 => format!("текущий: {}", self.orig.base_url),
            1 => "введите новый ключ; Enter — без изменений; '-' — удалить ключ".into(),
            _ => format!("текущие: {}", self.orig.models.join(", ")),
        }
    }

    /// Значение для отображения в поле ввода (ключ маскируется).
    fn display_input(&self) -> String {
        if self.step == 1 && self.input != "-" {
            mask(&self.input)
        } else {
            self.input.clone()
        }
    }

    /// Enter на текущем шаге. Возвращает true, когда мастер завершён.
    fn advance(&mut self) -> bool {
        let value = self.input.trim().to_string();
        match self.step {
            0 => {
                self.url = if value.is_empty() {
                    self.orig.base_url.clone()
                } else {
                    value
                };
                self.input.clear();
                self.step = 1;
                false
            }
            1 => {
                self.key = match value.as_str() {
                    "" => None,
                    "-" => Some(String::new()),
                    _ => Some(value),
                };
                self.input.clear();
                self.step = 2;
                false
            }
            _ => {
                self.models = match value.as_str() {
                    "" => None,
                    "-" => Some(vec![]),
                    _ => Some(
                        value
                            .split(',')
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty())
                            .collect(),
                    ),
                };
                true
            }
        }
    }

    /// Проверка конфликта с default_model: новый список моделей не пуст и не
    /// содержит текущую default_model конфига. Возвращает конфликтующую модель.
    fn default_conflict(&self, config: &Config) -> Option<String> {
        let dm = &config.default_model;
        if self.orig.models.iter().any(|m| m == dm) {
            if let Some(new) = &self.models {
                if !new.is_empty() && !new.iter().any(|m| m == dm) {
                    return Some(dm.clone());
                }
            }
        }
        None
    }
}

/// Результат применения мастера к конфигу.
pub enum EditOutcome {
    /// Конфиг изменён и сохранён.
    Saved,
    /// Нечего менять (все поля оставлены как есть).
    Noop,
}

/// Применить EditState к конфигу: url/models — в endpoint, ключ — в secrets.
/// `fetch` запрашивает live-модели, если пользователь ввёл '-' на шаге моделей.
/// Вызывающий код обязан заранее разрешить конфликт default_model
/// (через pending_default) — здесь default_model не трогаем.
async fn apply_edit(
    config: &mut Config,
    mut edit: EditState,
    fetch: impl std::future::Future<Output = Result<Vec<String>>>,
) -> Result<EditOutcome> {
    let url_unchanged = edit.url.is_empty() || edit.url == edit.orig.base_url;
    if url_unchanged && edit.key.is_none() && edit.models.is_none() {
        return Ok(EditOutcome::Noop);
    }

    // Модели: '-' → live-запрос к API.
    if let Some(models) = &mut edit.models {
        if models.is_empty() {
            let fetched = fetch.await?;
            if fetched.is_empty() {
                anyhow::bail!("API вернул пустой список моделей — оставляю текущие");
            }
            *models = fetched;
        }
    }

    // Endpoint.
    {
        let ep = config
            .endpoint_mut(&edit.name)
            .ok_or_else(|| anyhow::anyhow!("провайдер '{}' уже не существует", edit.name))?;
        if !url_unchanged {
            ep.base_url = edit.url.clone();
        }
        if let Some(models) = &edit.models {
            ep.models = models.clone();
        }
    }
    config.save()?;

    // Ключ.
    if let Some(key) = &edit.key {
        if key.is_empty() {
            config.remove_secret(&edit.orig.api_key_ref)?;
        } else {
            let mut secrets = load_secrets(config);
            secrets.insert(edit.orig.api_key_ref.clone(), key.clone());
            config.save_secrets(&secrets)?;
        }
    }
    Ok(EditOutcome::Saved)
}

/// Live-список моделей провайдера (GET {base_url}/models, только OpenAI-compat).
pub async fn fetch_live_models(config: &Config, ep: &ModelEndpoint) -> Result<Vec<String>> {
    if ep.kind != EndpointKind::OpenaiCompat {
        anyhow::bail!(
            "live-запрос поддерживается только для openai_compat (у '{}' — {})",
            ep.name,
            kind_label(ep.kind)
        );
    }
    let key = config.secret(&ep.api_key_ref).unwrap_or_default();
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()?;
    let resp = client
        .get(format!("{}/models", ep.base_url.trim_end_matches('/')))
        .header("Authorization", format!("Bearer {key}"))
        .header("Content-Type", "application/json")
        .send()
        .await
        .map_err(|e| anyhow::anyhow!("запрос models: {e}"))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        anyhow::bail!("HTTP {status}: {text}");
    }
    let body: serde_json::Value = resp.json().await?;
    let mut models: Vec<String> = body["data"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|m| m["id"].as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    models.sort();
    Ok(models)
}

fn load_secrets(config: &Config) -> HashMap<String, String> {
    let path = config.paths.data_dir.join("secrets.toml");
    std::fs::read_to_string(&path)
        .ok()
        .and_then(|raw| toml::from_str(&raw).ok())
        .unwrap_or_default()
}

/// Точка входа: `vpsagent provider` (интерактив) и `vpsagent provider edit <name>`.
///
/// `edit_name`:
/// - None — экран списка провайдеров;
/// - Some("") — выбрать провайдера списком и сразу открыть edit-мастер;
/// - Some(name) — сразу edit-мастер для name.
///
/// Без TTY: None → таблица + подсказка; Some → ошибка (edit только интерактивен).
pub async fn run(config: Config, edit_name: Option<&str>) -> Result<()> {
    if !std::io::stdin().is_terminal() {
        match edit_name {
            None => {
                print_table(&config);
                eprintln!(
                    "\n(неинтерактивный терминал: используйте provider list/use/models/remove)"
                );
                return Ok(());
            }
            Some(_) => anyhow::bail!("provider edit требует интерактивный терминал (TTY)"),
        }
    }

    let _guard = TermGuard;
    let mut terminal = TermGuard::enter()?;
    let mut events = EventStream::new();

    let mut state = State {
        screen: Screen::List,
        status: "↑/↓ — выбор, u — модель по умолч., m — модели, e — редактировать, d — удалить, a — добавить, q — выход".into(),
        config,
        cursor: 0,
        models_name: String::new(),
        models: vec![],
        models_live: false,
        pending_save_models: false,
        pending_fetch_models: false,
        edit: None,
        launch_add: false,
        quit: false,
    };

    // Прямой вход в edit-мастер.
    if let Some(name) = edit_name {
        let ep = resolve_edit_target(&state.config, &mut terminal, &mut events, name).await?;
        state.edit = Some(EditState::new(ep));
        state.screen = Screen::Edit;
        state.status = format!("редактирование '{}'", ep.name);
    }

    loop {
        terminal.draw(|f| render(f, &state))?;
        if state.quit {
            break;
        }
        if state.launch_add {
            break;
        }

        // Отложенные сетевые действия (после отрисовки статуса «загружаю…»).
        if state.pending_save_models {
            state.pending_save_models = false;
            let name = state.models_name.clone();
            let models = state.models.clone();
            let r = (|| -> Result<()> {
                let ep = state
                    .config
                    .endpoint_mut(&name)
                    .ok_or_else(|| anyhow::anyhow!("провайдер '{name}' не найден"))?;
                ep.models = models;
                state.config.save()
            })();
            state.status = match r {
                Ok(()) => format!("список моделей сохранён в конфиг ({name})"),
                Err(e) => format!("ошибка сохранения: {e}"),
            };
            continue;
        }
        if state.pending_fetch_models {
            state.pending_fetch_models = false;
            let config = state.config.clone();
            if let Some(ep) = config
                .list_endpoints()
                .iter()
                .find(|e| e.name == state.models_name)
                .cloned()
            {
                match fetch_live_models(&config, &ep).await {
                    Ok(models) if !models.is_empty() => {
                        state.status = format!(
                            "'{}': {} моделей (live). s — сохранить в конфиг, Esc — назад",
                            state.models_name,
                            models.len()
                        );
                        state.models = models;
                        state.models_live = true;
                    }
                    Ok(_) => {
                        state.status = format!(
                            "'{}': API вернул пустой список — показаны модели из конфига. Esc — назад",
                            state.models_name
                        );
                    }
                    Err(e) => {
                        state.status = format!(
                            "live-запрос не удался ({e}) — показаны модели из конфига. Esc — назад"
                        );
                    }
                }
            } else {
                state.status = "провайдер исчез из конфига".into();
            }
            continue;
        }

        let maybe_ev = events.next().await;
        let Some(Ok(ev)) = maybe_ev else { break };
        handle_event(ev, &mut state).await;
    }

    drop(terminal);
    drop(_guard);

    if state.launch_add {
        let cfg = crate::init::run_init().await?;
        eprintln!(
            "провайдер добавлен. Конфиг: {}",
            cfg.paths.data_dir.display()
        );
    }
    Ok(())
}

/// Разрешить цель edit-мастера: по имени или интерактивным выбором (пустое имя).
async fn resolve_edit_target<'a>(
    config: &'a Config,
    terminal: &mut Terminal<CrosstermBackend<std::io::Stdout>>,
    events: &mut EventStream,
    name: &str,
) -> Result<&'a ModelEndpoint> {
    if !name.is_empty() {
        return config
            .list_endpoints()
            .iter()
            .find(|e| e.name == name)
            .ok_or_else(|| anyhow::anyhow!("провайдер '{name}' не найден"));
    }
    if config.list_endpoints().is_empty() {
        anyhow::bail!("нет настроенных провайдеров. Используйте: vpsagent provider add");
    }
    // Мини-выбор: стрелки + Enter, Esc — отмена.
    let mut cursor = 0usize;
    loop {
        let eps = config.list_endpoints();
        terminal.draw(|f| {
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Min(5), Constraint::Length(3)])
                .split(f.area());
            let items: Vec<ListItem> = eps
                .iter()
                .enumerate()
                .map(|(i, e)| {
                    let prefix = if i == cursor { "▶ " } else { "  " };
                    ListItem::new(format!("{prefix}{} ({})", e.name, kind_label(e.kind))).style(
                        if i == cursor {
                            Style::default()
                                .fg(Color::Cyan)
                                .add_modifier(Modifier::BOLD)
                        } else {
                            Style::default()
                        },
                    )
                })
                .collect();
            let list = List::new(items).block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(" Редактировать провайдера "),
            );
            let mut ls = ListState::default();
            ls.select(Some(cursor));
            f.render_stateful_widget(list, chunks[0], &mut ls);
            let status = Paragraph::new("↑/↓ — выбор, Enter — редактировать, Esc — отмена")
                .style(Style::default().fg(Color::Yellow))
                .block(Block::default().borders(Borders::ALL));
            f.render_widget(status, chunks[1]);
        })?;
        let maybe_ev = events.next().await;
        let Some(Ok(CrosstermEvent::Key(KeyEvent { code, .. }))) = maybe_ev else {
            anyhow::bail!("выбор отменён");
        };
        match code {
            KeyCode::Esc => anyhow::bail!("редактирование отменено"),
            KeyCode::Up => cursor = cursor.saturating_sub(1),
            KeyCode::Down => {
                if cursor + 1 < config.list_endpoints().len() {
                    cursor += 1;
                }
            }
            KeyCode::Enter => return Ok(&config.list_endpoints()[cursor]),
            _ => {}
        }
    }
}

async fn handle_event(ev: CrosstermEvent, state: &mut State) {
    let CrosstermEvent::Key(KeyEvent { code, .. }) = ev else {
        return;
    };
    match state.screen {
        Screen::List => handle_list_key(code, state),
        Screen::Models => handle_models_key(code, state),
        Screen::ConfirmDelete => handle_delete_key(code, state),
        Screen::Edit => handle_edit_key(code, state).await,
    }
}

fn handle_list_key(code: KeyCode, state: &mut State) {
    let len = state.config.list_endpoints().len();
    match code {
        KeyCode::Char('q') | KeyCode::Esc => state.quit = true,
        KeyCode::Up => state.cursor = state.cursor.saturating_sub(1),
        KeyCode::Down => {
            if state.cursor + 1 < len {
                state.cursor += 1;
            }
        }
        KeyCode::Char('a') => state.launch_add = true,
        KeyCode::Char('u') | KeyCode::Enter => {
            // Модель по умолчанию = первая модель выбранного endpoint'а.
            let Some(ep) = state.config.list_endpoints().get(state.cursor) else {
                state.status = "нет провайдеров — нажмите a (добавить)".into();
                return;
            };
            let Some(model) = ep.models.first().cloned() else {
                state.status = format!("у '{}' нет моделей (e — редактировать)", ep.name);
                return;
            };
            state.status = match state.config.set_default_model(&model) {
                Ok(()) => format!("модель по умолчанию: {model}"),
                Err(e) => format!("ошибка: {e}"),
            };
        }
        KeyCode::Char('d') => {
            if len == 0 {
                state.status = "нет провайдеров — нажмите a (добавить)".into();
            } else {
                state.screen = Screen::ConfirmDelete;
                state.status = format!(
                    "удалить '{}'? y — да (вместе с API-ключом), n — отмена",
                    state.config.list_endpoints()[state.cursor].name
                );
            }
        }
        KeyCode::Char('e') => {
            let Some(ep) = state.config.list_endpoints().get(state.cursor) else {
                state.status = "нет провайдеров — нажмите a (добавить)".into();
                return;
            };
            state.edit = Some(EditState::new(ep));
            state.screen = Screen::Edit;
            state.status = format!("редактирование '{}'", ep.name);
        }
        KeyCode::Char('m') => {
            let Some(ep) = state.config.list_endpoints().get(state.cursor).cloned() else {
                state.status = "нет провайдеров — нажмите a (добавить)".into();
                return;
            };
            open_models_screen(state, &ep);
        }
        _ => {}
    }
}

/// Открыть экран моделей: показать конфиг, для openai_compat — запросить live
/// (флаг pending_fetch_models; сетевой вызов выполнит главный цикл).
fn open_models_screen(state: &mut State, ep: &ModelEndpoint) {
    state.models_name = ep.name.clone();
    state.models = ep.models.clone();
    state.models_live = false;
    state.screen = Screen::Models;
    if ep.kind == EndpointKind::OpenaiCompat {
        state.pending_fetch_models = true;
        state.status = format!("загружаю live-модели '{}'…", ep.name);
    } else {
        state.status = format!(
            "'{}': live-запрос не поддерживается ({}), модели из конфига. Esc — назад",
            ep.name,
            kind_label(ep.kind)
        );
    }
}

fn handle_models_key(code: KeyCode, state: &mut State) {
    match code {
        KeyCode::Esc | KeyCode::Char('q') => {
            state.screen = Screen::List;
            state.status = "назад к списку провайдеров".into();
        }
        KeyCode::Char('s') if state.models_live => {
            state.pending_save_models = true;
            state.status = "сохраняю список моделей…".into();
        }
        _ => {}
    }
}

fn handle_delete_key(code: KeyCode, state: &mut State) {
    match code {
        KeyCode::Char('y') | KeyCode::Char('Y') => {
            let Some(ep) = state.config.list_endpoints().get(state.cursor).cloned() else {
                state.screen = Screen::List;
                return;
            };
            let was_default_provider = ep.models.iter().any(|m| m == &state.config.default_model);
            let r = state
                .config
                .remove_endpoint(&ep.name)
                .and_then(|()| state.config.remove_secret(&ep.api_key_ref));
            state.status = match r {
                Ok(()) => {
                    if was_default_provider {
                        state.config = Config::load().unwrap_or(state.config.clone());
                        let first_model = state
                            .config
                            .list_endpoints()
                            .first()
                            .and_then(|e| e.models.first())
                            .cloned();
                        if let Some(m) = first_model {
                            match state.config.set_default_model(&m) {
                                Ok(()) => format!(
                                    "провайдер '{}' удалён (вместе с ключом); модель по умолчанию: {m}",
                                    ep.name
                                ),
                                Err(e) => format!("провайдер '{}' удалён; default: ошибка {e}", ep.name),
                            }
                        } else {
                            format!(
                                "провайдер '{}' удалён (вместе с ключом); провайдеров больше нет — добавьте: a",
                                ep.name
                            )
                        }
                    } else {
                        format!("провайдер '{}' удалён (вместе с ключом)", ep.name)
                    }
                }
                Err(e) => format!("ошибка удаления: {e}"),
            };
            // Перечитать конфиг и поправить курсор.
            state.config = Config::load().unwrap_or_else(|_| state.config.clone());
            let len = state.config.list_endpoints().len();
            if state.cursor >= len {
                state.cursor = len.saturating_sub(1);
            }
            state.screen = Screen::List;
        }
        KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
            state.screen = Screen::List;
            state.status = "удаление отменено".into();
        }
        _ => {}
    }
}

async fn handle_edit_key(code: KeyCode, state: &mut State) {
    let Some(edit) = state.edit.as_mut() else {
        state.screen = Screen::List;
        return;
    };

    // Режим ответа на конфликт default_model (y/n).
    if edit.pending_default.is_some() {
        match code {
            KeyCode::Char('y') | KeyCode::Char('Y') => {
                let dm = edit.pending_default.take().unwrap_or_default();
                let models = edit.models.clone().unwrap_or_default();
                let first = models.first().cloned().unwrap_or_default();
                state.status = format!("модель по умолчанию '{dm}' заменена на '{first}'");
                let mut edit = state.edit.take().unwrap();
                edit.models = Some(models);
                match apply_edit(&mut state.config, edit, std::future::pending()).await {
                    Ok(_) => {
                        if let Err(e) = state.config.set_default_model(&first) {
                            state.status = format!("сохранено, но default не обновлён: {e}");
                        }
                        state.config = Config::load().unwrap_or_else(|_| state.config.clone());
                        state.screen = Screen::List;
                    }
                    Err(e) => {
                        state.status = format!("ошибка сохранения: {e}");
                        state.screen = Screen::List;
                    }
                }
            }
            KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
                state.edit = None;
                state.screen = Screen::List;
                state.status = "редактирование отменено".into();
            }
            _ => {}
        }
        return;
    }

    match code {
        KeyCode::Esc => {
            state.edit = None;
            state.screen = Screen::List;
            state.status = "редактирование отменено".into();
        }
        KeyCode::Enter => {
            if !edit.advance() {
                return; // следующий шаг мастера
            }
            let edit = state.edit.take().unwrap();
            // Конфликт default_model: спросить y/n, продолжить на следующей клавише.
            if let Some(dm) = edit.default_conflict(&state.config) {
                let mut edit = edit;
                edit.pending_default = Some(dm.clone());
                state.edit = Some(edit);
                state.status = format!(
                    "новый список моделей не включает модель по умолчанию '{dm}'. Заменить её первой из нового списка? y/n"
                );
                return;
            }
            finish_edit(state, edit).await;
        }
        KeyCode::Char(c) => edit.input.push(c),
        KeyCode::Backspace => {
            edit.input.pop();
        }
        _ => {}
    }
}

/// Применить завершённый мастер (без конфликта default_model).
async fn finish_edit(state: &mut State, edit: EditState) {
    let name = edit.name.clone();
    let needs_fetch = matches!(&edit.models, Some(m) if m.is_empty());
    if needs_fetch {
        state.status = format!("загружаю модели с API '{name}'…");
    }
    // Fetch-замыкание работает с КЛОНОМ конфига (borrow-ограничения:
    // apply_edit мутирует state.config). Статус «загружаю…» выставлен выше.
    let config_clone = state.config.clone();
    let fetch_name = name.clone();
    let fetch = async move {
        let ep = config_clone
            .list_endpoints()
            .iter()
            .find(|e| e.name == fetch_name)
            .ok_or_else(|| anyhow::anyhow!("провайдер '{fetch_name}' не найден"))?
            .clone();
        fetch_live_models(&config_clone, &ep).await
    };
    match apply_edit(&mut state.config, edit, fetch).await {
        Ok(EditOutcome::Saved) => {
            state.status = format!("провайдер '{name}' обновлён");
        }
        Ok(EditOutcome::Noop) => {
            state.status = "без изменений".into();
        }
        Err(e) => {
            state.status = format!("ошибка сохранения: {e}");
        }
    }
    state.config = Config::load().unwrap_or_else(|_| state.config.clone());
    state.screen = Screen::List;
}

/// Неинтерактивная таблица провайдеров (fallback без TTY).
fn print_table(config: &Config) {
    let eps = config.list_endpoints();
    if eps.is_empty() {
        eprintln!("нет настроенных провайдеров. Используйте: vpsagent provider add");
        return;
    }
    println!("{:<24} {:<18} {:<40} models", "name", "kind", "url");
    println!("{}", "-".repeat(100));
    for e in eps {
        println!(
            "{:<24} {:<18} {:<40} {}",
            e.name,
            kind_label(e.kind),
            e.base_url,
            e.models.join(", ")
        );
    }
    eprintln!("\nмодель по умолчанию: {}", config.default_model);
}

fn render(f: &mut ratatui::Frame, state: &State) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(6),
            Constraint::Length(3),
        ])
        .split(f.area());

    let title = Paragraph::new(" Провайдеры VPSAgent ")
        .style(
            Style::default()
                .add_modifier(Modifier::BOLD)
                .fg(Color::Cyan),
        )
        .block(Block::default().borders(Borders::ALL));
    f.render_widget(title, chunks[0]);

    match state.screen {
        Screen::List | Screen::ConfirmDelete => {
            let eps = state.config.list_endpoints();
            let items: Vec<ListItem> = if eps.is_empty() {
                vec![ListItem::new(
                    "  (нет провайдеров — нажмите a, чтобы добавить)",
                )]
            } else {
                eps.iter()
                    .enumerate()
                    .map(|(i, e)| {
                        let focused = i == state.cursor;
                        let prefix = if focused { "▶ " } else { "  " };
                        let default_mark =
                            if e.models.iter().any(|m| m == &state.config.default_model) {
                                " [default]"
                            } else {
                                ""
                            };
                        ListItem::new(format!(
                            "{prefix}{} — {} — {} — {}{}",
                            e.name,
                            kind_label(e.kind),
                            e.base_url,
                            e.models.join(", "),
                            default_mark
                        ))
                        .style(if focused {
                            Style::default()
                                .fg(Color::Cyan)
                                .add_modifier(Modifier::BOLD)
                        } else {
                            Style::default()
                        })
                    })
                    .collect()
            };
            let list = List::new(items).block(Block::default().borders(Borders::ALL).title(
                format!(" Провайдеры (default: {}) ", state.config.default_model),
            ));
            let mut ls = ListState::default();
            if !eps.is_empty() {
                ls.select(Some(state.cursor));
            }
            f.render_stateful_widget(list, chunks[1], &mut ls);
        }
        Screen::Models => {
            let items: Vec<ListItem> = if state.models.is_empty() {
                vec![ListItem::new("  (список пуст)")]
            } else {
                state
                    .models
                    .iter()
                    .map(|m| {
                        let mark = if m == &state.config.default_model {
                            " [default]"
                        } else {
                            ""
                        };
                        ListItem::new(format!("  {m}{mark}"))
                    })
                    .collect()
            };
            let src = if state.models_live { "live" } else { "config" };
            let list =
                List::new(items).block(Block::default().borders(Borders::ALL).title(format!(
                    " Модели '{}' ({src}, {} шт.) ",
                    state.models_name,
                    state.models.len()
                )));
            f.render_widget(list, chunks[1]);
        }
        Screen::Edit => {
            let body = if let Some(edit) = &state.edit {
                if let Some(dm) = &edit.pending_default {
                    format!(
                        "Новый список моделей не включает модель по умолчанию '{dm}'.\n\nЗаменить её первой моделью нового списка? (y/n)"
                    )
                } else {
                    format!(
                        "Редактирование '{}' — шаг {}/3: {}\n\n{}\n\n> {}",
                        edit.name,
                        edit.step + 1,
                        EDIT_LABELS[edit.step.min(2)],
                        edit.hint(),
                        edit.display_input()
                    )
                }
            } else {
                String::new()
            };
            let p = Paragraph::new(body)
                .block(
                    Block::default()
                        .borders(Borders::ALL)
                        .title(" Редактирование "),
                )
                .wrap(Wrap { trim: false });
            f.render_widget(p, chunks[1]);
        }
    }

    let status = Paragraph::new(state.status.as_str())
        .style(Style::default().fg(Color::Yellow))
        .block(Block::default().borders(Borders::ALL));
    f.render_widget(status, chunks[2]);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_endpoint() -> ModelEndpoint {
        ModelEndpoint {
            name: "test".into(),
            kind: EndpointKind::OpenaiCompat,
            base_url: "http://localhost:8000/v1".into(),
            api_key_ref: "test".into(),
            models: vec!["m1".into(), "m2".into()],
            max_tokens: None,
            thinking_budget: None,
        }
    }

    /// Пустой ввод на каждом шаге → все поля остаются прежними (Noop-сценарий).
    #[test]
    fn edit_empty_input_keeps_everything() {
        let mut edit = EditState::new(&sample_endpoint());
        assert!(!edit.advance()); // url
        assert_eq!(edit.url, "http://localhost:8000/v1");
        assert!(!edit.advance()); // key
        assert_eq!(edit.key, None);
        assert!(edit.advance()); // models — завершает
        assert_eq!(edit.models, None);
    }

    /// Ключ: '-' удаляет, значение — заменяет.
    #[test]
    fn edit_key_dash_and_value() {
        let mut edit = EditState::new(&sample_endpoint());
        edit.advance();
        edit.input = "-".into();
        assert!(!edit.advance());
        assert_eq!(edit.key, Some(String::new()), "'-' = удалить ключ");

        let mut edit = EditState::new(&sample_endpoint());
        edit.advance();
        edit.input = "sk-new".into();
        assert!(!edit.advance());
        assert_eq!(edit.key, Some("sk-new".into()));
    }

    /// Модели: '-' → live-запрос (пустой вектор), список — парсинг по запятой.
    #[test]
    fn edit_models_dash_and_csv() {
        let mut edit = EditState::new(&sample_endpoint());
        edit.advance();
        edit.advance();
        edit.input = "-".into();
        assert!(edit.advance());
        assert_eq!(edit.models, Some(vec![]), "'-' = подгрузить с API");

        let mut edit = EditState::new(&sample_endpoint());
        edit.advance();
        edit.advance();
        edit.input = "a, b ,, c ".into();
        assert!(edit.advance());
        assert_eq!(
            edit.models,
            Some(vec!["a".to_string(), "b".to_string(), "c".to_string()])
        );
    }

    /// Конфликт default_model: новый список без текущей default → Some.
    #[test]
    fn edit_default_conflict_detection() {
        let mut config = Config::default();
        config.endpoints = vec![sample_endpoint()];
        config.default_model = "m1".into();

        // Новый список содержит m1 — конфликта нет.
        let mut edit = EditState::new(&sample_endpoint());
        edit.models = Some(vec!["m1".into(), "m3".into()]);
        assert!(edit.default_conflict(&config).is_none());

        // Новый список без m1 — конфликт.
        edit.models = Some(vec!["m3".into()]);
        assert_eq!(edit.default_conflict(&config), Some("m1".to_string()));

        // Пустой список (live-запрос) — конфликта нет (модели ещё неизвестны).
        edit.models = Some(vec![]);
        assert!(edit.default_conflict(&config).is_none());

        // Модели не менялись — конфликта нет.
        edit.models = None;
        assert!(edit.default_conflict(&config).is_none());
    }

    /// apply_edit без изменений → Noop, конфиг не трогается.
    ///
    /// Noop-путь завершается ДО обращения к конфигу (apply_edit сравнивает
    /// только поля edit: url==orig, key/models — None), поэтому конфиг в тесте
    /// может быть пустым default'ом.
    #[tokio::test]
    async fn apply_edit_noop() {
        let ep = sample_endpoint();
        let mut config = Config::default();
        let edit = EditState::new(&ep);
        let outcome = apply_edit(&mut config, edit, std::future::pending())
            .await
            .unwrap();
        assert!(matches!(outcome, EditOutcome::Noop));
    }
}
