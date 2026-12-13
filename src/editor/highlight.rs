//! Syntax highlighting for specifications, (YAML) test data and C#.

use crate::highlight::{self, Span, Tok};
use eframe::egui::{Color32, FontId, TextFormat, text::LayoutJob};

pub struct Palette {
    pub text: Color32,
    pub header: Color32,
    pub macro_: Color32,
    pub keyword: Color32,
    pub ty: Color32,
    pub number: Color32,
    pub string: Color32,
    pub comment: Color32,
    pub op: Color32,
    pub punct: Color32,
    pub func: Color32,
    pub key: Color32,
    pub error_bg: Color32,
    pub gutter: Color32,
}

pub fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            text: Color32::from_rgb(0xd4, 0xd8, 0xe0),
            header: Color32::from_rgb(0xf0, 0x88, 0x3e),
            macro_: Color32::from_rgb(0xc6, 0x8a, 0xf5),
            keyword: Color32::from_rgb(0x5f, 0xb3, 0xf9),
            ty: Color32::from_rgb(0x4e, 0xc9, 0xb0),
            number: Color32::from_rgb(0xe5, 0xc0, 0x7b),
            string: Color32::from_rgb(0x98, 0xc3, 0x79),
            comment: Color32::from_rgb(0x6b, 0x73, 0x80),
            op: Color32::from_rgb(0xff, 0x7a, 0x93),
            punct: Color32::from_rgb(0x8b, 0x93, 0xa1),
            func: Color32::from_rgb(0x61, 0xd0, 0xe8),
            key: Color32::from_rgb(0x5f, 0xb3, 0xf9),
            error_bg: Color32::from_rgba_unmultiplied(0xe5, 0x48, 0x4d, 48),
            gutter: Color32::from_rgb(0x55, 0x5c, 0x68),
        }
    } else {
        Palette {
            text: Color32::from_rgb(0x24, 0x29, 0x2f),
            header: Color32::from_rgb(0xc2, 0x4e, 0x00),
            macro_: Color32::from_rgb(0x82, 0x50, 0xdf),
            keyword: Color32::from_rgb(0x09, 0x69, 0xda),
            ty: Color32::from_rgb(0x0a, 0x7f, 0x6f),
            number: Color32::from_rgb(0x95, 0x5f, 0x00),
            string: Color32::from_rgb(0x1a, 0x7f, 0x37),
            comment: Color32::from_rgb(0x8c, 0x95, 0x9f),
            op: Color32::from_rgb(0xcf, 0x22, 0x2e),
            punct: Color32::from_rgb(0x57, 0x60, 0x6a),
            func: Color32::from_rgb(0x05, 0x7f, 0xa5),
            key: Color32::from_rgb(0x09, 0x69, 0xda),
            error_bg: Color32::from_rgba_unmultiplied(0xff, 0x81, 0x82, 70),
            gutter: Color32::from_rgb(0xa0, 0xa7, 0xb0),
        }
    }
}

impl Palette {
    fn color(&self, tok: Tok) -> Color32 {
        match tok {
            Tok::Text => self.text,
            Tok::Header => self.header,
            Tok::Macro => self.macro_,
            Tok::Keyword => self.keyword,
            Tok::Ty => self.ty,
            Tok::Number => self.number,
            Tok::Str => self.string,
            Tok::Comment => self.comment,
            Tok::Op => self.op,
            Tok::Punct => self.punct,
            Tok::Func => self.func,
            Tok::Key => self.key,
        }
    }
}

// ---------------------------------------------------------------- highlighting

/// Appends text segments, tinting lines listed in `errors` (1-based).
struct Job<'a> {
    job: LayoutJob,
    font: FontId,
    line: usize,
    errors: &'a [usize],
    err_bg: Color32,
    last: Color32,
}

impl Job<'_> {
    fn push(&mut self, s: &str, color: Color32) {
        for (i, part) in s.split('\n').enumerate() {
            if i > 0 {
                self.line += 1;
                self.job.append("\n", 0.0, self.fmt(color));
            }
            if !part.is_empty() {
                let blank = part.bytes().all(|b| b == b' ' || b == b'\t');
                let color = if blank { self.last } else { color };
                self.job.append(part, 0.0, self.fmt(color));
                self.last = color;
            }
        }
    }
    fn fmt(&self, color: Color32) -> TextFormat {
        let mut f = TextFormat::simple(self.font.clone(), color);
        if self.errors.contains(&self.line) {
            f.background = self.err_bg;
        }
        f
    }
}

/// The spans as egui text runs, the lines listed in `errors` (1-based) tinted.
fn layout(spans: &[Span<'_>], font: FontId, p: &Palette, errors: &[usize]) -> LayoutJob {
    let mut j = Job {
        job: LayoutJob::default(),
        font,
        line: 1,
        errors,
        err_bg: p.error_bg,
        last: p.text,
    };
    for &(tok, text) in spans {
        j.push(text, p.color(tok));
    }
    j.job
}

pub fn highlight_spec(text: &str, font: FontId, p: &Palette, errors: &[usize]) -> LayoutJob {
    layout(&highlight::spec(text), font, p, errors)
}

pub fn highlight_data(text: &str, font: FontId, p: &Palette, errors: &[usize]) -> LayoutJob {
    layout(&highlight::data(text), font, p, errors)
}

pub fn highlight_csharp(text: &str, font: FontId, p: &Palette, errors: &[usize]) -> LayoutJob {
    layout(&highlight::csharp(text), font, p, errors)
}
