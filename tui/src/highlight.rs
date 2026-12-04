//! Syntax highlighting for specifications, YAML test data and C#: one [`Tok`] per character.
//! The tokenizers are the engine's (`speci_local::highlight`); this is their terminal side.

pub use speci_local::highlight::{HEADERS, KEYWORDS, Tok};

use crate::theme::Theme;
use ratatui::style::{Color, Style};
use speci_local::highlight::{self, Span};

/// What the terminal needs of a [`Tok`].
pub trait TokStyle {
    fn color(self, t: &Theme) -> Color;
    fn style(self, t: &Theme) -> Style;
}

impl TokStyle for Tok {
    fn color(self, t: &Theme) -> Color {
        match self {
            Self::Text => t.fg,
            Self::Header => t.header,
            Self::Macro => t.macro_,
            Self::Keyword => t.keyword,
            Self::Ty => t.ty,
            Self::Number => t.number,
            Self::Str => t.string,
            Self::Comment => t.comment,
            Self::Op => t.op,
            Self::Punct => t.punct,
            Self::Func => t.func,
            Self::Key => t.key,
        }
    }
    fn style(self, t: &Theme) -> Style {
        Style::default().fg(self.color(t))
    }
}

/// The kind of every char of the spans.
fn per_char(spans: &[Span<'_>]) -> Vec<Tok> {
    spans
        .iter()
        .flat_map(|&(tok, s)| s.chars().map(move |_| tok))
        .collect()
}

pub fn spec(text: &[char]) -> Vec<Tok> {
    per_char(&highlight::spec(&text.iter().collect::<String>()))
}

pub fn data(text: &[char]) -> Vec<Tok> {
    per_char(&highlight::data(&text.iter().collect::<String>()))
}

pub fn csharp(text: &[char]) -> Vec<Tok> {
    per_char(&highlight::csharp(&text.iter().collect::<String>()))
}
