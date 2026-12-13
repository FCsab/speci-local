//! A text editor pane: vim keys (the window app's engine), soft wrapping, line numbers,
//! syntax highlighting, error lines, `/` search, digraphs and word completion.

use crate::ascii;
use crate::highlight::{self, HEADERS, KEYWORDS, Tok, TokStyle};
use crate::theme::Theme;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::prelude::*;
use speci_local::edit::{self, Class, Syntax};
use speci_local::parser::MACROS;
use speci_local::vim::{self, Vim};
use unicode_width::UnicodeWidthChar;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    Spec,
    Data,
    /// The C# program of the Code tool.
    Csharp,
    /// No highlighting: the console input of the Code tool.
    Plain,
}

/// What the app should do after a key the editor doesn't handle itself.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Req {
    Command,
    Search,
}

#[derive(Default)]
pub struct Out {
    pub changed: bool,
    pub req: Option<Req>,
}

struct Comp {
    start: usize,
    /// Where the text inserted so far ends (a candidate replaces `start..end`).
    end: usize,
    orig: Vec<char>,
    /// (label, text to insert; `$` marks the cursor)
    cands: Vec<(String, String)>,
    i: usize,
}

struct Row {
    line: usize,
    a: usize,
    b: usize,
}

pub struct Editor {
    pub t: Vec<char>,
    pub p: usize,
    pub lang: Lang,
    pub id: u64,
    pub version: u64,
    top: usize,
    hl: Option<(u64, Vec<Tok>)>,
    /// 1-based lines to tint as errors.
    pub errors: Vec<usize>,
    pub search: Option<Vec<char>>,
    digraph: Option<Vec<char>>,
    comp: Option<Comp>,
    /// Simple mode: the other end of the selection (the cursor is one end).
    anchor: Option<usize>,
    /// Simple mode: the undo history, and whether the last key was typing.
    undo: Vec<(Vec<char>, usize)>,
    redo: Vec<(Vec<char>, usize)>,
    typing: bool,
    /// Simple mode: what Ctrl+C and Ctrl+X took.
    reg: String,
    view_h: usize,
    pub cursor_xy: Option<(u16, u16)>,
    pub hint: String,
}

/// Columns a character takes on the screen (more than one for symbols in ASCII mode).
fn cw(c: char) -> usize {
    if c == '\t' {
        2
    } else if let Some(a) = ascii::expand(c) {
        a.len()
    } else {
        c.width().unwrap_or(1).max(1)
    }
}

/// The symbol a backslash name stands for (`\in` is `∈`).
pub fn alias(name: &str) -> Option<char> {
    Some(match name {
        "in" => '∈',
        "all" | "forall" => '∀',
        "ex" | "exists" => '∃',
        "ne" | "neq" => '≠',
        "le" | "leq" => '≤',
        "ge" | "geq" => '≥',
        "not" | "neg" => '¬',
        "nd" | "ndiv" => '∤',
        _ => return None,
    })
}

/// Turn a `\name` that ends at `*p` into its symbol. True when it did.
pub fn expand_alias(t: &mut Vec<char>, p: &mut usize) -> bool {
    let end = (*p).min(t.len());
    let mut start = end;
    while start > 0 && t[start - 1].is_ascii_alphabetic() {
        start -= 1;
    }
    if start == 0 || start == end || t[start - 1] != '\\' {
        return false;
    }
    let name: String = t[start..end].iter().collect();
    let Some(symbol) = alias(&name) else {
        return false;
    };
    t.splice(start - 1..end, [symbol]);
    *p = start;
    true
}

/// The `=` just typed (before `*p`) joins a `<`, `>` or `!` in front of it into `≤`, `≥` or `≠`.
pub fn join_equals(t: &mut Vec<char>, p: &mut usize) {
    if *p < 2 {
        return;
    }
    let joined = match t[*p - 2] {
        '<' => '≤',
        '>' => '≥',
        '!' => '≠',
        _ => return,
    };
    t[*p - 2] = joined;
    t.remove(*p - 1);
    *p -= 1;
}

pub fn digraph(a: char, b: char) -> Option<char> {
    const T: &[(&str, char)] = &[
        ("(-", '∈'),
        ("FA", '∀'),
        ("TE", '∃'),
        ("!=", '≠'),
        ("=<", '≤'),
        (">=", '≥'),
        ("NO", '¬'),
        ("DI", '∤'),
        ("->", '→'),
    ];
    T.iter().find_map(|(k, c)| {
        let mut it = k.chars();
        let (x, y) = (it.next()?, it.next()?);
        ((x, y) == (a, b) || (x, y) == (b, a)).then_some(*c)
    })
}

impl Editor {
    pub fn new(lang: Lang, id: u64, text: &str) -> Self {
        Self {
            t: text.chars().collect(),
            p: 0,
            lang,
            id,
            version: 1,
            top: 0,
            hl: None,
            errors: vec![],
            search: None,
            digraph: None,
            comp: None,
            anchor: None,
            undo: vec![],
            redo: vec![],
            typing: false,
            reg: String::new(),
            view_h: 10,
            cursor_xy: None,
            hint: String::new(),
        }
    }

