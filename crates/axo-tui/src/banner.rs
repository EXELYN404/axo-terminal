//! The AXO AGENT banner: Axo as block art, Claude-Code style.
//!
//! Axo is a cream plush in a soft pink hood with cat ears, smiling. The art is
//! a 26x24 pixel grid drawn with half blocks, so one terminal row carries two
//! pixel rows: soft pink hood (`#FFB6C1`), cream face (`#FFF0E5`), blush and
//! eyes in the same proportions the web mascot uses.

use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};

/// Soft pink of Axo's hood.
pub const HOOD_RGB: (u8, u8, u8) = (0xFF, 0xB6, 0xC1);
/// Cream of Axo's face.
pub const FACE_RGB: (u8, u8, u8) = (0xFF, 0xF0, 0xE5);
const HOOD_SHADE_RGB: (u8, u8, u8) = (0xE8, 0xA7, 0xB4);
const FEATURE_RGB: (u8, u8, u8) = (0x4A, 0x3B, 0x36);

/// xterm-256 fallbacks for terminals without truecolor.
const HOOD_256: u8 = 224;
const FACE_256: u8 = 230;
const HOOD_SHADE_256: u8 = 188;
const FEATURE_256: u8 = 59;

pub const ART_WIDTH: u16 = 26;
pub const ART_HEIGHT: u16 = 12;

/// `H` hood, `h` hood shade, `f` face, `F` eyes and mouth, `b` blush, `.` empty.
const ART: &[&str] = &[
    "...H..................H...",
    "..HHH................HHH..",
    "..HHHH..............HHHH..",
    "..HHHHH............HHHHH..",
    ".HHHHHHHHHHHHHHHHHHHHHHHH.",
    ".HHHHHHHHHHHHHHHHHHHHHHHH.",
    ".HHHHHHHHHffffffHHHHHHHHH.",
    "HHHHHHHHffffffffffHHHHHHHH",
    "HHHHHHHffffffffffffHHHHHHH",
    "..HHHHffffffffffffffHHHH..",
    "..HHHffffffffffffffffHHH..",
    "..HHHffffFFffffFFffffHHH..",
    ".HHHfffffFFffffFFfffffHHH.",
    ".HHHfffffFFffffFFfffffHHH.",
    ".HHHffbbffffffffffbbffHHH.",
    ".HHHffbbffffffffffbbffHHH.",
    "..HHHffffffFffFffffffHHH..",
    "..HHHfffffffFFfffffffHHH..",
    "..HHHHffffffffffffffHHHH..",
    "...HHHHffffffffffffHHHH...",
    "....HHHHffffffffffHHHH....",
    ".....HHHHHffffffHHHHH.....",
    "......HHHHHHHHHHHHHH......",
    "........HHHHHHHHHH........",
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ink {
    Hood,
    HoodShade,
    Face,
    Feature,
}

fn ink_at(row: usize, col: usize) -> Option<Ink> {
    match ART.get(row)?.as_bytes().get(col).copied()? {
        b'H' | b'b' => Some(Ink::Hood),
        b'h' => Some(Ink::HoodShade),
        b'f' => Some(Ink::Face),
        b'F' => Some(Ink::Feature),
        _ => None,
    }
}

fn paint(ink: Ink, mode: ColorMode) -> Color {
    match mode {
        ColorMode::Truecolor => {
            let (r, g, b) = match ink {
                Ink::Hood => HOOD_RGB,
                Ink::HoodShade => HOOD_SHADE_RGB,
                Ink::Face => FACE_RGB,
                Ink::Feature => FEATURE_RGB,
            };
            Color::Rgb(r, g, b)
        }
        ColorMode::Indexed256 => Color::Indexed(match ink {
            Ink::Hood => HOOD_256,
            Ink::HoodShade => HOOD_SHADE_256,
            Ink::Face => FACE_256,
            Ink::Feature => FEATURE_256,
        }),
        ColorMode::None => Color::Reset,
    }
}

/// A cell where both pixel rows carry the same ink. Without colour the face is
/// shaded so the plush stays readable on a monochrome terminal.
fn solid_glyph(ink: Ink, mode: ColorMode) -> char {
    match (ink, mode) {
        (Ink::Face, ColorMode::None) => '▓',
        _ => '█',
    }
}

/// Renders the mascot as `ART_HEIGHT` lines of half blocks.
pub fn art_colored(mode: ColorMode) -> Vec<Line<'static>> {
    let mut lines = Vec::with_capacity(ART_HEIGHT as usize);
    for row in (0..ART.len()).step_by(2) {
        let lower_row = if row + 1 < ART.len() { Some(row + 1) } else { None };
        let mut spans: Vec<Span<'static>> = Vec::with_capacity(ART_WIDTH as usize);
        // Merge runs of identical cells so a line is a handful of spans, not 26.
        let mut run = String::new();
        let mut run_style: Option<(Color, Option<Color>)> = None;

        for col in 0..ART_WIDTH as usize {
            let upper = ink_at(row, col);
            let lower = lower_row.and_then(|r| ink_at(r, col));
            let (glyph, fg, bg) = match (upper, lower) {
                (None, None) => (' ', None, None),
                (Some(upper), None) => ('▀', Some(paint(upper, mode)), None),
                (None, Some(lower)) => ('▄', Some(paint(lower, mode)), None),
                (Some(upper), Some(lower)) if upper == lower => (solid_glyph(upper, mode), Some(paint(upper, mode)), None),
                (Some(upper), Some(lower)) => ('▀', Some(paint(upper, mode)), Some(paint(lower, mode))),
            };

            let style = (fg.unwrap_or(Color::Reset), bg);
            if Some(style) != run_style {
                if let Some((fg, bg)) = run_style {
                    spans.push(span(std::mem::take(&mut run), fg, bg));
                }
                run_style = Some(style);
            }
            run.push(glyph);
        }
        if let Some((fg, bg)) = run_style {
            spans.push(span(run, fg, bg));
        }
        lines.push(Line::from(spans));
    }
    lines
}

