//! The terminal UI: banner header, transcript, composer, status bar.
//!
//! Layout follows Hermes' Ink TUI (header / transcript / composer / footer);
//! only the branding and the mascot differ. Turns run on their own task and
//! report through a channel, so a long tool call never blocks drawing.

use std::io;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axo_core::agent::{Agent, AgentConfig, AgentError, ChatBackend, TurnObserver};
use axo_core::cancel::CancelToken;
use axo_core::memory::{MemoryFiles, Store};
use axo_core::presence::Phase;
use axo_core::tools::ToolExecutor;
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Paragraph, Wrap};
use tokio::sync::mpsc::{self, UnboundedSender};

use crate::banner;

#[derive(Debug, Clone)]
pub enum UiEvent {
    Text(String),
    Phase(Phase),
    ToolStarted(String),
    ToolFinished(String, bool),
    TurnDone(String),
    Cancelled,
    Error(String),
}

struct ChannelObserver {
    tx: UnboundedSender<UiEvent>,
}

impl TurnObserver for ChannelObserver {
    fn phase(&mut self, phase: Phase) {
        let _ = self.tx.send(UiEvent::Phase(phase));
    }

    fn text(&mut self, chunk: &str) {
        let _ = self.tx.send(UiEvent::Text(chunk.to_string()));
    }

    fn tool_started(&mut self, name: &str, _arguments: &str) {
        let _ = self.tx.send(UiEvent::ToolStarted(name.to_string()));
    }