    pub fn text(&self) -> String {
        self.t.iter().collect()
    }

    pub fn set_text(&mut self, s: &str) {
        self.t = s.chars().collect();
        self.p = self.p.min(self.t.len());
        self.version += 1;
        self.comp = None;
        self.anchor = None;
        self.undo.clear();
        self.redo.clear();
    }

    pub const fn syntax(&self) -> Syntax {
        match self.lang {
            Lang::Spec => Syntax::Spec,
            Lang::Data => Syntax::Data,
            Lang::Csharp => Syntax::Csharp,
            Lang::Plain => Syntax::Plain,
        }
    }

    /// The selected chars `start..end` (simple mode).
    fn selection(&self) -> Option<(usize, usize)> {
        let a = self.anchor?;
        (a != self.p).then(|| (a.min(self.p), a.max(self.p)))
    }

    fn sel_pair(&self) -> edit::Sel {
        (self.anchor.unwrap_or(self.p).min(self.t.len()), self.p)
    }

    /// Delete the selection; true when there was one.
    fn delete_selection(&mut self) -> bool {
        let Some((s, e)) = self.selection() else {
            self.anchor = None;
            return false;
        };
        self.anchor = None;
        self.delete_range(s, e);
        true
    }

    /// Run a shared editing function on the selection (or the cursor).
    fn apply_edit(&mut self, f: impl FnOnce(&mut Vec<char>, edit::Sel) -> edit::Sel) {
        let before = self.t.clone();
        let sel = self.sel_pair();
        let (a, p) = f(&mut self.t, sel);
        if self.t != before {
            self.bump();
        }
        self.p = p.min(self.t.len());
        self.anchor = (a != p).then_some(a.min(self.t.len()));
    }

    /// Re-indent the selected lines, or the whole text without a selection (`=`, `:format`).
    pub fn format(&mut self) {
        let syn = self.syntax();
        self.apply_edit(|t, s| {
            if s.0 == s.1 {
                edit::format_all(t, s, syn)
            } else {
                edit::format_selection(t, s, syn)
            }
        });
    }

    // ------------------------------------------------------------ positions

    fn ls(&self, p: usize) -> usize {
        let p = p.min(self.t.len());
        self.t[..p]
            .iter()
            .rposition(|&c| c == '\n')
            .map_or(0, |i| i + 1)
    }
    fn le(&self, p: usize) -> usize {
        let p = p.min(self.t.len());
        self.t[p..]
            .iter()
            .position(|&c| c == '\n')
            .map_or(self.t.len(), |i| p + i)
    }
    pub fn line_col(&self) -> (usize, usize) {
        let s = self.ls(self.p);
        (
            self.t[..s].iter().filter(|&&c| c == '\n').count() + 1,
            self.p - s + 1,
        )
    }
    /// The text of the line the cursor is on.
    pub fn current_line(&self) -> String {
        self.t[self.ls(self.p)..self.le(self.p)].iter().collect()
    }
    pub fn n_lines(&self) -> usize {
        self.t.iter().filter(|&&c| c == '\n').count() + 1
    }

    /// Put the cursor on (line, column), both 1-based.
    pub fn goto(&mut self, line: usize, col: usize) {
        let mut s = 0;
        for _ in 1..line.max(1) {
            match self.t[s..].iter().position(|&c| c == '\n') {
                Some(i) => s += i + 1,
                None => break,
            }
        }
        let e = self.le(s);
        self.p = (s + col.max(1) - 1).min(e);
    }

    pub fn move_lines(&mut self, n: isize) {
        let s = self.ls(self.p);
        let col = self.p - s;
        let mut start = s;
        if n < 0 {
            for _ in 0..(-n) {
                if start == 0 {
                    break;
                }
                start = self.ls(start - 1);
            }
        } else {
            for _ in 0..n {
                let e = self.le(start);
                if e >= self.t.len() {
                    break;
                }
                start = e + 1;
            }
        }
        let e = self.le(start);
        self.p = (start + col).min(e);
    }

    // ------------------------------------------------------------ editing

    const fn bump(&mut self) {
        self.version += 1;
    }

    pub fn insert_str(&mut self, s: &str) {
        self.delete_selection();
        let s = s.replace("\r\n", "\n").replace('\r', "\n");
        for c in s.chars() {
            self.t.insert(self.p, c);
            self.p += 1;
        }
        self.bump();
    }

    /// Paste outside Insert mode: one undoable insertion.
    pub fn paste(&mut self, vim: &mut Vim, s: &str) {
        if vim.inserting() {
            self.insert_str(s);
            return;
        }
        vim.feed(self.id, &mut self.t, &mut self.p, 'i');
        self.insert_str(s);
        vim.escape(self.id, &mut self.t, &mut self.p);
    }

    /// `\name` before the cursor becomes its symbol (typed in the specification only).
    fn alias_here(&mut self) {
        if self.lang == Lang::Spec && expand_alias(&mut self.t, &mut self.p) {
            self.bump();
        }
    }

