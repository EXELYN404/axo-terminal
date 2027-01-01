//! The AXO AGENT banner: Axo as block art, Claude-Code style.
//!
//! Axo is a cream plush in a soft pink hood with cat ears, smiling. The art is
//! a 26x24 pixel grid drawn with half blocks, so one terminal row carries two
//! pixel rows: soft pink hood (`#FFB6C1`), cream face (`#FFF0E5`), blush and
//! eyes in the same proportions the web mascot uses.

use axo_core::presence::Phase;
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

fn ink_at(grid: &[Vec<char>], row: usize, col: usize) -> Option<Ink> {
    match grid.get(row)?.get(col).copied()? {
        'H' | 'b' => Some(Ink::Hood),
        'h' => Some(Ink::HoodShade),
        'f' => Some(Ink::Face),
        'F' => Some(Ink::Feature),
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

/// The base pixel grid, as characters.
pub fn base_grid() -> Vec<Vec<char>> {
    ART.iter().map(|row| row.chars().collect()).collect()
}

/// The mascot for one animation frame of a presence phase.
///
/// Every phase is a small, deterministic edit of the base plush: eyes move,
/// close or turn to crosses, and a sweat drop or a question mark appears. The
/// caller only supplies a frame counter, so the animation is a pure function
/// that can be tested without a terminal.
pub fn grid_for(phase: Phase, frame: u64) -> Vec<Vec<char>> {
    let mut grid = base_grid();
    let eye_rows = [11usize, 12, 13];
    let left_eye = [9usize, 10];
    let right_eye = [15usize, 16];
    let set = |grid: &mut Vec<Vec<char>>, x: usize, y: usize, ch: char| {
        if let Some(row) = grid.get_mut(y) {
            if let Some(cell) = row.get_mut(x) {
                *cell = ch;
            }
        }
    };
    let clear_eyes = |grid: &mut Vec<Vec<char>>| {
        for y in eye_rows {
            for x in left_eye.iter().chain(right_eye.iter()) {
                set(grid, *x, y, 'f');
            }
        }
    };

    match phase {
        Phase::Idle => {
            // A blink every twenty frames: the eyes become a single line.
            if frame % 20 < 2 {
                clear_eyes(&mut grid);
                for y in [12usize] {
                    for x in left_eye.iter().chain(right_eye.iter()) {
                        set(&mut grid, *x, y, 'F');
                    }
                }
            }
        }
        Phase::Thinking => {
            // Eyes flick left and right while the model thinks.
            clear_eyes(&mut grid);
            let shift = if (frame / 2) % 2 == 0 { 0usize } else { 1 };
            for y in eye_rows {
                set(&mut grid, left_eye[0] + shift, y, 'F');
                set(&mut grid, left_eye[1] - 1 + shift, y, 'F');
                set(&mut grid, right_eye[0] + shift - 1, y, 'F');
                set(&mut grid, right_eye[1] - 2 + shift, y, 'F');
            }
        }
        Phase::Working => {
            // Head down at the laptop, with a sweat drop that falls.
            clear_eyes(&mut grid);
            for x in left_eye.iter().chain(right_eye.iter()) {
                set(&mut grid, *x, 13, 'F');
            }
            let drop_row = 8 + (frame % 4) as usize;
            set(&mut grid, 21, drop_row, 'F');
            set(&mut grid, 21, drop_row + 1, 'F');
        }
        Phase::Waiting => {
            // A question mark next to a patient maskot.
            clear_eyes(&mut grid);
            for y in eye_rows {
                set(&mut grid, left_eye[0], y, 'F');
                set(&mut grid, right_eye[1], y, 'F');
            }
            for (x, y) in [(21usize, 5usize), (22, 5), (22, 6), (21, 7), (21, 8)] {
                set(&mut grid, x, y, 'F');
            }
            set(&mut grid, 21, 10, 'F');
        }
        Phase::Error => {
            // Crossed eyes and a flat mouth.
            clear_eyes(&mut grid);
            for (i, y) in [11usize, 12].into_iter().enumerate() {
                set(&mut grid, left_eye[0] + i, y, 'F');
                set(&mut grid, left_eye[1] - i, y, 'F');
                set(&mut grid, right_eye[0] + i, y, 'F');
                set(&mut grid, right_eye[1] - i, y, 'F');
            }
            for x in 11..=14 {
                set(&mut grid, x, 17, 'F');
                set(&mut grid, x, 16, 'f');
            }
        }
    }
    grid
}

/// One animated frame, ready to draw.
pub fn art_for(phase: Phase, frame: u64, mode: ColorMode) -> Vec<Line<'static>> {
    render_grid(&grid_for(phase, frame), mode)
}

/// Renders the mascot as `ART_HEIGHT` lines of half blocks.
pub fn art_colored(mode: ColorMode) -> Vec<Line<'static>> {
    render_grid(&base_grid(), mode)
}

