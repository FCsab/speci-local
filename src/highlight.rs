//! Syntax highlighting for specifications, YAML test data and C#: the text is cut into
//! [`Span`]s, each with its [`Tok`] kind. The tokenizers are the same in every front end; the
//! window app turns the kinds into egui colors, the terminal UI into terminal colors.

use crate::parser::{MACROS, closing_quotes, macro_alias};

/// What a piece of text is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tok {
    Text,
    Header,
    Macro,
    Keyword,
    Ty,
    Number,
    Str,
    Comment,
    Op,
    Punct,
    Func,
    Key,
}

/// A piece of the text and what it is. The spans of a text, put one after the other, are the
/// whole text.
pub type Span<'a> = (Tok, &'a str);

/// The section headers of a specification (`Be:`, `Fv:` …).
pub const HEADERS: &[&str] = &[
    "Be", "Sa", "Ki", "Fv", "Ef", "Uf", "In", "Aux", "Out", "Fn", "Pre", "Post", "Def",
];
/// The words of the specification language that are not names.
pub const KEYWORDS: &[&str] = &[
    "and",
    "or",
    "not",
    "és",
    "vagy",
    "nem",
    "mod",
    "div",
    "eleme",
    "in",
    "exists",
    "forall",
    "létezik",
    "minden",
    "true",
    "false",
    "igaz",
    "hamis",
    "ha",
    "egyébként",
    "if",
    "otherwise",
];
const GLYPHS: &str = "∈∀∃≠≤≥∤¬–−";

/// Appends a span (an empty one is left out).
fn push<'a>(out: &mut Vec<Span<'a>>, seg: &'a str, tok: Tok) {
    if !seg.is_empty() {
        out.push((tok, seg));
    }
}

/// The length in bytes of the start of `s` whose chars are all `f`.
pub fn take_while(s: &str, f: impl Fn(char) -> bool) -> usize {
    s.char_indices()
        .find(|(_, c)| !f(*c))
        .map_or(s.len(), |(i, _)| i)
}

/// A specification.
pub fn spec(text: &str) -> Vec<Span<'_>> {
    let mut out = Vec::new();
    let mut rest = text;
    let mut line_start = true;
    while let Some(c) = rest.chars().next() {
        let (n, tok) = if rest.starts_with("//") {
            (rest.find('\n').unwrap_or(rest.len()), Tok::Comment)
        } else if let Some(inner) = rest.strip_prefix("/*") {
            (inner.find("*/").map_or(rest.len(), |i| i + 4), Tok::Comment)
        } else if let Some(close) = closing_quotes(c) {
            let body = &rest[c.len_utf8()..];
            let len = match body
                .char_indices()
                .find(|(_, d)| close.contains(d) || *d == '\n')
            {
                Some((i, d)) if d != '\n' => i + d.len_utf8(),
                Some((i, _)) => i,
                None => body.len(),
            };
            (c.len_utf8() + len, Tok::Str)
        } else if c.is_ascii_digit() {
            let n = take_while(rest, |c| c.is_ascii_digit() || c == '.');
            (rest[..n].find("..").unwrap_or(n), Tok::Number)
        } else if c.is_alphabetic() || c == '_' {
            let n = take_while(rest, |c| c.is_alphanumeric() || c == '_');
            let w = &rest[..n];
            let after = &rest[n..];
            if line_start && HEADERS.contains(&w) && after.starts_with(':') {
                (n + 1, Tok::Header)
            } else if macro_alias(w).is_some() || MACROS.iter().any(|m| m.0 == w) {
                (n, Tok::Macro)
            } else if KEYWORDS.contains(&w) {
                (n, Tok::Keyword)
            } else if w.starts_with(char::is_uppercase) {
                (n, Tok::Ty)
            } else if after.starts_with('(') {
                (n, Tok::Func)
            } else {
                (n, Tok::Text)
            }
        } else if GLYPHS.contains(c) || ["->", "<=", ">=", "!="].iter().any(|o| rest.starts_with(o))
        {
            (if c.is_ascii() { 2 } else { c.len_utf8() }, Tok::Op)
        } else if c.is_whitespace() {
            (c.len_utf8(), Tok::Text)
        } else {
            (c.len_utf8(), Tok::Punct)
        };
        let n = n.max(c.len_utf8());
        let seg = &rest[..n];
        push(&mut out, seg, tok);
        if !c.is_whitespace() {
            line_start = false;
        }
        if seg.ends_with('\n') || c == '\n' {
            line_start = true;
        }
        rest = &rest[n..];
    }
    out
}