    fn ins(&mut self, c: char) {
        if !c.is_ascii_alphanumeric() && c != '\\' {
            self.alias_here();
        }
        self.t.insert(self.p, c);
        self.p += 1;
        if self.lang == Lang::Spec && c == '=' {
            join_equals(&mut self.t, &mut self.p);
        }
        self.bump();
    }

    fn newline(&mut self) {
        self.alias_here();
        self.delete_selection();
        let insert = edit::newline_insert(&self.t, self.p, self.p, self.syntax());
        let cursor = insert.find('$').map(|i| insert[..i].chars().count());
        let ins: Vec<char> = insert.chars().filter(|&c| c != '$').collect();
        let (at, n) = (self.p, ins.len());
        self.t.splice(at..at, ins);
        self.p = at + cursor.unwrap_or(n);
        self.bump();
    }

    /// One typed char: brackets and quotes close themselves, a selection is replaced.
    fn type_char(&mut self, c: char) {
        let syn = self.syntax();
        if syn != Syntax::Plain && matches!(c, '(' | '[' | '{' | '"' | '\'' | ')' | ']' | '}') {
            self.alias_here();
            self.apply_edit(|t, s| edit::type_char(t, s, c, syn));
            self.bump();
        } else {
            self.delete_selection();
            self.ins(c);
        }
    }

    /// Move the cursor `n` words (negative: back).
    fn word_move(&self, back: bool) -> usize {
        let t = &self.t;
        let word = |c: char| c.is_alphanumeric() || c == '_';
        let mut p = self.p;
        if back {
            while p > 0 && t[p - 1].is_whitespace() {
                p -= 1;
            }
            if p > 0 {
                let w = word(t[p - 1]);
                while p > 0 && !t[p - 1].is_whitespace() && word(t[p - 1]) == w {
                    p -= 1;
                }
            }
        } else {
            while p < t.len() && t[p].is_whitespace() {
                p += 1;
            }
            if p < t.len() {
                let w = word(t[p]);
                while p < t.len() && !t[p].is_whitespace() && word(t[p]) == w {
                    p += 1;
                }
            }
        }
        p
    }

    fn delete_range(&mut self, a: usize, b: usize) {
        if a < b {
            self.t.drain(a..b);
            self.p = a;
            self.bump();
        }
    }

    /// A key while typing. Simple mode (no Vim) adds the selection, the undo history and the
    /// shortcuts of an ordinary editor around the typing keys.
    fn insert_key(&mut self, vim: &mut Vim, k: KeyEvent) -> bool {
        if !vim.is_simple() {
            self.anchor = None;
            return self.type_key(vim, k);
        }
        let before = self.version;
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let alt = k.modifiers.contains(KeyModifiers::ALT);
        if self.shortcut(k, ctrl, alt) {
            self.typing = false;
            return self.version != before;
        }
        let plain = !ctrl && !alt;
        let run =
            plain && matches!(k.code, KeyCode::Char(c) if c != ' ') || k.code == KeyCode::Backspace;
        let point = (!(run && self.typing)).then(|| (self.t.clone(), self.p));
        self.type_key(vim, k);
        let changed = self.version != before;
        if changed {
            if let Some(point) = point {
                self.undo.push(point);
                if self.undo.len() > 500 {
                    self.undo.remove(0);
                }
            }
            self.redo.clear();
        }
        self.typing = run && changed;
        changed
    }

    /// The shortcuts and the selecting keys of simple mode. True when the key was one of them.
    fn shortcut(&mut self, k: KeyEvent, ctrl: bool, alt: bool) -> bool {
        let shift = k.modifiers.contains(KeyModifiers::SHIFT);
        let syn = self.syntax();
        match k.code {
            KeyCode::Char(c) if ctrl && !alt => match c.to_ascii_lowercase() {
                'a' => {
                    self.anchor = Some(0);
                    self.p = self.t.len();
                }
                lc @ ('c' | 'x') => {
                    let (s, e) = self.selection().unwrap_or_else(|| {
                        let s = self.ls(self.p);
                        (s, (self.le(self.p) + 1).min(self.t.len()))
                    });
                    self.reg = self.t[s..e].iter().collect();
                    self.hint = format!("{} copied", crate::clip::copy(&self.reg));
                    if lc == 'x' {
                        self.anchor = None;
                        self.delete_range(s, e);
                    }
                }
                'v' => {
                    let text = crate::clip::paste().unwrap_or_else(|| self.reg.clone());
                    self.insert_str(&text);
                }
                'z' => self.undo_redo(false),
                'y' => self.undo_redo(true),
                'd' => self.apply_edit(edit::duplicate_lines),
                'l' => {
                    let s = self.ls(self.p);
                    self.anchor = Some(s);
                    self.p = (self.le(self.p) + 1).min(self.t.len());
                }
                '/' | '_' | '7' => self.apply_edit(|t, s| edit::toggle_comment(t, s, syn)),
                _ => return false,
            },
            KeyCode::Char('/') if alt => self.apply_edit(|t, s| edit::toggle_comment(t, s, syn)),
            KeyCode::Char('f' | 'F') if alt => self.format(),
            KeyCode::Up | KeyCode::Down if alt && shift => {
                let up = k.code == KeyCode::Up;
                self.apply_edit(|t, s| {
                    let moved = edit::duplicate_lines(t, s);
                    if up { s } else { moved }
                });
            }
            KeyCode::Up | KeyCode::Down if alt => {
                let up = k.code == KeyCode::Up;
                self.apply_edit(|t, s| edit::move_lines(t, s, up).unwrap_or(s));
            }
            KeyCode::Left
            | KeyCode::Right
            | KeyCode::Up
            | KeyCode::Down
            | KeyCode::Home
            | KeyCode::End
            | KeyCode::PageUp
            | KeyCode::PageDown => self.select_move(k.code, shift, ctrl),
            _ => return false,
        }
        self.comp = None;
        true
    }