fn render_grid(grid: &[Vec<char>], mode: ColorMode) -> Vec<Line<'static>> {
    let mut lines = Vec::with_capacity(ART_HEIGHT as usize);
    for row in (0..grid.len()).step_by(2) {
        let lower_row = if row + 1 < grid.len() {
            Some(row + 1)
        } else {
            None
        };
        let mut spans: Vec<Span<'static>> = Vec::with_capacity(ART_WIDTH as usize);
        // Merge runs of identical cells so a line is a handful of spans, not 26.
        let mut run = String::new();
        let mut run_style: Option<(Color, Option<Color>)> = None;

        for col in 0..ART_WIDTH as usize {
            let upper = ink_at(grid, row, col);
            let lower = lower_row.and_then(|r| ink_at(grid, r, col));
            let (glyph, fg, bg) = match (upper, lower) {
                (None, None) => (' ', None, None),
                (Some(upper), None) => ('▀', Some(paint(upper, mode)), None),
                (None, Some(lower)) => ('▄', Some(paint(lower, mode)), None),
                (Some(upper), Some(lower)) if upper == lower => {
                    (solid_glyph(upper, mode), Some(paint(upper, mode)), None)
                }
                (Some(upper), Some(lower)) => {
                    ('▀', Some(paint(upper, mode)), Some(paint(lower, mode)))
                }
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

/// The banner as the terminal can show it, in its resting frame.
pub fn art() -> Vec<Line<'static>> {
    art_colored(color_mode())
}

/// A spinner for the status bar, one glyph per frame.
pub fn spinner(frame: u64) -> char {
    const FRAMES: [char; 8] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧'];
    FRAMES[(frame as usize) % FRAMES.len()]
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
    let accent = if colour_enabled() {
        paint(Ink::Hood, color_mode())
    } else {
        Color::Reset
    };
    Line::from(vec![
        Span::styled("▐█▛ ", Style::default().fg(accent)),
        Span::styled(wordmark.to_string(), Style::default().fg(accent)),
    ])
}

/// The art with styling discarded, for logs, tests and `axo banner` piped to a file.
pub fn plain() -> String {
    art_colored(ColorMode::None)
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

    fn text_of(mode: ColorMode) -> Vec<String> {
        art_colored(mode)
            .iter()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|s| s.content.as_ref())
                    .collect::<String>()
            })
            .collect()
    }

    fn cells(ch: char) -> usize {
        ART.iter()
            .map(|row| row.chars().filter(|c| *c == ch).count())
            .sum()
    }

    #[test]
    fn every_art_row_has_the_same_width() {
        for (i, row) in ART.iter().enumerate() {
            assert_eq!(
                row.len(),
                ART_WIDTH as usize,
                "row {i} is {}/{}",
                row.len(),
                ART_WIDTH
            );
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
        assert!(
            ART[3].matches('H').count() > ART[0].matches('H').count(),
            "ears widen downwards"
        );
        assert_eq!(cells('b'), 8, "four blush pixels per cheek");
        assert_eq!(cells('F'), 16, "two 2x3 eyes and a four-pixel smile");
        let total = ART_WIDTH as usize * ART.len();
        let face = cells('f');
        let hood = cells('H');
        assert!(
            face * 100 / total >= 30,
            "the cream face must stay the subject"
        );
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
        assert!(
            face_cells > 20,
            "the face needs a distinct glyph without colour"
        );
        assert!(
            plain.iter().any(|l| l.contains('█')),
            "the hood stays solid"
        );
    }

    #[test]
    fn every_phase_has_its_own_face() {
        let idle = grid_for(Phase::Idle, 4);
        let thinking = grid_for(Phase::Thinking, 4);
        let working = grid_for(Phase::Working, 4);
        let waiting = grid_for(Phase::Waiting, 4);
        let error = grid_for(Phase::Error, 4);
        for (a, b) in [
            (&idle, &thinking),
            (&idle, &working),
            (&idle, &waiting),
            (&idle, &error),
        ] {
            assert_ne!(a, b, "phases must not render the same mascot");
        }
        // The error face is crossed eyes: no 2x3 solid block remains.
        let solid_eye = error[11][9] == 'F' && error[12][9] == 'F' && error[13][9] == 'F';
        assert!(!solid_eye, "error eyes are crosses, not blocks");
    }

    #[test]
    fn idle_blinks_and_working_sweats() {
        let open = grid_for(Phase::Idle, 5);
        let blink = grid_for(Phase::Idle, 0);
        assert_ne!(open, blink, "a blink must be visible");

        let drop_high = grid_for(Phase::Working, 0);
        let drop_low = grid_for(Phase::Working, 2);
        assert_ne!(drop_high, drop_low, "the sweat drop must move");
    }

    #[test]
    fn animation_keeps_the_plush_inside_its_grid() {
        for phase in [
            Phase::Idle,
            Phase::Thinking,
            Phase::Working,
            Phase::Waiting,
            Phase::Error,
        ] {
            for frame in 0..24 {
                let grid = grid_for(phase, frame);
                assert_eq!(grid.len(), ART.len());
                for row in &grid {
                    assert_eq!(row.len(), ART_WIDTH as usize);
                }
                let lines = art_for(phase, frame, ColorMode::Truecolor);
                assert_eq!(lines.len(), ART_HEIGHT as usize);
            }
        }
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
}