/// YAML test data.
pub fn data(text: &str) -> Vec<Span<'_>> {
    let mut out = Vec::new();
    for (li, line) in text.split('\n').enumerate() {
        if li > 0 {
            push(&mut out, "\n", Tok::Text);
        }
        let mut rest = line;
        let ws = take_while(rest, char::is_whitespace);
        push(&mut out, &rest[..ws], Tok::Text);
        rest = &rest[ws..];
        if let Some(r) = rest.strip_prefix("- ") {
            push(&mut out, "- ", Tok::Punct);
            rest = r;
        }
        let k = take_while(rest, |c| c.is_alphanumeric() || c == '_');
        if k > 0 && rest[k..].starts_with(':') {
            push(&mut out, &rest[..k], Tok::Key);
            push(&mut out, ":", Tok::Punct);
            rest = &rest[k + 1..];
        }
        while let Some(c) = rest.chars().next() {
            let (n, tok) = if c == '#' {
                (rest.len(), Tok::Comment)
            } else if c == '"' || c == '\'' {
                (rest[1..].find(c).map_or(rest.len(), |i| i + 2), Tok::Str)
            } else if c.is_ascii_digit()
                || (c == '-' && rest[1..].starts_with(|d: char| d.is_ascii_digit()))
            {
                (
                    1 + take_while(&rest[1..], |c| c.is_ascii_digit() || c == '.'),
                    Tok::Number,
                )
            } else if c.is_alphanumeric() || c == '_' {
                let n = take_while(rest, |c| c.is_alphanumeric() || c == '_');
                let w = &rest[..n];
                if rest[n..].trim_start().starts_with(':') {
                    (n, Tok::Key)
                } else if matches!(w, "true" | "false" | "igaz" | "hamis") {
                    (n, Tok::Keyword)
                } else {
                    (n, Tok::Str)
                }
            } else if c.is_whitespace() {
                (c.len_utf8(), Tok::Text)
            } else {
                (c.len_utf8(), Tok::Punct)
            };
            push(&mut out, &rest[..n], tok);
            rest = &rest[n..];
        }
    }
    out
}

const CS_KEYWORDS: &[&str] = &[
    "using",
    "namespace",
    "class",
    "struct",
    "enum",
    "static",
    "public",
    "private",
    "protected",
    "internal",
    "readonly",
    "const",
    "new",
    "return",
    "if",
    "else",
    "for",
    "foreach",
    "while",
    "do",
    "switch",
    "case",
    "break",
    "continue",
    "default",
    "in",
    "out",
    "ref",
    "is",
    "as",
    "true",
    "false",
    "null",
    "this",
    "var",
    "void",
    "try",
    "catch",
    "finally",
    "throw",
    "get",
    "set",
];
const CS_TYPES: &[&str] = &[
    "int", "long", "double", "float", "bool", "string", "char", "byte", "short", "uint", "ulong",
    "decimal", "object",
];

/// Length of a quoted text starting at `rest` (`"` or `\'`), honouring `\` escapes; an unclosed
/// text ends with its line.
fn quoted_len(rest: &str) -> usize {
    let quote = rest.chars().next().unwrap_or('"');
    let mut escaped = false;
    for (i, c) in rest.char_indices().skip(1) {
        if c == '\n' {
            return i;
        }
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == quote {
            return i + 1;
        }
    }
    rest.len()
}