    fn tool_finished(&mut self, result: &axo_core::tools::ToolResult) {
        let _ = self
            .tx
            .send(UiEvent::ToolFinished(result.name.clone(), result.ok));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum KeyAction {
    Continue,
    Quit,
    Submit,
    Cancel,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Entry {
    User(String),
    Assistant(String),
    Tool(String),
    Error(String),
}

struct Ui {
    entries: Vec<Entry>,
    input: String,
    phase: Phase,
    model: String,
    tool_notes: Vec<String>,
    quit: bool,
    scroll_from_bottom: u16,
    /// Animation frame, advanced by the event loop's tick.
    frame: u64,
}

impl Ui {
    fn new(model: String) -> Self {
        Self {
            entries: vec![Entry::Assistant(
                "Halo, saya AXO AGENT. Siap membantu di terminal ini.".to_string(),
            )],
            input: String::new(),
            phase: Phase::Idle,
            model,
            tool_notes: Vec::new(),
            quit: false,
            scroll_from_bottom: 0,
            frame: 0,
        }
    }

    /// One animation tick: the mascot redraws its face from the new frame.
    fn tick(&mut self) {
        self.frame = self.frame.wrapping_add(1);
    }

    fn apply(&mut self, event: UiEvent) {
        match event {
            UiEvent::Text(chunk) => match self.entries.last_mut() {
                Some(Entry::Assistant(text)) if self.phase == Phase::Working => {
                    text.push_str(&chunk)
                }
                _ => self.entries.push(Entry::Assistant(chunk)),
            },
            UiEvent::Phase(phase) => self.phase = phase,
            UiEvent::ToolStarted(name) => {
                self.entries.push(Entry::Tool(format!("▸ {name}")));
            }
            UiEvent::ToolFinished(name, ok) => {
                let mark = if ok { "✓" } else { "✗" };
                self.tool_notes.push(format!("{mark} {name}"));
                if let Some(Entry::Tool(line)) = self
                    .entries
                    .iter_mut()
                    .rev()
                    .find(|e| matches!(e, Entry::Tool(_)))
                {
                    line.push_str(if ok { "  ✓" } else { "  ✗" });
                }
            }
            UiEvent::TurnDone(text) => {
                if !text.is_empty() {
                    if let Some(Entry::Assistant(existing)) = self.entries.last_mut() {
                        if existing.is_empty() {
                            *existing = text;
                        }
                    }
                }
                self.phase = Phase::Idle;
            }
            UiEvent::Cancelled => {
                if let Some(Entry::Assistant(text)) = self.entries.last_mut() {
                    if text.is_empty() {
                        *text = "(dibatalkan)".to_string();
                    }
                }
                self.entries
                    .push(Entry::Tool("⨯ turn dibatalkan".to_string()));
                self.phase = Phase::Idle;
            }
            UiEvent::Error(message) => {
                self.entries.push(Entry::Error(message));
                self.phase = Phase::Error;
            }
        }
    }

    /// What a key press means: the loop turns this into an action, so the
    /// decision is testable without a terminal.
    fn on_key(&self, code: KeyCode, modifiers: KeyModifiers) -> KeyAction {
        match (code, modifiers) {
            (KeyCode::Char('c'), KeyModifiers::CONTROL) => KeyAction::Quit,
            // Esc stops a running turn first; on an idle prompt it quits.
            (KeyCode::Esc, _) => {
                if matches!(self.phase, Phase::Thinking | Phase::Working) {
                    KeyAction::Cancel
                } else {
                    KeyAction::Quit
                }
            }
            (KeyCode::Enter, _) => KeyAction::Submit,
            _ => KeyAction::Continue,
        }
    }

    fn submit(&mut self, tx: &UnboundedSender<String>) -> bool {
        let text = self.input.trim().to_string();
        if text.is_empty() || self.phase == Phase::Working || self.phase == Phase::Thinking {
            return false;
        }
        self.entries.push(Entry::User(text.clone()));
        self.entries.push(Entry::Assistant(String::new()));
        self.input.clear();
        self.phase = Phase::Thinking;
        tx.send(text).is_ok()
    }

    fn draw(&mut self, frame: &mut Frame<'_>) {
        let area = frame.area();
        let wide = area.width >= banner::ART_WIDTH + 44;
        let header_height = if wide { banner::ART_HEIGHT + 1 } else { 3 };
        let chunks = Layout::vertical([
            Constraint::Length(header_height),
            Constraint::Min(5),
            Constraint::Length(3),
            Constraint::Length(1),
        ])
        .split(area);

        self.draw_header(frame, chunks[0], wide);
        self.draw_transcript(frame, chunks[1]);
        self.draw_composer(frame, chunks[2]);
        self.draw_status(frame, chunks[3]);
    }

    fn draw_header(&self, frame: &mut Frame<'_>, area: Rect, wide: bool) {
        let block = Block::default()
            .borders(Borders::BOTTOM)
            .border_style(Style::default().fg(Color::DarkGray));
        let inner = block.inner(area);
        frame.render_widget(block, area);

        if wide {
            let lines = banner::art_for(self.phase, self.frame, banner::color_mode());
            let mut text: Vec<Line<'static>> = Vec::with_capacity(lines.len());
            let presence = if self.phase == Phase::Idle {
                "idle · menunggu pesan".to_string()
            } else {
                self.phase.label().to_string()
            };
            let title = vec![
                Line::from(Span::styled(
                    "AXO AGENT",
                    Style::default().fg(Color::Rgb(0xFF, 0xB6, 0xC1)).bold(),
                )),
                Line::from(Span::styled(
                    "terminal agent · Hermes intelligence",
                    Style::default().fg(Color::Gray),
                )),
                Line::from(Span::styled(presence, Style::default().fg(Color::DarkGray))),
            ];
            for (i, art_line) in lines.into_iter().enumerate() {
                let mut spans = vec![Span::raw("  ")];
                spans.extend(art_line.spans);
                spans.push(Span::raw("   "));
                match title.get(i) {
                    Some(t) => spans.extend(t.spans.clone()),
                    None => {}
                }
                text.push(Line::from(spans));
            }
            frame.render_widget(Paragraph::new(text), inner);
        } else {
            let mut text = vec![banner::compact("AXO AGENT")];
            text.push(Line::from(Span::styled(
                "terminal agent · Hermes intelligence",
                Style::default().fg(Color::Gray),
            )));
            text.push(Line::from(Span::styled(
                self.phase.label().to_string(),
                Style::default().fg(Color::DarkGray),
            )));
            frame.render_widget(Paragraph::new(text), inner);
        }
    }

    fn draw_transcript(&mut self, frame: &mut Frame<'_>, area: Rect) {
        let mut lines: Vec<Line<'static>> = Vec::new();
        for entry in &self.entries {
            match entry {
                Entry::User(text) => {
                    for (i, line) in text.lines().enumerate() {
                        if i == 0 {
                            lines.push(Line::from(vec![
                                Span::styled(
                                    "❯ ",
                                    Style::default().fg(Color::Rgb(0xFF, 0xB6, 0xC1)).bold(),
                                ),
                                Span::styled(
                                    line.to_string(),
                                    Style::default().fg(Color::White).bold(),
                                ),
                            ]));
                        } else {
                            lines.push(Line::from(format!("  {line}")));
                        }
                    }
                }
                Entry::Assistant(text) => {
                    if text.is_empty() {
                        lines.push(Line::from(Span::styled(
                            "  …",
                            Style::default().fg(Color::DarkGray),
                        )));
                        continue;
                    }
                    for line in text.lines() {
                        lines.push(Line::from(format!("  {line}")));
                    }
                }
                Entry::Tool(text) => lines.push(Line::from(Span::styled(
                    format!("  {text}"),
                    Style::default().fg(Color::Rgb(0xFF, 0xB6, 0xC1)),
                ))),
                Entry::Error(text) => lines.push(Line::from(Span::styled(
                    format!("  ✗ {text}"),
                    Style::default().fg(Color::Red),
                ))),
            }
            lines.push(Line::from(""));
        }

        let visible = area.height as usize;
        let total = lines.len();
        let max_scroll = total.saturating_sub(visible) as u16;
        self.scroll_from_bottom = self.scroll_from_bottom.min(max_scroll);
        let offset = max_scroll - self.scroll_from_bottom;

        frame.render_widget(
            Paragraph::new(lines)
                .wrap(Wrap { trim: false })
                .scroll((offset, 0)),
            area,
        );
    }

    fn draw_composer(&self, frame: &mut Frame<'_>, area: Rect) {
        let focused = self.phase == Phase::Idle || self.phase == Phase::Error;
        let border = if focused {
            Color::Rgb(0xFF, 0xB6, 0xC1)
        } else {
            Color::DarkGray
        };
        let block = Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(border))
            .title(Span::styled(" pesan ", Style::default().fg(Color::Gray)));
        let inner = block.inner(area);
        frame.render_widget(block, area);
        let paragraph =
            Paragraph::new(self.input.as_str()).style(Style::default().fg(Color::White));
        frame.render_widget(paragraph, inner);
        if focused {
            let x = inner.x + self.input.chars().count() as u16;
            frame.set_cursor_position(Position::new(
                x.min(inner.right().saturating_sub(1)),
                inner.y,
            ));
        }
    }

    fn draw_status(&self, frame: &mut Frame<'_>, area: Rect) {
        let phase = self.phase;
        let phase_style = match phase {
            Phase::Idle => Style::default().fg(Color::DarkGray),
            Phase::Thinking | Phase::Working => Style::default().fg(Color::Rgb(0xFF, 0xB6, 0xC1)),
            Phase::Waiting => Style::default().fg(Color::Yellow),
            Phase::Error => Style::default().fg(Color::Red),
        };
        let glyph = if phase == Phase::Idle {
            '·'
        } else {
            banner::spinner(self.frame)
        };
        let mut spans = vec![
            Span::styled(format!("  {glyph} "), phase_style),
            Span::styled(
                if phase == Phase::Idle {
                    "idle"
                } else {
                    phase.label()
                },
                phase_style,
            ),
            Span::styled(
                format!("  ·  {}", self.model),
                Style::default().fg(Color::DarkGray),
            ),
            Span::styled(
                "  ·  ^C keluar  ·  esc batal",
                Style::default().fg(Color::DarkGray),
            ),
        ];
        if !self.tool_notes.is_empty() {
            spans.push(Span::styled(
                format!("  ·  {}", self.tool_notes.join(" ")),
                Style::default().fg(Color::DarkGray),
            ));
        }
        frame.render_widget(Paragraph::new(Line::from(spans)), area);
    }
}

pub struct TuiOptions {
    pub model: String,
    pub workspace: std::path::PathBuf,
    pub home: std::path::PathBuf,
    pub session_id: String,
    pub enabled_tools: Vec<String>,
    pub context_window: usize,
}

/// Runs the TUI until the user quits. `make_client` supplies the streaming
/// backend so a build without credentials can still show the banner.
pub async fn run<B: ChatBackend + 'static>(
    backend: B,
    executor: ToolExecutor,
    options: TuiOptions,
    model_label: String,
) -> anyhow::Result<()> {
    let store = Store::open(options.home.join("sessions.db"))?;
    let memory = MemoryFiles::new(&options.home);
    let config = AgentConfig {
        enabled_tools: options.enabled_tools.clone(),
        context_window: options.context_window,
        ..AgentConfig::default()
    };
    let mut agent = Agent::new(
        backend,
        executor,
        store,
        memory,
        options.session_id.clone(),
        config,
    );
    agent.hydrate()?;

    let (input_tx, mut input_rx) = mpsc::unbounded_channel::<String>();
    let (event_tx, mut event_rx) = mpsc::unbounded_channel::<UiEvent>();
    // Esc in the UI and the running turn share one flag.
    let cancel_slot: Arc<Mutex<Option<CancelToken>>> = Arc::new(Mutex::new(None));
    let turn_slot = Arc::clone(&cancel_slot);
    let agent_task = tokio::spawn(async move {
        while let Some(prompt) = input_rx.recv().await {
            let cancel = CancelToken::new();
            *turn_slot.lock().expect("cancel slot") = Some(cancel.clone());
            let mut observer = ChannelObserver {
                tx: event_tx.clone(),
            };
            match agent.run_turn_with(&cancel, &prompt, &mut observer).await {
                Ok(outcome) => {
                    let _ = event_tx.send(UiEvent::TurnDone(outcome.text));
                }
                Err(AgentError::Cancelled) => {
                    let _ = event_tx.send(UiEvent::Cancelled);
                }
                Err(err) => {
                    let _ = event_tx.send(UiEvent::Error(err.to_string()));
                }
            }
            *turn_slot.lock().expect("cancel slot") = None;
        }
    });

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let mut terminal = Terminal::new(CrosstermBackend::new(stdout))?;
    terminal.clear()?;

    let mut ui = Ui::new(model_label);
    let tick = Duration::from_millis(50);
    let animation_tick = Duration::from_millis(250);
    let mut last_draw = Instant::now();
    let mut last_animation = Instant::now();

    let result = loop {
        while let Ok(event) = event_rx.try_recv() {
            ui.apply(event);
        }
        if last_animation.elapsed() >= animation_tick {
            ui.tick();
            last_animation = Instant::now();
        }
        if last_draw.elapsed() >= tick {
            terminal.draw(|frame| ui.draw(frame))?;
            last_draw = Instant::now();
        }
        if event::poll(Duration::from_millis(20))? {
            if let Event::Key(key) = event::read()? {
                if key.kind != KeyEventKind::Press {
                    continue;
                }
                match (ui.on_key(key.code, key.modifiers), key.code) {
                    (KeyAction::Quit, _) => break Ok(()),
                    (KeyAction::Cancel, _) => {
                        if let Some(token) = cancel_slot.lock().expect("cancel slot").as_ref() {
                            token.cancel();
                            ui.entries
                                .push(Entry::Tool("⨯ menghentikan turn…".to_string()));
                        }
                    }
                    (KeyAction::Submit, _) => {
                        ui.submit(&input_tx);
                    }
                    (_, KeyCode::Backspace) => {
                        ui.input.pop();
                    }
                    (_, KeyCode::Char(ch))
                        if key.modifiers.is_empty() || key.modifiers == KeyModifiers::SHIFT =>
                    {
                        ui.input.push(ch);
                    }
                    (_, KeyCode::PageUp) => {
                        ui.scroll_from_bottom = ui.scroll_from_bottom.saturating_add(5)
                    }
                    (_, KeyCode::PageDown) => {
                        ui.scroll_from_bottom = ui.scroll_from_bottom.saturating_sub(5)
                    }
                    _ => {}
                }
            }
        }
        if ui.quit {
            break Ok(());
        }
    };

    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;
    agent_task.abort();
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mascot_frame_advances_with_the_tick() {
        let mut ui = Ui::new("model".into());
        assert_eq!(ui.frame, 0);
        ui.tick();
        ui.tick();
        assert_eq!(ui.frame, 2);
        ui.phase = Phase::Working;
        let before = banner::grid_for(ui.phase, ui.frame);
        ui.tick();
        let after = banner::grid_for(ui.phase, ui.frame);
        assert_ne!(before, after);
    }

    #[test]
    fn streamed_text_extends_the_current_answer() {
        let mut ui = Ui::new("model".into());
        ui.phase = Phase::Working;
        ui.entries.push(Entry::Assistant(String::new()));
        ui.apply(UiEvent::Text("Halo".into()));
        ui.apply(UiEvent::Text(", dunia".into()));
        assert_eq!(
            ui.entries.last(),
            Some(&Entry::Assistant("Halo, dunia".into()))
        );
    }

    #[test]
    fn esc_cancels_a_running_turn_instead_of_quitting() {
        let mut ui = Ui::new("model".into());
        ui.phase = Phase::Working;
        assert_eq!(
            ui.on_key(KeyCode::Esc, KeyModifiers::NONE),
            KeyAction::Cancel
        );
        ui.phase = Phase::Thinking;
        assert_eq!(
            ui.on_key(KeyCode::Esc, KeyModifiers::NONE),
            KeyAction::Cancel
        );
    }

    #[test]
    fn esc_quits_when_the_prompt_is_idle() {
        let ui = Ui::new("model".into());
        assert_eq!(ui.on_key(KeyCode::Esc, KeyModifiers::NONE), KeyAction::Quit);
        assert_eq!(
            ui.on_key(KeyCode::Char('c'), KeyModifiers::CONTROL),
            KeyAction::Quit
        );
    }

    #[test]
    fn a_cancelled_turn_rests_the_mascot() {
        let mut ui = Ui::new("model".into());
        ui.phase = Phase::Working;
        ui.entries.push(Entry::Assistant(String::new()));
        ui.apply(UiEvent::Cancelled);
        assert_eq!(ui.phase, Phase::Idle);
        assert!(ui
            .entries
            .iter()
            .any(|e| e == &Entry::Assistant("(dibatalkan)".into())));
    }

    #[test]
    fn empty_submission_is_ignored() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let mut ui = Ui::new("model".into());
        ui.input = "   ".into();
        assert!(!ui.submit(&tx));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn busy_turn_refuses_a_second_prompt() {
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut ui = Ui::new("model".into());
        ui.phase = Phase::Working;
        ui.input = "lagi".into();
        assert!(!ui.submit(&tx));
    }

    #[test]
    fn submission_echoes_then_waits() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let mut ui = Ui::new("model".into());
        ui.input = "halo".into();
        assert!(ui.submit(&tx));
        assert_eq!(rx.try_recv().unwrap(), "halo");
        assert_eq!(ui.phase, Phase::Thinking);
        assert!(ui.entries.iter().any(|e| e == &Entry::User("halo".into())));
    }
}
