//! The AXO AGENT header: Kali-style dragon art with an agent facts panel.
//!
//! The layout follows the neofetch convention — art on the left, labelled
//! values on the right — but every value describes the running agent: the model
//! behind the session, the provider endpoint, the context budget, the enabled
//! tools, the session, the workspace, memory, uptime, host and CPU.
//!
//! The header is static. It is drawn from a `Facts` value collected at
//! start-up, so a running turn never changes or hides it; the presence phase is
//! reported in the status bar instead.

use std::path::Path;

use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span};

use axo_core::contract;

/// Deep Kali blue at the head of the dragon.
pub const DRAGON_TOP_RGB: (u8, u8, u8) = (0x3D, 0x63, 0xB8);
/// The same blue, darker towards the tail.
pub const DRAGON_LOW_RGB: (u8, u8, u8) = (0x24, 0x3F, 0x86);

const DRAGON_TOP_256: u8 = 25;
const DRAGON_LOW_256: u8 = 17;

/// Width of the art in terminal cells.
pub const DRAGON_WIDTH: u16 = 48;
/// Height of the art in terminal cells.
pub const DRAGON_HEIGHT: u16 = 21;

/// The Kali dragon as neofetch prints it (MIT, see NOTICE).
const DRAGON: &[&str] = &[
    "              ............",
    "            ..,;:ccc,.",
    "          ......''';lxO.",
    ".....''''..........,:ld;",
    "           .';;;:::;,,.x,",
    "      ..'''.            0Xxoc:,.  ...",
    "  ....                ,ONkc;,;cokOdc',.",
    " .                   OMo           ':ddo.",
    "                    dMc               :OO;",
    "                    0M.                 .:o.",
    "                    ;Wd",
    "                     ;XO,",
    "                       ,d0Odlc;,..",
    "                           ..',;:cdOOd::,.",
    "                                    .:d;.':;.",
    "                                       'd,  .'",
    "                                         ;l   ..",
    "                                          .o",
    "                                            c",
    "                                            .'",
    "                                             .",
];

/// Brand colours of the swatch strip.
pub const SWATCH_RGB: [(u8, u8, u8); 8] = [
    (0xFF, 0xB6, 0xC1),
    (0xFF, 0x7F, 0xA6),
    (0xB4, 0x8C, 0xE8),
    (0x7C, 0x6B, 0xF5),
    (0x4E, 0xA8, 0xDE),
    (0x5C, 0xD6, 0xA9),
    (0xFF, 0xD1, 0x66),
    (0xFF, 0xF0, 0xE5),
];

/// How much colour the terminal accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorMode {
    Truecolor,
    Indexed256,
    None,
}

/// Reads the terminal's capability from the environment.
pub fn color_mode() -> ColorMode {
    if std::env::var_os("NO_COLOR").is_some() || std::env::var("TERM").as_deref() == Ok("dumb") {
        return ColorMode::None;
    }
    match std::env::var("COLORTERM").as_deref() {
        Ok("truecolor") | Ok("24bit") => ColorMode::Truecolor,
        _ if std::env::var_os("TERM").is_some() => ColorMode::Indexed256,
        _ => ColorMode::None,
    }
}

pub fn colour_enabled() -> bool {
    color_mode() != ColorMode::None
}

/// What the agent is doing right now, as the header prints it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    pub model: String,
    pub provider: String,
    pub context: String,
    pub tools: String,
    pub session: String,
    pub workspace: String,
    pub memory: String,
    pub uptime: String,
    pub host: String,
    pub cpu: String,
}

/// Everything `Facts::collect` needs, so the caller does not pass ten strings.
pub struct FactsInput<'a> {
    pub model: &'a str,
    pub base_url: &'a str,
    pub context_window: usize,
    pub enabled_tools: usize,
    pub session_id: &'a str,
    pub history_len: usize,
    pub workspace: &'a Path,
}