/// The banner as the terminal can show it.
pub fn art() -> Vec<Line<'static>> {
    art_colored(color_mode())
}

fn span(text: String, fg: Color, bg: Option<Color>) -> Span<'static> {
    let mut style = Style::default().fg(fg);
    if let Some(bg) = bg {
        style = style.bg(bg);
    }
    Span::styled(text, style)
}

/// A one-line mark for terminals too narrow for the art.
pub fn compact(wordmark: &str) -> Line<'static> {
    let accent = if colour_enabled() { paint(Ink::Hood, color_mode()) } else { Color::Reset };
    Line::from(vec![
        Span::styled("▐█▛ ", Style::default().fg(accent)),
        Span::styled(wordmark.to_string(), Style::default().fg(accent)),
    ])
}

/// The art with styling discarded, for logs, tests and `axo banner` piped to a file.
pub fn plain() -> String {
    art_colored(ColorMode::None)
        .iter()
        .map(|line| line.spans.iter().map(|s| s.content.as_ref()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_of(mode: ColorMode) -> Vec<String> {
        art_colored(mode)
            .iter()
            .map(|line| line.spans.iter().map(|s| s.content.as_ref()).collect::<String>())
            .collect()
    }

    fn cells(ch: char) -> usize {
        ART.iter().map(|row| row.chars().filter(|c| *c == ch).count()).sum()
    }

    #[test]
    fn every_art_row_has_the_same_width() {
        for (i, row) in ART.iter().enumerate() {
            assert_eq!(row.len(), ART_WIDTH as usize, "row {i} is {}/{}", row.len(), ART_WIDTH);
        }
    }

    #[test]
    fn art_covers_two_pixel_rows_per_line() {
        assert_eq!(ART.len(), (ART_HEIGHT as usize) * 2);
        assert_eq!(text_of(ColorMode::Truecolor).len(), ART_HEIGHT as usize);
    }

    #[test]
    fn palette_is_axo_pink_and_cream() {
        assert_eq!(HOOD_RGB, (0xFF, 0xB6, 0xC1));
        assert_eq!(FACE_RGB, (0xFF, 0xF0, 0xE5));
    }

    #[test]
    fn plush_has_ears_eyes_blush_and_a_smile() {
        assert!(ART[0].matches('H').count() >= 2, "two ear tips");
        assert!(ART[3].matches('H').count() > ART[0].matches('H').count(), "ears widen downwards");
        assert_eq!(cells('b'), 8, "four blush pixels per cheek");
        assert_eq!(cells('F'), 16, "two 2x3 eyes and a four-pixel smile");
        let total = ART_WIDTH as usize * ART.len();
        let face = cells('f');
        let hood = cells('H');
        assert!(face * 100 / total >= 30, "the cream face must stay the subject");
        assert!(hood > face, "the hood rims the face");
    }

    #[test]
    fn plush_is_left_right_symmetric() {
        for (i, row) in ART.iter().enumerate() {
            let chars: Vec<char> = row.chars().collect();
            let mirrored: String = chars.iter().rev().collect();
            assert_eq!(row, &mirrored, "row {i} is not symmetric");
        }
    }

    #[test]
    fn rendered_lines_use_block_glyphs_only() {
        for line in text_of(ColorMode::Truecolor) {
            assert_eq!(line.chars().count(), ART_WIDTH as usize);
            assert!(line.chars().all(|c| matches!(c, ' ' | '▀' | '▄' | '█')));
        }
    }

    #[test]
    fn monochrome_keeps_the_face_readable() {
        let plain = text_of(ColorMode::None);
        let face_cells: usize = plain.iter().map(|l| l.matches('▓').count()).sum();
        assert!(face_cells > 20, "the face needs a distinct glyph without colour");
        assert!(plain.iter().any(|l| l.contains('█')), "the hood stays solid");
    }

    #[test]
    fn compact_mark_is_short() {
        let line = compact("AXO AGENT");
        let text: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
        assert!(text.chars().count() < 20);
        assert!(text.contains("AXO AGENT"));
    }
}