    /// An arrow key (and friends): with Shift it extends the selection.
    fn select_move(&mut self, code: KeyCode, shift: bool, ctrl: bool) {
        if !shift && let Some((s, e)) = self.selection() {
            // a plain Left or Right closes the selection at its edge
            if matches!(code, KeyCode::Left | KeyCode::Right) && !ctrl {
                self.p = if code == KeyCode::Left { s } else { e };
                self.anchor = None;
                return;
            }
        }
        if shift && self.anchor.is_none() {
            self.anchor = Some(self.p);
        }
        let page = self.view_h.saturating_sub(1).max(1) as isize;
        match code {
            KeyCode::Left if ctrl => self.p = self.word_move(true),
            KeyCode::Right if ctrl => self.p = self.word_move(false),
            KeyCode::Left => self.p = self.p.saturating_sub(1),
            KeyCode::Right => self.p = (self.p + 1).min(self.t.len()),
            KeyCode::Up => self.move_lines(-1),
            KeyCode::Down => self.move_lines(1),
            KeyCode::PageUp => self.move_lines(-page),
            KeyCode::PageDown => self.move_lines(page),
            KeyCode::Home if ctrl => self.p = 0,
            KeyCode::End if ctrl => self.p = self.t.len(),
            KeyCode::Home => {
                // the first word of the line, then the start of the line
                let s = self.ls(self.p);
                let first = (s..self.le(s))
                    .find(|&i| !matches!(self.t[i], ' ' | '\t'))
                    .unwrap_or(s);
                self.p = if self.p == first { s } else { first };
            }
            _ => self.p = self.le(self.p),
        }
        if !shift || self.anchor == Some(self.p) {
            self.anchor = None;
        }
    }

    fn undo_redo(&mut self, redo: bool) {
        let (from, to) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        let Some((t, p)) = from.pop() else {
            self.hint = format!("nothing to {}", if redo { "redo" } else { "undo" });
            return;
        };
        to.push((std::mem::replace(&mut self.t, t), self.p));
        self.p = p.min(self.t.len());
        self.anchor = None;
        self.bump();
    }

    fn type_key(&mut self, vim: &mut Vim, k: KeyEvent) -> bool {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let alt = k.modifiers.contains(KeyModifiers::ALT);
        let before = self.version;
        let completing = matches!(k.code, KeyCode::Tab | KeyCode::BackTab) && self.comp.is_some()
            || self.lang != Lang::Plain && k.code == KeyCode::Tab
            || ctrl && matches!(k.code, KeyCode::Char('n' | 'p'));
        if !completing {
            self.comp = None;
        }
        match k.code {
            KeyCode::Esc => {
                self.alias_here();
                self.anchor = None;
                self.digraph = None;
                vim.escape(self.id, &mut self.t, &mut self.p);
            }
            KeyCode::Char('[') if ctrl => {
                vim.escape(self.id, &mut self.t, &mut self.p);
            }
            KeyCode::Enter => self.newline(),
            KeyCode::Backspace | KeyCode::Char('h') if k.code == KeyCode::Backspace || ctrl => {
                if !self.delete_selection() {
                    let syn = self.syntax();
                    if let Some((_, p)) = edit::backspace(&mut self.t, (self.p, self.p), syn) {
                        self.bump();
                        self.p = p;
                    } else if self.p > 0 {
                        self.delete_range(self.p - 1, self.p);
                    }
                }
            }
            KeyCode::Delete => {
                if !self.delete_selection() && self.p < self.t.len() {
                    self.delete_range(self.p, self.p + 1);
                }
            }
            KeyCode::Char('t' | 'd') if ctrl => {
                // Vim's Insert mode: Ctrl-T indents the line, Ctrl-D takes a level off
                let (syn, out) = (self.syntax(), k.code == KeyCode::Char('d'));
                self.apply_edit(|t, s| edit::indent_lines(t, (s.1, s.1), syn, out));
            }
            KeyCode::Char('w') if ctrl => {
                let mut a = self.p;
                while a > 0 && self.t[a - 1].is_whitespace() && self.t[a - 1] != '\n' {
                    a -= 1;
                }
                while a > 0 && (self.t[a - 1].is_alphanumeric() || self.t[a - 1] == '_') {
                    a -= 1;
                }
                if a == self.p && a > 0 {
                    a -= 1;
                }
                self.delete_range(a, self.p);
            }
            KeyCode::Char('u') if ctrl => {
                let s = self.ls(self.p);
                self.delete_range(if s == self.p && s > 0 { s - 1 } else { s }, self.p);
            }
            KeyCode::Char('k') if ctrl => self.digraph = Some(vec![]),
            KeyCode::Char('n') if ctrl => {
                self.complete(true, false);
            }
            KeyCode::Char('p') if ctrl => {
                self.complete(false, false);
            }
            KeyCode::Tab => {
                let syn = self.syntax();
                if self.comp.is_some() {
                    self.complete(true, false);
                } else if edit::spans_lines(&self.t, self.sel_pair()) {
                    self.apply_edit(|t, s| edit::indent_lines(t, s, syn, false));
                } else if self.lang == Lang::Spec && expand_alias(&mut self.t, &mut self.p) {
                    self.bump();
                } else if !self.complete(true, true) {
                    // to the next indentation stop
                    self.delete_selection();
                    let col = self.p - self.ls(self.p);
                    self.insert_str(&" ".repeat(syn.unit() - col % syn.unit()));
                }
            }
            KeyCode::BackTab => {
                let syn = self.syntax();
                if self.comp.is_some() {
                    self.complete(false, false);
                } else {
                    self.apply_edit(|t, s| edit::indent_lines(t, s, syn, true));
                }
            }
            KeyCode::Left => self.p = self.p.saturating_sub(1),
            KeyCode::Right => self.p = (self.p + 1).min(self.t.len()),
            KeyCode::Up => self.move_lines(-1),
            KeyCode::Down => self.move_lines(1),
            KeyCode::Home => self.p = self.ls(self.p),
            KeyCode::End => self.p = self.le(self.p),
            KeyCode::Char(c) if alt && ('1'..='6').contains(&c) => {
                let g = ['∈', '∀', '∃', '≠', '≤', '≥'][c as usize - '1' as usize];
                self.delete_selection();
                self.ins(g);
            }
            KeyCode::Char(c) if !ctrl => {
                if let Some(mut d) = self.digraph.take() {
                    d.push(c);
                    if d.len() == 2 {
                        self.ins(digraph(d[0], d[1]).unwrap_or(d[1]));
                    } else {
                        self.digraph = Some(d);
                    }
                } else {
                    self.type_char(c);
                }
            }
            _ => {}
        }
        self.version != before
    }