impl Facts {
    pub fn collect(input: FactsInput<'_>) -> Self {
        let total_tools = contract().tools.len();
        let tools = if input.enabled_tools == 0 {
            format!("{total_tools} (semua)")
        } else {
            format!("{} aktif / {}", input.enabled_tools, total_tools)
        };
        Self {
            model: input.model.to_string(),
            provider: provider_label(input.base_url),
            context: format!("{} token", thousands(input.context_window)),
            tools,
            session: format!("{} · {} pesan", input.session_id, input.history_len),
            workspace: shorten_home(&input.workspace.display().to_string()),
            memory: memory_fact(),
            uptime: host_uptime(),
            host: host_fact(),
            cpu: cpu_fact(),
        }
    }

    /// The rows of the right-hand panel, in print order.
    pub fn rows(&self) -> [(&'static str, &str); 10] {
        [
            ("Model", &self.model),
            ("Provider", &self.provider),
            ("Context", &self.context),
            ("Tools", &self.tools),
            ("Session", &self.session),
            ("Workspace", &self.workspace),
            ("Memory", &self.memory),
            ("Uptime", &self.uptime),
            ("Host", &self.host),
            ("CPU", &self.cpu),
        ]
    }

    /// Fixed values for tests.
    pub fn sample() -> Self {
        Self {
            model: "qwen2.5-3b-instruct".to_string(),
            provider: "llama.cpp · 127.0.0.1:8975".to_string(),
            context: "8.192 token".to_string(),
            tools: "4 aktif / 60".to_string(),
            session: "tui · 6 pesan".to_string(),
            workspace: "~".to_string(),
            memory: "10 MB / 16 GB".to_string(),
            uptime: "2 jam 14 menit".to_string(),
            host: "Linux".to_string(),
            cpu: "cpu · 4 core".to_string(),
        }
    }
}

/// The blue of a dragon row: lighter at the head, deeper at the tail.
pub fn dragon_ink(row: usize, mode: ColorMode) -> Color {
    let t = row as f32 / (DRAGON_HEIGHT.saturating_sub(1)).max(1) as f32;
    match mode {
        ColorMode::Truecolor => {
            let (r0, g0, b0) = DRAGON_TOP_RGB;
            let (r1, g1, b1) = DRAGON_LOW_RGB;
            let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
            Color::Rgb(mix(r0, r1), mix(g0, g1), mix(b0, b1))
        }
        ColorMode::Indexed256 => Color::Indexed(if t < 0.5 {
            DRAGON_TOP_256
        } else {
            DRAGON_LOW_256
        }),
        ColorMode::None => Color::Reset,
    }
}

fn paint(rgb: (u8, u8, u8), mode: ColorMode, index: u8) -> Color {
    match mode {
        ColorMode::Truecolor => Color::Rgb(rgb.0, rgb.1, rgb.2),
        ColorMode::Indexed256 => Color::Indexed(index),
        ColorMode::None => Color::Reset,
    }
}

/// The dragon alone, one `Line` per row.
pub fn art(mode: ColorMode) -> Vec<Line<'static>> {
    DRAGON
        .iter()
        .enumerate()
        .map(|(row, text)| {
            Line::from(Span::styled(
                text.to_string(),
                Style::default().fg(dragon_ink(row, mode)),
            ))
        })
        .collect()
}

/// The full static header: dragon on the left, agent facts on the right.
pub fn header(facts: &Facts, mode: ColorMode) -> Vec<Line<'static>> {
    let panel = panel(facts, mode);
    (0..DRAGON_HEIGHT as usize)
        .map(|row| {
            // Pad the art to a fixed column so the panel lines up on every row.
            let padded = format!("{:<width$}", DRAGON[row], width = DRAGON_WIDTH as usize);
            let mut spans = vec![Span::styled(
                padded,
                Style::default().fg(dragon_ink(row, mode)),
            )];
            if panel.len() > row {
                spans.push(Span::raw("  "));
                spans.extend(panel[row].spans.clone());
            }
            Line::from(spans)
        })
        .collect()
}

