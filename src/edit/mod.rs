//! Smart editing that both front ends share: re-indenting (`=`), batch indent and outdent,
//! toggling comments, duplicating and moving lines, auto-closing brackets and quotes, the
//! indentation Enter keeps, and the data behind the C# completions.
//!
//! Everything works on a char buffer and a selection `(anchor, cursor)` in chars, so the
//! window app (a `String` in an egui `TextEdit`) and the terminal UI (a `Vec<char>`) run the
//! same code, and the Vim engine uses it for its `=` operator.

mod snippets;
#[cfg(test)]
mod tests;

pub use snippets::{Class, Entry, buffer_words, csharp_entries, indent_continuations};

use crate::highlight::HEADERS;

/// A selection in chars: where it started and where the cursor is (equal: no selection).
pub type Sel = (usize, usize);

/// One replacement: the chars `start..end` become the text.
type Edit = (usize, usize, Vec<char>);

/// The kind of text an editor holds; it decides the indentation unit, the comment marker and
/// which brackets and quotes close themselves.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Syntax {
    /// No language: lines keep their indentation.
    #[default]
    Plain,
    /// The specification.
    Spec,
    /// The test cases (YAML with `[...]` lists).
    Data,
    /// The C# program.
    Csharp,
}

impl Syntax {
    /// Columns of one indentation level.
    pub const fn unit(self) -> usize {
        match self {
            Self::Csharp => 4,
            _ => 2,
        }
    }

    /// The start of a line comment.
    pub const fn line_comment(self) -> Option<&'static str> {
        match self {
            Self::Plain => None,
            Self::Data => Some("#"),
            Self::Spec | Self::Csharp => Some("//"),
        }
    }

    /// Plain text, specifications and test cases are free-form at the top level: `=` leaves
    /// the indentation of a line outside every bracket alone.
    const fn keeps_flat(self) -> bool {
        matches!(self, Self::Plain | Self::Spec | Self::Data)
    }

    /// Does typing this bracket or quote add its partner?
    const fn pairs(self, c: char) -> bool {
        match self {
            Self::Plain => false,
            Self::Spec => matches!(c, '(' | '[' | '"'),
            Self::Data => matches!(c, '[' | '{' | '"'),
            Self::Csharp => matches!(c, '(' | '[' | '{' | '"' | '\''),
        }
    }

    const fn slash_comments(self) -> bool {
        matches!(self, Self::Spec | Self::Csharp)
    }
}

// ---------------------------------------------------------------- positions

fn ls(t: &[char], p: usize) -> usize {
    let p = p.min(t.len());
    t[..p].iter().rposition(|&c| c == '\n').map_or(0, |i| i + 1)
}

fn le(t: &[char], p: usize) -> usize {
    let p = p.min(t.len());
    t[p..]
        .iter()
        .position(|&c| c == '\n')
        .map_or(t.len(), |i| p + i)
}

/// First non-blank of the line starting at `s` (or its end).
fn fnb(t: &[char], s: usize) -> usize {
    let e = le(t, s);
    (s..e).find(|&i| !matches!(t[i], ' ' | '\t')).unwrap_or(e)
}

/// The 0-based line of the char position.
pub fn line_index(t: &[char], p: usize) -> usize {
    t[..p.min(t.len())].iter().filter(|&&c| c == '\n').count()
}

/// The leading blanks of the line `pos` is on.
pub fn line_indent(t: &[char], pos: usize) -> String {
    let s = ls(t, pos);
    t[s..fnb(t, s)].iter().collect()
}

/// `(start, end)` of every line the selection touches. A selection that ends right at the
/// start of a line doesn't include that line.
fn lines_of(t: &[char], sel: Sel) -> Vec<(usize, usize)> {
    let (lo, hi) = (sel.0.min(sel.1), sel.0.max(sel.1));
    let last = if hi > lo && hi == ls(t, hi) {
        hi - 1
    } else {
        hi
    };
    let mut out = vec![];
    let mut s = ls(t, lo);
    loop {
        let e = le(t, s);
        out.push((s, e));
        if e >= last || e >= t.len() {
            break;
        }
        s = e + 1;
    }
    out
}