    // ------------------------------------------------------------ completion

    /// What the text before the cursor could become: (label, text to insert).
    fn candidates(&self, prefix: &str, line_start: bool) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = vec![];
        let mut add = |label: String, insert: String| {
            if !out.iter().any(|o| o.0 == label) {
                out.push((label, insert));
            }
        };
        let lower = prefix.to_lowercase();
        let hit = |w: &str| w.to_lowercase().starts_with(&lower) && w.to_lowercase() != lower;
        if self.lang == Lang::Spec {
            if line_start {
                for h in HEADERS {
                    if hit(h) {
                        add(format!("{h}:"), format!("{h}:"));
                    }
                }
            }
            for (w, sym) in [
                ("forall", "∀"),
                ("exists", "∃"),
                ("leq", "≤"),
                ("geq", "≥"),
                ("neq", "≠"),
                ("elem", "∈"),
            ] {
                if hit(w) || w == lower {
                    add(sym.into(), sym.into());
                }
            }
            for m in MACROS {
                if hit(m.0) {
                    add(format!("{}(", m.0), format!("{}(", m.0));
                }
            }
            for k in KEYWORDS {
                if hit(k) {
                    add((*k).into(), (*k).into());
                }
            }
        }
        if self.lang == Lang::Csharp {
            for e in edit::csharp_entries() {
                if hit(e.label) {
                    let label = if e.class == Class::Snippet {
                        format!("{} …", e.label)
                    } else {
                        e.label.to_string()
                    };
                    add(label, e.insert.to_string());
                }
            }
        }
        // words already in the text
        let text: String = self.t.iter().collect();
        for w in edit::buffer_words(&text, 2) {
            if hit(&w) {
                add(w.clone(), w);
            }
        }
        out
    }

    /// Complete the word before the cursor; repeated calls cycle through the candidates, the
    /// last step being the text as typed. `quiet`: say nothing when there is nothing to offer.
    /// True when there was something.
    fn complete(&mut self, fwd: bool, quiet: bool) -> bool {
        if self.comp.is_none() {
            let word = |c: char| c.is_alphanumeric() || c == '_';
            let back = |dotted: bool| {
                let mut s = self.p;
                while s > 0 && (word(self.t[s - 1]) || dotted && self.t[s - 1] == '.') {
                    s -= 1;
                }
                s
            };
            // C#: `Console.Wr` completes as a whole, then just `Wr`
            let mut tries = vec![back(self.lang == Lang::Csharp), back(false)];
            tries.dedup();
            let mut found = None;
            for s in tries {
                let prefix: String = self.t[s..self.p].iter().collect();
                if prefix.is_empty() {
                    continue;
                }
                let line_start = self.t[self.ls(s)..s].iter().all(|c| c.is_whitespace());
                let cands = self.candidates(&prefix, line_start);
                if !cands.is_empty() {
                    found = Some((s, prefix, cands));
                    break;
                }
            }
            let Some((s, prefix, cands)) = found else {
                if !quiet {
                    self.hint = "no completion".into();
                }
                return false;
            };
            self.comp = Some(Comp {
                start: s,
                end: self.p,
                orig: prefix.chars().collect(),
                cands,
                i: usize::MAX,
            });
        }
        let indent = self
            .comp
            .as_ref()
            .map_or_else(String::new, |c| edit::line_indent(&self.t, c.start));
        let Some(c) = self.comp.as_mut() else {
            return false;
        };
        let n = c.cands.len() + 1; // the last slot is the text as typed
        c.i = if c.i == usize::MAX {
            if fwd { 0 } else { n - 2 }
        } else if fwd {
            (c.i + 1) % n
        } else {
            (c.i + n - 1) % n
        };
        let (word, cursor): (Vec<char>, Option<usize>) = if c.i < c.cands.len() {
            let text = edit::indent_continuations(&c.cands[c.i].1, &indent);
            let cursor = text.find('$').map(|i| text[..i].chars().count());
            (text.chars().filter(|&ch| ch != '$').collect(), cursor)
        } else {
            (c.orig.clone(), None)
        };
        self.hint = if c.i < c.cands.len() {
            format!("completion {}/{}", c.i + 1, c.cands.len())
        } else {
            String::new()
        };
        let (s, e) = (c.start, c.end);
        c.end = s + word.len();
        self.p = s + cursor.unwrap_or(word.len());
        self.t.splice(s..e, word);
        self.bump();
        true
    }

    // ------------------------------------------------------------ keys

    pub fn key(&mut self, vim: &mut Vim, k: KeyEvent) -> Out {
        let before = self.version;
        let mut out = Out::default();
        vim.set_syntax(self.syntax());
        if vim.id_is(self.id) && vim.inserting() {
            self.insert_key(vim, k);
            out.changed = self.version != before;
            return out;
        }
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let idle = !vim.pending();
        if idle {
            match (k.code, ctrl) {
                (KeyCode::Char('d'), true) | (KeyCode::PageDown, _) => {
                    self.move_lines((self.view_h / 2).max(1) as isize);
                    return out;
                }
                (KeyCode::Char('u'), true) | (KeyCode::PageUp, _) => {
                    self.move_lines(-((self.view_h / 2).max(1) as isize));
                    return out;
                }
                (KeyCode::Char('f'), true) => {
                    self.move_lines(self.view_h.saturating_sub(2).max(1) as isize);
                    return out;
                }
                (KeyCode::Char('b'), true) => {
                    self.move_lines(-(self.view_h.saturating_sub(2).max(1) as isize));
                    return out;
                }
                (KeyCode::Char('e'), true) => {
                    self.top += 1;
                    return out;
                }
                (KeyCode::Char('y'), true) => {
                    self.top = self.top.saturating_sub(1);
                    return out;
                }
                (KeyCode::Char(':'), false) if !vim.is_visual() => {
                    out.req = Some(Req::Command);
                    return out;
                }
                (KeyCode::Char('/'), false) if !vim.is_visual() => {
                    out.req = Some(Req::Search);
                    return out;
                }
                (KeyCode::Char(c @ ('n' | 'N')), false) if self.search.is_some() => {
                    self.find_next(c == 'n');
                    return out;
                }
                (KeyCode::Esc, _) => {
                    self.search = None;
                }
                (KeyCode::Char('*' | '#'), false) => self.search = None,
                _ => {}
            }
        }
        let ch = match (k.code, ctrl) {
            (KeyCode::Char('r'), true) => Some(vim::CTRL_R),
            (KeyCode::Char('['), true) | (KeyCode::Esc, _) => Some(vim::ESC),
            (KeyCode::Char('z'), true) => Some('u'),
            (KeyCode::Char(c), false) => Some(c),
            (KeyCode::Enter, _) => Some(vim::ENTER),
            (KeyCode::Backspace, _) => Some(vim::BACK),
            (KeyCode::Left, _) => Some('h'),
            (KeyCode::Right, _) => Some('l'),
            (KeyCode::Up, _) => Some('k'),
            (KeyCode::Down, _) => Some('j'),
            (KeyCode::Home, _) => Some('0'),
            (KeyCode::End, _) => Some('$'),
            (KeyCode::Delete, _) => Some('x'),
            _ => None,
        };
        if let Some(c) = ch
            && vim.feed(self.id, &mut self.t, &mut self.p, c)
        {
            self.bump();
        }
        out.changed = self.version != before;
        out
    }

    pub fn find_next(&mut self, fwd: bool) {
        let Some(pat) = self.search.clone() else {
            return;
        };
        if pat.is_empty() || self.t.len() < pat.len() {
            return;
        }
        let hits: Vec<usize> = (0..=self.t.len() - pat.len())
            .filter(|&i| self.t[i..].starts_with(&pat))
            .collect();
        let q = if fwd {
            hits.iter().find(|&&h| h > self.p).or_else(|| hits.first())
        } else {
            hits.iter()
                .rev()
                .find(|&&h| h < self.p)
                .or_else(|| hits.last())
        };
        match q {
            Some(&q) => self.p = q,
            None => self.hint = "pattern not found".into(),
        }
    }

    pub fn set_search(&mut self, pat: &str, fwd: bool) {
        let pat: Vec<char> = pat.chars().collect();
        if fwd {
            // a match under the cursor counts
            self.p = self.p.saturating_sub(1);
            if self.p == 0 && self.t.starts_with(&pat) {
                self.search = Some(pat);
                return;
            }
        }
        self.search = Some(pat);
        self.find_next(fwd);
    }

    // ------------------------------------------------------------ drawing

    fn rows(&self, w: usize) -> Vec<Row> {
        let w = w.max(2);
        let mut rows = vec![];
        let mut s = 0;
        let mut line = 0;
        loop {
            let e = self.le(s);
            let (mut a, mut acc) = (s, 0);
            for (i, &ch) in self.t.iter().enumerate().take(e).skip(s) {
                let c = cw(ch);
                if acc + c > w && i > a {
                    rows.push(Row { line, a, b: i });
                    a = i;
                    acc = 0;
                }
                acc += c;
            }
            rows.push(Row { line, a, b: e });
            if e >= self.t.len() {
                break;
            }
            s = e + 1;
            line += 1;
        }
        rows
    }

    pub fn tokens(&mut self) -> &[Tok] {
        if self.hl.as_ref().is_none_or(|(v, _)| *v != self.version) {
            let toks = match self.lang {
                Lang::Spec => highlight::spec(&self.t),
                Lang::Data => highlight::data(&self.t),
                Lang::Csharp => highlight::csharp(&self.t),
                Lang::Plain => vec![Tok::Text; self.t.len()],
            };
            self.hl = Some((self.version, toks));
        }
        self.hl
            .as_ref()
            .map_or(&[][..], |(_, toks)| toks.as_slice())
    }

    pub fn draw(&mut self, buf: &mut Buffer, area: Rect, th: &Theme, vim: &Vim, focused: bool) {
        if area.width < 6 || area.height == 0 {
            return;
        }
        let digits = self.n_lines().to_string().len().max(2);
        let gutter = digits + 2;
        let tw = (area.width as usize).saturating_sub(gutter + 1).max(2);
        self.view_h = area.height as usize;
        self.p = self.p.min(self.t.len());
        let rows = self.rows(tw);
        let cur = rows
            .iter()
            .rposition(|r| r.a <= self.p && (r.line == self.line_col().0 - 1))
            .unwrap_or(0);
        let h = area.height as usize;
        let so = 2.min(h.saturating_sub(1) / 2);
        if cur < self.top + so {
            self.top = cur.saturating_sub(so);
        }
        if cur + so >= self.top + h {
            self.top = cur + so + 1 - h;
        }
        self.top = self.top.min(rows.len().saturating_sub(1));
        let sel = if focused && vim.in_visual_of(self.id) {
            vim.visual_range(&self.t, self.p)
        } else if focused {
            self.selection()
        } else {
            None
        };
        let search = self.search.clone();
        let hits: Vec<usize> = match &search {
            Some(p) if !p.is_empty() && self.t.len() >= p.len() => (0..=self.t.len() - p.len())
                .filter(|&i| self.t[i..].starts_with(p))
                .collect(),
            _ => vec![],
        };
        let plen = search.as_ref().map_or(0, Vec::len);
        let toks: Vec<Tok> = self.tokens().to_vec();
        let (cur_line, _) = self.line_col();
        self.cursor_xy = None;
        for (ri, row) in rows.iter().enumerate().skip(self.top).take(h) {
            let y = area.y + (ri - self.top) as u16;
            let first = ri == 0 || rows[ri - 1].line != row.line;
            let err = self.errors.contains(&(row.line + 1));
            let num = if first {
                format!("{:>w$} ", row.line + 1, w = digits)
            } else {
                " ".repeat(digits + 1)
            };
            let gs = if row.line + 1 == cur_line && focused {
                Style::default().fg(th.fg).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(th.gutter)
            };
            buf.set_string(area.x, y, &num, gs);
            if err && first {
                buf.set_string(
                    area.x + digits as u16 + 1,
                    y,
                    "▌",
                    Style::default().fg(th.err),
                );
            }
            let mut x = area.x + gutter as u16;
            let line_bg = if err { Some(th.err_bg) } else { None };
            for (i, &c) in self.t.iter().enumerate().take(row.b).skip(row.a) {
                let mut st = toks.get(i).copied().unwrap_or(Tok::Text).style(th);
                if let Some(bg) = line_bg {
                    st = st.bg(bg);
                }
                if hits.iter().any(|&h| i >= h && i < h + plen) {
                    st = st.bg(th.match_bg);
                }
                if sel.is_some_and(|(s, e)| i >= s && i < e) {
                    st = st.bg(th.sel_bg);
                }
                let s: String = if c == '\t' {
                    "  ".into()
                } else {
                    ascii::expand(c).map_or_else(|| c.to_string(), str::to_string)
                };
                let w = cw(c) as u16;
                if x + w > area.x + area.width {
                    break;
                }
                buf.set_string(x, y, &s, st);
                x += w;
            }
            // a selected line break shows as one selected blank
            if let Some((s, e)) = sel
                && row.b >= s
                && row.b < e
                && x < area.x + area.width
                && row.b == self.le(row.b)
            {
                buf[(x, y)].set_bg(th.sel_bg);
            }
            if ri == cur {
                let off: usize = self.t[row.a..self.p.min(row.b).max(row.a)]
                    .iter()
                    .map(|&c| cw(c))
                    .sum();
                let cx =
                    (area.x as usize + gutter + off).min((area.x + area.width - 1) as usize) as u16;
                self.cursor_xy = Some((cx, y));
            }
        }
        if focused {
            self.draw_popup(buf, area, th);
        }
    }

    /// The completion candidates in a box under the cursor line (above it at the bottom).
    fn draw_popup(&self, buf: &mut Buffer, area: Rect, th: &Theme) {
        let (Some(c), Some((cx, cy))) = (&self.comp, self.cursor_xy) else {
            return;
        };
        let h = c.cands.len().min(6) as u16;
        if h == 0 {
            return;
        }
        let first = if c.i < c.cands.len() {
            (c.i + 1)
                .saturating_sub(h as usize)
                .min(c.cands.len() - h as usize)
        } else {
            0
        };
        let width = c
            .cands
            .iter()
            .map(|(l, _)| l.chars().count())
            .max()
            .unwrap_or(0)
            .min(40);
        let w = (width as u16 + 2).min(area.width);
        let x = cx.min((area.x + area.width).saturating_sub(w));
        let y = if cy + 1 + h <= area.y + area.height {
            cy + 1
        } else if cy >= area.y + h {
            cy - h
        } else {
            return;
        };
        for k in 0..h as usize {
            let Some((label, _)) = c.cands.get(first + k) else {
                break;
            };
            let mut st = Style::default().fg(th.fg).bg(th.sel_bg);
            if first + k == c.i {
                st = st.add_modifier(Modifier::REVERSED | Modifier::BOLD);
            }
            let text: String = format!(" {label:<width$}")
                .chars()
                .take(w as usize)
                .collect();
            buf.set_string(x, y + k as u16, text, st);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
    }
    fn typed(e: &mut Editor, v: &mut Vim, keys: &str) {
        for c in keys.chars() {
            let ev = match c {
                '⎋' => KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
                '⏎' => KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
                c => k(c),
            };
            e.key(v, ev);
        }
    }

    #[test]
    fn vim_commands_edit_the_text() {
        let mut e = Editor::new(Lang::Plain, 1, "one two\nthree\n");
        let mut v = Vim::default();
        typed(&mut e, &mut v, "dwjAx y⎋");
        assert_eq!(e.text(), "two\nthreex y\n");
        typed(&mut e, &mut v, "u");
        assert_eq!(e.text(), "two\nthree\n");
        typed(&mut e, &mut v, "ggyyp");
        assert_eq!(e.text(), "two\ntwo\nthree\n");
    }

    #[test]
    fn typing_converts_comparison_symbols() {
        let mut e = Editor::new(Lang::Spec, 1, "");
        let mut v = Vim::default();
        typed(&mut e, &mut v, "ia<=b>=c!=d⎋");
        assert_eq!(e.text(), "a≤b≥c≠d");
    }

    #[test]
    fn digraphs_and_enter_indent() {
        let mut e = Editor::new(Lang::Data, 1, "");
        let mut v = Vim::default();
        // the closing bracket comes with the opening one
        typed(&mut e, &mut v, "ia: [⏎1⎋");
        assert_eq!(e.text(), "a: [\n  1\n]");
        e.key(
            &mut v,
            KeyEvent::new(KeyCode::Char('i'), KeyModifiers::NONE),
        );
        e.key(
            &mut v,
            KeyEvent::new(KeyCode::Char('k'), KeyModifiers::CONTROL),
        );
        typed(&mut e, &mut v, "FA");
        assert!(e.text().contains('∀'));
    }

    #[test]
    fn completion_cycles_and_restores() {
        let mut e = Editor::new(Lang::Spec, 1, "Be:\nszamok∈N\nsz");
        let mut v = Vim::default();
        e.p = e.t.len();
        typed(&mut e, &mut v, "a");
        e.key(
            &mut v,
            KeyEvent::new(KeyCode::Char('n'), KeyModifiers::CONTROL),
        );
        assert!(e.text().ends_with("szamok"), "{}", e.text());
        e.key(
            &mut v,
            KeyEvent::new(KeyCode::Char('n'), KeyModifiers::CONTROL),
        );
        assert!(e.text().ends_with("\nsz"), "{}", e.text());
    }

    #[test]
    fn goto_and_search() {
        let mut e = Editor::new(Lang::Plain, 1, "ab\ncd\nab\n");
        e.goto(2, 2);
        assert_eq!(e.line_col(), (2, 2));
        e.set_search("ab", true);
        assert_eq!(e.line_col(), (3, 1));
        e.find_next(true);
        assert_eq!(e.line_col(), (1, 1));
    }
}