fn panel(facts: &Facts, mode: ColorMode) -> Vec<Line<'static>> {
    let label_width = facts
        .rows()
        .iter()
        .map(|(label, _)| label.chars().count())
        .max()
        .unwrap_or(0)
        + 2;
    let mut lines = Vec::with_capacity(DRAGON_HEIGHT as usize);
    lines.push(Line::from(Span::styled(
        title(),
        Style::default().fg(Color::White).bold(),
    )));
    lines.push(Line::from(Span::styled(
        "─".repeat(label_width + 26),
        Style::default().fg(Color::DarkGray),
    )));
    for (label, value) in facts.rows() {
        let pad = " ".repeat(label_width.saturating_sub(label.chars().count()));
        lines.push(Line::from(vec![
            Span::styled(label.to_string(), Style::default().fg(Color::White).bold()),
            Span::raw(pad),
            Span::styled(value.to_string(), Style::default().fg(Color::White)),
        ]));
    }
    lines.push(Line::default());
    lines.push(swatch(mode));
    lines
}

fn title() -> String {
    format!("axo@{}", short_host())
}

fn swatch(mode: ColorMode) -> Line<'static> {
    let mut spans = Vec::with_capacity(SWATCH_RGB.len());
    for (i, rgb) in SWATCH_RGB.iter().enumerate() {
        let colour = paint(*rgb, mode, 210 + i as u8);
        spans.push(Span::styled("███", Style::default().fg(colour)));
    }
    Line::from(spans)
}

fn short_host() -> String {
    let host = read("/proc/sys/kernel/hostname");
    let short = host.split('.').next().unwrap_or("").trim();
    if short.is_empty() || short.len() > 14 {
        "localhost".to_string()
    } else {
        short.to_string()
    }
}

fn provider_label(base_url: &str) -> String {
    let endpoint = base_url
        .split("//")
        .nth(1)
        .unwrap_or(base_url)
        .trim_end_matches('/');
    let endpoint = endpoint.strip_suffix("/v1").unwrap_or(endpoint);
    let host = endpoint.split('/').next().unwrap_or(endpoint);
    let name = if host.starts_with("127.0.0.1") || host.starts_with("localhost") {
        "llama.cpp"
    } else if host.contains("openrouter.ai") {
        "OpenRouter"
    } else if host.contains("api.openai.com") {
        "OpenAI"
    } else if host.contains("api.groq.com") {
        "Groq"
    } else if host.contains("generativelanguage.googleapis.com") {
        "Google"
    } else if host.contains("api.deepseek.com") {
        "DeepSeek"
    } else if host.contains("openai.azure.com") {
        "Azure OpenAI"
    } else {
        host
    };
    if name == host {
        name.to_string()
    } else {
        format!("{name} · {host}")
    }
}

fn memory_fact() -> String {
    let rss = read("/proc/self/status")
        .lines()
        .find(|line| line.starts_with("VmRSS:"))
        .and_then(|line| line.split_whitespace().nth(1)?.parse::<u64>().ok())
        .map(|kb| kb / 1024)
        .unwrap_or(0);
    let total = read("/proc/meminfo")
        .lines()
        .find(|line| line.starts_with("MemTotal:"))
        .and_then(|line| line.split_whitespace().nth(1)?.parse::<u64>().ok())
        .map(|kb| (kb as f64 / 1024.0 / 1024.0).round() as u64)
        .unwrap_or(0);
    format!("{rss} MB / {total} GB")
}

fn host_uptime() -> String {
    let secs = read("/proc/uptime")
        .split_whitespace()
        .next()
        .and_then(|value| value.parse::<f64>().ok())
        .unwrap_or(0.0) as u64;
    span_minutes(secs / 60)
}

fn span_minutes(mins: u64) -> String {
    let days = mins / 1440;
    let hours = (mins % 1440) / 60;
    let minutes = mins % 60;
    let mut parts = Vec::with_capacity(3);
    if days > 0 {
        parts.push(format!("{days} hari"));
    }
    if hours > 0 {
        parts.push(format!("{hours} jam"));
    }
    parts.push(format!("{minutes} menit"));
    parts.join(" ")
}