/// C# code.
pub fn csharp(text: &str) -> Vec<Span<'_>> {
    let mut out = Vec::new();
    let mut rest = text;
    // the word before: `class Name`, `struct Name`, `new Name` name a type
    let mut after_type_kw = false;
    let ident = |c: char| c.is_alphanumeric() || c == '_';
    while let Some(c) = rest.chars().next() {
        let (n, tok) = if rest.starts_with("//") {
            (rest.find('\n').unwrap_or(rest.len()), Tok::Comment)
        } else if rest.starts_with("/*") {
            (rest.find("*/").map_or(rest.len(), |k| k + 2), Tok::Comment)
        } else if c == '"' || c == '\'' {
            (quoted_len(rest), Tok::Str)
        } else if c.is_ascii_digit() {
            (
                take_while(rest, |c| c.is_ascii_alphanumeric() || c == '.'),
                Tok::Number,
            )
        } else if ident(c) || c == '@' {
            let n = c.len_utf8() + take_while(&rest[c.len_utf8()..], ident);
            let word = rest[..n].trim_start_matches('@');
            let next = rest[n..].trim_start_matches([' ', '\t']).chars().next();
            let tok = if CS_KEYWORDS.contains(&word) {
                Tok::Keyword
            } else if CS_TYPES.contains(&word) || after_type_kw {
                Tok::Ty
            } else if next == Some('(') {
                Tok::Func
            } else if word.starts_with(char::is_uppercase) && matches!(next, Some('.' | ' ')) {
                Tok::Ty
            } else {
                Tok::Text
            };
            after_type_kw = matches!(word, "class" | "struct" | "enum" | "new");
            (n, tok)
        } else if c.is_whitespace() {
            (take_while(rest, char::is_whitespace), Tok::Text)
        } else if "{}()[];,.".contains(c) {
            (c.len_utf8(), Tok::Punct)
        } else {
            (c.len_utf8(), Tok::Op)
        };
        if !c.is_whitespace() && !ident(c) && c != '@' {
            after_type_kw = false;
        }
        push(&mut out, &rest[..n], tok);
        rest = &rest[n..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds<'a>(spans: &[Span<'a>]) -> Vec<(Tok, &'a str)> {
        spans
            .iter()
            .copied()
            .filter(|(t, _)| *t != Tok::Text)
            .collect()
    }

    #[test]
    fn spans_cover_every_text_exactly() {
        let spec = "Be: n∈N, s=\"a b\"\nFv: f(x)=x+1 // note\n/* block */ 12..30 -> ≤";
        let data = "- a: 1\n  b: [x, 'y']  # c\nz: -3.5\n";
        let cs = "class A { int f(string s) { return 1; } } // c\n@in \"x\\\"y\"";
        for (name, text, spans) in [
            ("spec", spec, super::spec(spec)),
            ("data", data, super::data(data)),
            ("csharp", cs, super::csharp(cs)),
        ] {
            let joined: String = spans.iter().map(|(_, s)| *s).collect();
            assert_eq!(joined, text, "{name}");
            assert!(
                spans.iter().all(|(_, s)| !s.is_empty()),
                "{name}: empty span"
            );
        }
    }

    #[test]
    fn spec_kinds() {
        let got = kinds(&spec("Be: x∈N // c\nFv: f(1..2)"));
        assert!(got.contains(&(Tok::Header, "Be:")));
        assert!(got.contains(&(Tok::Op, "∈")));
        assert!(got.contains(&(Tok::Ty, "N")));
        assert!(got.contains(&(Tok::Comment, "// c")));
        assert!(got.contains(&(Tok::Func, "f")));
        // `..` of a range is not part of the number before it
        assert!(got.contains(&(Tok::Number, "1")));
        // a header only counts at the start of a line
        let got = kinds(&spec("x Be:"));
        assert!(!got.iter().any(|(t, _)| *t == Tok::Header));
    }

    #[test]
    fn data_kinds() {
        let got = kinds(&data("- k: true # c\n  v: 'a'"));
        assert!(got.contains(&(Tok::Key, "k")));
        assert!(got.contains(&(Tok::Keyword, "true")));
        assert!(got.contains(&(Tok::Comment, "# c")));
        assert!(got.contains(&(Tok::Str, "'a'")));
    }

    #[test]
    fn csharp_kinds() {
        let got = kinds(&csharp("class Foo { int x = 1; Bar(); }"));
        assert!(got.contains(&(Tok::Keyword, "class")));
        assert!(got.contains(&(Tok::Ty, "Foo")));
        assert!(got.contains(&(Tok::Ty, "int")));
        assert!(got.contains(&(Tok::Number, "1")));
        assert!(got.contains(&(Tok::Func, "Bar")));
    }
}