/// Apply replacements (ascending, not overlapping) and carry the selection along.
fn splice_all(t: &mut Vec<char>, edits: &[Edit], sel: Sel) -> Sel {
    let collapsed = sel.0 == sel.1;
    let lo = sel.0.min(sel.1);
    let map = |pos: usize| -> usize {
        // the start of a selection stays in front of text inserted right at it
        let is_lo = !collapsed && pos == lo;
        let mut p = pos as isize;
        for (s, e, w) in edits {
            let d = w.len() as isize - (e - s) as isize;
            if pos > *e || (pos == *e && (e > s || !is_lo)) {
                p += d;
            } else if pos > *s && pos < *e {
                p += (s + w.len()) as isize - pos as isize;
            }
        }
        p.max(0) as usize
    };
    let out = (map(sel.0), map(sel.1));
    for (s, e, w) in edits.iter().rev() {
        t.splice(*s..*e, w.iter().copied());
    }
    out
}

// ---------------------------------------------------------------- indentation

/// Opened brackets minus closed ones in a line, outside strings and comments. `block` is
/// whether the line starts inside a `/* */` comment and whether it ends in one.
fn scan(line: &[char], syn: Syntax, block: &mut bool) -> i32 {
    let (mut d, mut i) = (0, 0);
    while i < line.len() {
        let c = line[i];
        let next = line.get(i + 1).copied();
        if *block {
            if c == '*' && next == Some('/') {
                *block = false;
                i += 1;
            }
            i += 1;
            continue;
        }
        match c {
            '/' if syn.slash_comments() && next == Some('/') => break,
            '/' if syn.slash_comments() && next == Some('*') => {
                *block = true;
                i += 1;
            }
            '#' if syn == Syntax::Data && (i == 0 || line[i - 1].is_whitespace()) => break,
            '"' | '\'' if c == '"' || matches!(syn, Syntax::Csharp | Syntax::Data) => {
                i += 1;
                while i < line.len() && line[i] != c {
                    if line[i] == '\\' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            '(' | '[' | '{' => d += 1,
            ')' | ']' | '}' => d -= 1,
            _ => {}
        }
        i += 1;
    }
    d
}

fn is_header(body: &[char]) -> bool {
    let word: String = body.iter().take_while(|c| c.is_alphabetic()).collect();
    !word.is_empty()
        && HEADERS.contains(&word.as_str())
        && body.get(word.chars().count()) == Some(&':')
}

/// The replacements that give lines `first..=last` (0-based) the indentation their brackets
/// ask for and strip trailing blanks. Blank lines become empty; lines inside a block
/// comment keep their indentation.
fn reindent_edits(t: &[char], first: usize, last: usize, syn: Syntax) -> Vec<Edit> {
    let unit = syn.unit();
    let (mut depth, mut block) = (0i32, false);
    let mut edits = vec![];
    let (mut s, mut n) = (0, 0);
    loop {
        let e = le(t, s);
        let ind_end = fnb(t, s);
        let body = &t[ind_end..e];
        let in_block = block;
        if syn == Syntax::Spec && is_header(body) {
            depth = 0;
        }
        if (first..=last).contains(&n) {
            if body.is_empty() {
                if e > s {
                    edits.push((s, e, vec![]));
                }
            } else {
                if !in_block {
                    let lead = body
                        .iter()
                        .take_while(|c| matches!(c, ')' | ']' | '}'))
                        .count() as i32;
                    if !(syn.keeps_flat() && depth <= 0 && lead == 0) {
                        let want = (depth - lead).max(0) as usize * unit;
                        if t[s..ind_end] != *vec![' '; want] {
                            edits.push((s, ind_end, vec![' '; want]));
                        }
                    }
                }
                let end = ind_end
                    + body
                        .iter()
                        .rposition(|c| !matches!(c, ' ' | '\t'))
                        .map_or(0, |i| i + 1);
                if end < e {
                    edits.push((end, e, vec![]));
                }
            }
        }
        depth = (depth + scan(body, syn, &mut block)).max(0);
        if n >= last || e >= t.len() {
            break;
        }
        s = e + 1;
        n += 1;
    }
    edits
}

/// Re-indent lines `first..=last` (0-based). Returns the selection moved along.
pub fn reindent_lines(t: &mut Vec<char>, first: usize, last: usize, syn: Syntax, sel: Sel) -> Sel {
    let edits = reindent_edits(t, first, last, syn);
    splice_all(t, &edits, sel)
}

/// Format the selected lines (or the line of the cursor) like Vim's `=`.
pub fn format_selection(t: &mut Vec<char>, sel: Sel, syn: Syntax) -> Sel {
    let lines = lines_of(t, sel);
    let first = lines.first().map_or(0, |l| line_index(t, l.0));
    let last = lines.last().map_or(0, |l| line_index(t, l.0));
    reindent_lines(t, first, last, syn, sel)
}

/// Format the whole text.
pub fn format_all(t: &mut Vec<char>, sel: Sel, syn: Syntax) -> Sel {
    let last = line_index(t, t.len());
    reindent_lines(t, 0, last, syn, sel)
}

/// Tab on a selection of several lines (or Shift+Tab anywhere): one more or one less level
/// on every touched line.
pub fn indent_lines(t: &mut Vec<char>, sel: Sel, syn: Syntax, outdent: bool) -> Sel {
    let unit = syn.unit();
    let lines = lines_of(t, sel);
    let multi = lines.len() > 1;
    let mut edits: Vec<Edit> = vec![];
    for (s, e) in lines {
        if outdent {
            let n = if t.get(s) == Some(&'\t') {
                1
            } else {
                t[s..e].iter().take(unit).take_while(|c| **c == ' ').count()
            };
            if n > 0 {
                edits.push((s, s + n, vec![]));
            }
        } else if e > s || !multi {
            edits.push((s, s, vec![' '; unit]));
        }
    }
    splice_all(t, &edits, sel)
}

/// Does Tab indent lines (a selection over more than one line) instead of typing blanks?
pub fn spans_lines(t: &[char], sel: Sel) -> bool {
    sel.0 != sel.1 && lines_of(t, sel).len() > 1
}

/// Comment the selected lines out, or take the markers off when every line has one.
pub fn toggle_comment(t: &mut Vec<char>, sel: Sel, syn: Syntax) -> Sel {
    let Some(marker) = syn.line_comment() else {
        return sel;
    };
    let marker: Vec<char> = marker.chars().collect();
    let body: Vec<(usize, usize)> = lines_of(t, sel)
        .into_iter()
        .filter(|&(s, e)| fnb(t, s) < e)
        .collect();
    if body.is_empty() {
        return sel;
    }
    let all = body
        .iter()
        .all(|&(s, _)| t[fnb(t, s)..].starts_with(&marker));
    let mut edits: Vec<Edit> = vec![];
    if all {
        for &(s, _) in &body {
            let at = fnb(t, s);
            let mut end = at + marker.len();
            if t.get(end) == Some(&' ') {
                end += 1;
            }
            edits.push((at, end, vec![]));
        }
    } else {
        let col = body.iter().map(|&(s, _)| fnb(t, s) - s).min().unwrap_or(0);
        let mut text = marker;
        text.push(' ');
        for &(s, _) in &body {
            edits.push((s + col, s + col, text.clone()));
        }
    }
    splice_all(t, &edits, sel)
}

/// Copy the selected lines below themselves; the selection moves to the copy.
pub fn duplicate_lines(t: &mut Vec<char>, sel: Sel) -> Sel {
    let lines = lines_of(t, sel);
    let (Some(first), Some(last)) = (lines.first(), lines.last()) else {
        return sel;
    };
    let (s, e) = (first.0, last.1);
    let mut ins = vec!['\n'];
    ins.extend_from_slice(&t[s..e]);
    let len = ins.len();
    t.splice(e..e, ins);
    (sel.0 + len, sel.1 + len)
}

/// Swap the selected lines with the line above or below. None at the edge of the text.
pub fn move_lines(t: &mut Vec<char>, sel: Sel, up: bool) -> Option<Sel> {
    let lines = lines_of(t, sel);
    let (s, e) = (lines.first()?.0, lines.last()?.1);
    let block = t[s..e].to_vec();
    if up {
        if s == 0 {
            return None;
        }
        let ps = ls(t, s - 1);
        let mut new = block;
        new.push('\n');
        let prev = t[ps..s - 1].to_vec();
        let shift = prev.len() + 1;
        new.extend(prev);
        t.splice(ps..e, new);
        Some((sel.0 - shift, sel.1 - shift))
    } else {
        if e >= t.len() {
            return None;
        }
        let ne = le(t, e + 1);
        let mut new = t[e + 1..ne].to_vec();
        let shift = new.len() + 1;
        new.push('\n');
        new.extend(block);
        t.splice(s..ne, new);
        Some((sel.0 + shift, sel.1 + shift))
    }
}

// ---------------------------------------------------------------- typing

const fn closer(c: char) -> Option<char> {
    match c {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        '"' => Some('"'),
        '\'' => Some('\''),
        _ => None,
    }
}

fn is_closer(c: char) -> bool {
    matches!(c, ')' | ']' | '}')
}

/// Type one char the way an IDE does: an opening bracket or quote brings its partner (unless a
/// word follows), typing the partner steps over it, a selection is wrapped, and a closing
/// bracket first on its line moves back to the level of its block.
pub fn type_char(t: &mut Vec<char>, sel: Sel, c: char, syn: Syntax) -> Sel {
    let (lo, hi) = (sel.0.min(sel.1), sel.0.max(sel.1));
    let partner = closer(c).filter(|_| syn.pairs(c));
    if hi > lo {
        if let Some(close) = partner {
            t.insert(hi, close);
            t.insert(lo, c);
            return (lo + 1, hi + 1);
        }
        t.splice(lo..hi, [c]);
        return (lo + 1, lo + 1);
    }
    let next = t.get(lo).copied();
    let prev = lo.checked_sub(1).map(|i| t[i]);
    let quote = matches!(c, '"' | '\'');
    let step_over =
        next == Some(c) && (quote && syn.pairs(c) || is_closer(c) && syn.pairs(open_of(c)));
    if step_over {
        return (lo + 1, lo + 1);
    }
    let boundary =
        next.is_none_or(|n| n.is_whitespace() || matches!(n, ')' | ']' | '}' | ',' | ';' | ':'));
    let word_before = prev.is_some_and(|p| p.is_alphanumeric() || p == '\\' || p == '_');
    if let Some(close) = partner
        && boundary
        && !(quote && word_before)
    {
        t.splice(lo..lo, [c, close]);
        return (lo + 1, lo + 1);
    }
    t.insert(lo, c);
    let at = lo + 1;
    // a closing bracket first on its line steps back to the level of its block
    if is_closer(c) && syn != Syntax::Plain && t[ls(t, lo)..lo].iter().all(|c| c.is_whitespace()) {
        let line = line_index(t, lo);
        return reindent_lines(t, line, line, syn, (at, at));
    }
    (at, at)
}

const fn open_of(c: char) -> char {
    match c {
        ')' => '(',
        ']' => '[',
        _ => '{',
    }
}

/// Backspace: an empty pair (`()`, `""`) goes away whole, and blanks in front of the first
/// word of a line go back to the previous indentation level. None: the editor's own
/// Backspace does the job.
pub fn backspace(t: &mut Vec<char>, sel: Sel, syn: Syntax) -> Option<Sel> {
    let p = sel.0;
    if sel.0 != sel.1 || p == 0 || syn == Syntax::Plain {
        return None;
    }
    if let (Some(&a), Some(&b)) = (t.get(p - 1), t.get(p))
        && syn.pairs(a)
        && closer(a) == Some(b)
    {
        t.drain(p - 1..=p);
        return Some((p - 1, p - 1));
    }
    let s = ls(t, p);
    let col = p - s;
    if col > 0 && t[s..p].iter().all(|c| *c == ' ') {
        let del = (col - 1) % syn.unit() + 1;
        t.drain(p - del..p);
        return Some((p - del, p - del));
    }
    None
}

/// What Enter inserts at the selection `a..b`: the line break and the indentation of the
/// line, one level more after an opening bracket (and the closing bracket on a line of its
/// own when the cursor sits between the pair). `$` marks where the cursor goes.
pub fn newline_insert(t: &[char], a: usize, b: usize, syn: Syntax) -> String {
    let a = a.min(t.len());
    let b = b.clamp(a, t.len());
    let line = &t[ls(t, a)..a];
    let indent: String = line.iter().take_while(|&&c| c == ' ').collect();
    let last = line.iter().rev().find(|c| !c.is_whitespace()).copied();
    let next = t[b..]
        .iter()
        .take_while(|&&c| c != '\n')
        .find(|c| !c.is_whitespace())
        .copied();
    let opened = opens_block(line, syn);
    if !opened {
        return format!("\n{indent}");
    }
    let unit = " ".repeat(syn.unit());
    let between = matches!(
        (last, next),
        (Some('['), Some(']')) | (Some('{'), Some('}')) | (Some('('), Some(')'))
    );
    if between {
        format!("\n{indent}{unit}$\n{indent}")
    } else {
        format!("\n{indent}{unit}")
    }
}

/// Does the text before the cursor open a block, so the next line goes one level deeper?
pub fn opens_block(line: &[char], syn: Syntax) -> bool {
    let last = line.iter().rev().find(|c| !c.is_whitespace()).copied();
    match syn {
        Syntax::Plain => false,
        Syntax::Data => {
            line.iter().fold(0i32, |d, c| match c {
                '[' | '{' => d + 1,
                ']' | '}' => d - 1,
                _ => d,
            }) > 0
        }
        Syntax::Spec => matches!(last, Some('(' | '[')),
        Syntax::Csharp => matches!(last, Some('{' | '(' | '[')),
    }
}
