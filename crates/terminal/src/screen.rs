//! A picture of the terminal grid, reduced to runs of text that share one style.

use alacritty_terminal::{
  event::EventListener,
  term::{cell::Flags, Term, TermMode},
  vte::ansi::Color,
};

/// A color of the terminal's own palette, or the interface's default text or background color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shade {
  /// Whatever the interface uses for plain text or background.
  Default,
  /// A fixed color.
  Rgb(u8, u8, u8),
}

/// Consecutive characters of one line that look the same.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
  /// The characters, one per column (wide characters take two columns but one char).
  pub text: String,
  /// The text color, with reverse video already applied.
  pub foreground: Shade,
  /// The background color, with reverse video already applied.
  pub background: Shade,
  /// Drawn heavier.
  pub bold: bool,
  /// Drawn with a line under it.
  pub underline: bool,
}

/// What is visible in the terminal.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Screen {
  /// The visible lines from top to bottom.
  pub lines: Vec<Vec<Run>>,
}

/// The text of the screen, without styles.
impl Screen {
  /// All lines joined with line breaks and stripped of trailing spaces.
  pub fn text(&self) -> String {
    let lines: Vec<String> =
      self.lines.iter().map(|line| line.iter().map(|run| run.text.as_str()).collect::<String>().trim_end().to_owned()).collect();
    lines.join("\n")
  }
}

/// The sixteen standard colors.
const ANSI: [(u8, u8, u8); 16] = [
  (0x1d, 0x1f, 0x21),
  (0xcc, 0x66, 0x66),
  (0xb5, 0xbd, 0x68),
  (0xf0, 0xc6, 0x74),
  (0x81, 0xa2, 0xbe),
  (0xb2, 0x94, 0xbb),
  (0x8a, 0xbe, 0xb7),
  (0xc5, 0xc8, 0xc6),
  (0x96, 0x98, 0x96),
  (0xde, 0x93, 0x5f),
  (0xa1, 0xc6, 0x59),
  (0xff, 0xd7, 0x7a),
  (0x6f, 0xb3, 0xd2),
  (0xd3, 0x8b, 0xe0),
  (0x76, 0xd4, 0xd6),
  (0xff, 0xff, 0xff),
];

/// The color of one of the 256 palette entries.
fn indexed(index: usize) -> Shade {
  let (r, g, b) = match index {
    0..=15 => ANSI[index],
    // A 6x6x6 cube whose steps are 0 and then 95 plus 40 each.
    16..=231 => {
      let step = |value: usize| if value == 0 { 0 } else { (55 + 40 * value) as u8 };
      let cube = index - 16;
      (step(cube / 36), step(cube / 6 % 6), step(cube % 6))
    }
    // Twenty-four greys.
    _ => {
      let level = (8 + 10 * (index - 232)) as u8;
      (level, level, level)
    }
  };
  Shade::Rgb(r, g, b)
}

/// Resolves the emulator's color to a shade.
fn shade(color: Color) -> Shade {
  match color {
    Color::Spec(rgb) => Shade::Rgb(rgb.r, rgb.g, rgb.b),
    Color::Indexed(index) => indexed(index as usize),
    // Named colors 0..=15 are the palette; the dim variants follow the foreground and background markers at 259..=266.
    Color::Named(name) => match name as usize {
      index @ 0..=15 => indexed(index),
      index @ 259..=266 => indexed(index - 259),
      _ => Shade::Default,
    },
  }
}

/// Reading the grid.
impl Screen {
  /// Copies what is visible, with the cursor shown as a reversed cell.
  pub(crate) fn capture<L: EventListener>(term: &Term<L>) -> Self {
    let content = term.renderable_content();
    let cursor_shown = content.mode.contains(TermMode::SHOW_CURSOR) && content.display_offset == 0;
    let cursor = content.cursor.point;
    let mut lines: Vec<Vec<Run>> = Vec::new();
    for indexed_cell in content.display_iter {
      let (cell, point) = (indexed_cell.cell, indexed_cell.point);
      let row = point.line.0.max(0) as usize;
      if lines.len() <= row {
        lines.resize_with(row + 1, Vec::new);
      }
      // The second half of a wide character is already covered by the first.
      if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
        continue;
      }
      let mut foreground = shade(cell.fg);
      let mut background = shade(cell.bg);
      let at_cursor = cursor_shown && point.line == cursor.line && point.column == cursor.column;
      if cell.flags.contains(Flags::INVERSE) != at_cursor {
        std::mem::swap(&mut foreground, &mut background);
        // A reversed default has to stay visible: plain text on the plain background becomes a filled block.
        if foreground == Shade::Default && background == Shade::Default {
          foreground = Shade::Rgb(0x1d, 0x1f, 0x21);
          background = Shade::Rgb(0xc5, 0xc8, 0xc6);
        }
      }
      let character = if cell.flags.contains(Flags::HIDDEN) { ' ' } else { cell.c };
      let bold = cell.flags.contains(Flags::BOLD);
      let underline = cell.flags.intersects(Flags::ALL_UNDERLINES);
      let line = &mut lines[row];
      match line.last_mut() {
        Some(run) if run.foreground == foreground && run.background == background && run.bold == bold && run.underline == underline => {
          run.text.push(character)
        }
        _ => line.push(Run { text: character.to_string(), foreground, background, bold, underline }),
      }
    }
    Self { lines }
  }
}