fn host_fact() -> String {
    let pretty = read("/etc/os-release")
        .lines()
        .find(|line| line.starts_with("PRETTY_NAME="))
        .map(|line| line.split_once('=').map(|(_, value)| value).unwrap_or(""))
        .map(|value| value.trim_matches('"').to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| std::env::consts::OS.to_string());
    let kernel = read("/proc/sys/kernel/osrelease");
    if kernel.is_empty() {
        pretty
    } else {
        format!("{pretty} {kernel}")
    }
}

fn cpu_fact() -> String {
    let name = read("/proc/cpuinfo")
        .lines()
        .find(|line| line.starts_with("model name"))
        .and_then(|line| line.split_once(':'))
        .map(|(_, value)| value.trim().to_string())
        .map(|value| {
            let cleaned = value
                .replace("(R)", "")
                .replace("(TM)", "")
                .replace(" CPU", "")
                .replace(" Processor", "");
            cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
        })
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "cpu".to_string());
    let cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    format!("{name} · {cores} core")
}

fn shorten_home(path: &str) -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    if !home.is_empty() && path.starts_with(&home) {
        return format!("~{}", &path[home.len()..]);
    }
    path.to_string()
}

fn thousands(value: usize) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(ch);
    }
    out
}

fn read(path: &str) -> String {
    std::fs::read_to_string(path)
        .map(|text| text.trim().to_string())
        .unwrap_or_default()
}

/// A spinner for the status bar, one glyph per frame.
pub fn spinner(frame: u64) -> char {
    const FRAMES: [char; 8] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧'];
    FRAMES[(frame as usize) % FRAMES.len()]
}

/// A one-line mark for terminals too narrow or too short for the art.
pub fn compact(wordmark: &str) -> Line<'static> {
    let accent = if colour_enabled() {
        dragon_ink(0, color_mode())
    } else {
        Color::Reset
    };
    Line::from(vec![
        Span::styled("▐█▛ ", Style::default().fg(accent)),
        Span::styled(
            wordmark.to_string(),
            Style::default().fg(Color::White).bold(),
        ),
    ])
}

/// The header with styling discarded, for logs, tests and `axo banner` piped to
/// a file.
pub fn plain(facts: &Facts) -> String {
    header(facts, ColorMode::None)
        .iter()
        .map(|line| {
            line.spans
                .iter()
                .map(|s| s.content.as_ref())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_of(lines: &[Line<'static>]) -> Vec<String> {
        lines
            .iter()
            .map(|line| line.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect()
    }

    #[test]
    fn the_dragon_keeps_its_shape() {
        for (i, row) in DRAGON.iter().enumerate() {
            assert!(
                row.chars().count() <= DRAGON_WIDTH as usize,
                "row {i} is wider than the art"
            );
        }
        assert_eq!(DRAGON.len(), DRAGON_HEIGHT as usize);
        assert!(DRAGON[3].contains(",:ld;"), "the head keeps its shape");
        assert!(DRAGON[7].contains("OMo"), "the neck keeps its shape");
    }

    #[test]
    fn the_art_is_dark_blue_and_gets_deeper() {
        let (r, g, b) = DRAGON_TOP_RGB;
        assert!(b > g && g > r, "the head is blue, not grey");
        assert!(b < 0xC0, "the head stays dark, not pastel");
        let top = match dragon_ink(0, ColorMode::Truecolor) {
            Color::Rgb(r, g, b) => (r, g, b),
            other => panic!("expected rgb, got {other:?}"),
        };
        let tail = match dragon_ink(DRAGON_HEIGHT as usize - 1, ColorMode::Truecolor) {
            Color::Rgb(r, g, b) => (r, g, b),
            other => panic!("expected rgb, got {other:?}"),
        };
        assert!(tail.0 <= top.0 && tail.1 <= top.1 && tail.2 <= top.2);
    }

    #[test]
    fn the_panel_names_every_agent_fact() {
        let text = text_of(&panel(&Facts::sample(), ColorMode::Truecolor)).join("\n");
        for label in [
            "Model",
            "Provider",
            "Context",
            "Tools",
            "Session",
            "Workspace",
            "Memory",
            "Uptime",
            "Host",
            "CPU",
        ] {
            assert!(text.contains(label), "the panel must show {label}");
        }
        assert!(text.contains("axo@"), "the panel is titled like neofetch");
    }

    #[test]
    fn the_header_pairs_every_art_row_with_a_panel_row() {
        let lines = header(&Facts::sample(), ColorMode::Truecolor);
        assert_eq!(lines.len(), DRAGON_HEIGHT as usize);
        let first = text_of(&lines).remove(0);
        assert!(first.starts_with("              ...."));
        assert!(first.contains("axo@"));
    }

    #[test]
    fn the_header_is_static() {
        let facts = Facts::sample();
        let once = text_of(&header(&facts, ColorMode::Truecolor));
        let twice = text_of(&header(&facts, ColorMode::Truecolor));
        assert_eq!(once, twice, "drawing the header twice must not differ");
        assert!(
            once.iter().all(|line| !line.contains('▀')),
            "no mascot frames in the header"
        );
    }

    #[test]
    fn monochrome_still_carries_the_text() {
        let plain = plain(&Facts::sample());
        assert!(plain.contains("Model"));
        assert!(plain.contains("qwen2.5-3b-instruct"));
        assert!(!plain.contains('\u{1b}'));
    }

    #[test]
    fn the_swatch_keeps_eight_brand_colours() {
        let line = swatch(ColorMode::Truecolor);
        let text: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
        assert_eq!(text.chars().count(), SWATCH_RGB.len() * 3);
        assert_eq!(line.spans.len(), SWATCH_RGB.len());
    }

    #[test]
    fn the_spinner_cycles() {
        let glyphs: String = (0..8).map(spinner).collect();
        assert_eq!(glyphs.chars().count(), 8);
        assert_eq!(spinner(0), spinner(8));
    }

    #[test]
    fn compact_mark_is_short() {
        let line = compact("AXO AGENT");
        let text: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
        assert!(text.chars().count() < 20);
        assert!(text.contains("AXO AGENT"));
    }

    #[test]
    fn provider_names_the_endpoint() {
        assert_eq!(
            provider_label("http://127.0.0.1:8975/v1"),
            "llama.cpp · 127.0.0.1:8975"
        );
        assert_eq!(
            provider_label("https://openrouter.ai/api/v1"),
            "OpenRouter · openrouter.ai"
        );
        assert_eq!(
            provider_label("https://api.groq.com/openai/v1"),
            "Groq · api.groq.com"
        );
    }

    #[test]
    fn numbers_read_like_indonesian() {
        assert_eq!(thousands(8192), "8.192");
        assert_eq!(thousands(512), "512");
        assert_eq!(thousands(1_048_576), "1.048.576");
    }

    #[test]
    fn durations_read_short() {
        assert_eq!(span_minutes(0), "0 menit");
        assert_eq!(span_minutes(74), "1 jam 14 menit");
        assert_eq!(span_minutes(1500), "1 hari 1 jam 0 menit");
    }

    #[test]
    fn facts_collect_from_the_running_machine() {
        let facts = Facts::collect(FactsInput {
            model: "test-model",
            base_url: "http://127.0.0.1:8080/v1",
            context_window: 4096,
            enabled_tools: 3,
            session_id: "tui",
            history_len: 2,
            workspace: Path::new("/tmp"),
        });
        assert_eq!(facts.model, "test-model");
        assert!(facts.provider.starts_with("llama.cpp"));
        assert_eq!(facts.context, "4.096 token");
        assert!(facts.tools.contains("3 aktif /"));
        assert_eq!(facts.session, "tui · 2 pesan");
        assert!(facts.memory.ends_with("GB"));
        assert!(!facts.host.is_empty());
        assert!(facts.cpu.ends_with("core"));
    }
}
