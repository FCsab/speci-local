//! Code editor widget: syntax highlighting, line numbers and auto-completion.

mod complete;
mod highlight;
#[cfg(test)]
mod tests;
mod vim;

pub use crate::vim::Vim;

use crate::edit::{self, Sel, Syntax};
pub use complete::{Completion, Item, Kind, scan_symbols};
pub use highlight::{Palette, highlight_csharp, highlight_data, highlight_spec, palette};

use eframe::egui::{
    self, FontId, Id, Key, Modifiers, RichText, TextEdit, TextFormat, text::CCursor,
    text::CCursorRange, text::LayoutJob, text_edit::TextEditOutput,
};

/// Alt+digit shortcuts for the special characters, in the order of the symbol buttons.
pub const SYMBOL_KEYS: &[(Key, &str)] = &[
    (Key::Num1, "∈"),
    (Key::Num2, "∀"),
    (Key::Num3, "∃"),
    (Key::Num4, "≠"),
    (Key::Num5, "≤"),
    (Key::Num6, "≥"),
];

#[derive(Clone, Copy, PartialEq)]
pub enum Lang {
    Spec,
    Data,
    /// The C# program of the Code tab.
    Csharp,
}

impl From<Lang> for Syntax {
    fn from(l: Lang) -> Self {
        match l {
            Lang::Spec => Self::Spec,
            Lang::Data => Self::Data,
            Lang::Csharp => Self::Csharp,
        }
    }
}

fn char_to_byte(s: &str, c: usize) -> usize {
    s.char_indices().nth(c).map(|(i, _)| i).unwrap_or(s.len())
}

/// Replace chars `a..b` with `insert` (honouring the `$` cursor marker) and move the cursor.
pub fn replace(ctx: &egui::Context, id: Id, text: &mut String, a: usize, b: usize, insert: &str) {
    let cursor_off = insert.find('$').map(|i| insert[..i].chars().count());
    let insert = insert.replace('$', "");
    let (ba, bb) = (char_to_byte(text, a), char_to_byte(text, b));
    text.replace_range(ba..bb, &insert);
    let pos = a + cursor_off.unwrap_or(insert.chars().count());
    set_cursor(ctx, id, pos);
}

pub fn set_cursor(ctx: &egui::Context, id: Id, pos: usize) {
    let mut state = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
    let mut cur = CCursor::default();
    cur.index.0 = pos;
    state.cursor.set_char_range(Some(CCursorRange::one(cur)));
    state.store(ctx, id);
    ctx.memory_mut(|m| m.request_focus(id));
}

/// Select `anchor..cursor` (the cursor is the end that moves).
pub fn set_selection(ctx: &egui::Context, id: Id, (anchor, cursor): Sel) {
    let mut state = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
    let (mut a, mut c) = (CCursor::default(), CCursor::default());
    a.index.0 = anchor;
    c.index.0 = cursor;
    state.cursor.set_char_range(Some(CCursorRange {
        primary: c,
        secondary: a,
        h_pos: None,
    }));
    state.store(ctx, id);
    ctx.memory_mut(|m| m.request_focus(id));
}

pub fn cursor_of(ctx: &egui::Context, id: Id) -> Option<(usize, usize)> {
    let s = egui::text_edit::TextEditState::load(ctx, id)?;
    let r = s.cursor.char_range()?.as_sorted_char_range();
    Some((r.start.0, r.end.0))
}

/// A code editor with line numbers, highlighting and completion.
/// With `vim`, the Vim keybindings are on.
#[allow(clippy::too_many_arguments)]
pub fn code_editor(
    ui: &mut egui::Ui,
    id: Id,
    text: &mut String,
    lang: Lang,
    symbols: &[Item],
    errors: &[usize],
    comp: &mut Completion,
    hint: &str,
    mut vim: Option<&mut Vim>,
) {
    let p = palette(ui.visuals().dark_mode);
    let font = egui::TextStyle::Monospace.resolve(ui.style());
    let focused = ui.memory(|m| m.has_focus(id));
    if comp.owner == Some(id) && !focused {
        comp.items.clear();
    }
    // Vim Normal / Visual mode: keys are commands, not text
    let commands = |v: &Option<&mut Vim>| v.as_ref().is_some_and(|v| !v.inserting());
    let open = focused && !commands(&vim) && comp.is_open_for(id);

    // keys must be taken before the TextEdit sees them
    if open {
        popup_keys(ui, id, text, comp);
    }
    let syntax = Syntax::from(lang);
    if focused && let Some(v) = vim.as_deref_mut() {
        v.set_syntax(syntax);
        vim::handle(v, ui.ctx(), id, text);
    }
    let vim_cmd = commands(&vim);
    if focused && vim_cmd && comp.owner == Some(id) {
        comp.items.clear();
    }
    if focused && !vim_cmd {
        // Alt+1 … Alt+6 insert ∈ ∀ ∃ ≠ ≤ ≥ (the order of the symbol buttons)
        if lang == Lang::Spec
            && let Some(sym) = symbol_key(ui)
        {
            replace_selection(ui.ctx(), id, text, sym);
            comp.items.clear();
        }
        // `<=`, `>=` and `!=` typed by hand become ≤ ≥ ≠
        if lang == Lang::Spec
            && let Some((a, b)) = cursor_of(ui.ctx(), id)
            && a == b
            && let Some(sym) = match a.checked_sub(1).and_then(|p| text.chars().nth(p)) {
                Some('<') => Some("≤"),
                Some('>') => Some("≥"),
                Some('!') => Some("≠"),
                _ => None,
            }
            && ui.input_mut(|i| {
                let n = i.events.len();
                i.events
                    .retain(|e| !matches!(e, egui::Event::Text(t) if t == "="));
                n != i.events.len()
            })
        {
            replace(ui.ctx(), id, text, a - 1, a, sym);
        }
        // an IDE's typing aids: batch indent, comments, line moves, auto-closing brackets, …
        if edit_keys(ui, id, text, syntax, open) {
            comp.items.clear();
        }
    }

    // with Vim, Escape leaves Insert mode instead of the editor
    let keep_escape = open || vim.is_some();
    let out = text_area(ui, id, text, lang, errors, hint, keep_escape, &p, &font);

    if vim_cmd && out.response.has_focus() {
        let at = vim.as_ref().and_then(|v| v.visual_cursor()).or_else(|| {
            out.cursor_range
                .filter(|r| r.primary == r.secondary)
                .map(|r| r.primary.index.0)
        });
        if let Some(at) = at {
            block_cursor(ui, &out, at, &font, p.text);
        }
    }

    // update the suggestion list after typing
    if out.response.has_focus()
        && !vim_cmd
        && let Some(r) = out.cursor_range
    {
        let changed = out.response.changed();
        comp.update(id, text, r.primary.index.0, changed, lang, symbols);
    }
    // popup under the cursor (also on the frame a click moved focus away from the editor)
    if (focused || out.response.has_focus()) && comp.is_open_for(id) {
        let cursor = out.cursor_range.map(|r| r.primary).or_else(|| {
            cursor_of(ui.ctx(), id).map(|c| CCursor {
                index: egui::text::CharIndex(c.1),
                ..Default::default()
            })
        });
        if let Some(cursor) = cursor
            && let Some(it) = popup(ui, id, comp, &out, cursor, &p, &font)
        {
            let insert = insert_text(text, comp.start, &it.insert);
            replace(ui.ctx(), id, text, comp.start, cursor.index.0, &insert);
            comp.items.clear();
        }
    }
}

/// Vim's block cursor over the character at `at`.
fn block_cursor(
    ui: &egui::Ui,
    out: &TextEditOutput,
    at: usize,
    font: &FontId,
    color: egui::Color32,
) {
    let cur = |i: usize| {
        let mut c = CCursor::default();
        c.index.0 = i;
        out.galley.pos_from_cursor(c)
    };
    let here = cur(at);
    let next = cur(at + 1);
    let w = if (next.top() - here.top()).abs() < 1.0 && next.left() > here.left() {
        next.left() - here.left()
    } else {
        font.size * 0.6
    };
    let rect = egui::Rect::from_min_size(here.min, egui::vec2(w, here.height()))
        .translate(out.galley_pos.to_vec2());
    ui.painter()
        .rect_filled(rect, 1.0, color.gamma_multiply(0.35));
}

fn replace_selection(ctx: &egui::Context, id: Id, text: &mut String, s: &str) {
    let n = text.chars().count();
    let (a, b) = cursor_of(ctx, id).unwrap_or((n, n));
    replace(ctx, id, text, a, b, s);
}

/// The editing shortcuts of an ordinary editor (also used in Vim's Insert mode). Returns true
/// when one of them changed the text.
///
/// - Tab on several selected lines indents them all, Shift+Tab takes one level off;
///   Tab elsewhere moves to the next indentation stop (real tabs are invalid in YAML)
/// - Enter keeps the indentation and opens blocks; typing a bracket or quote closes it, and
///   Backspace removes an empty pair or one indentation level
/// - Ctrl+/ comments lines, Alt+↑/↓ moves them, Alt+Shift+↑/↓ copies them
/// - Alt+Shift+F re-indents the selected lines (all of them without a selection)
fn edit_keys(ui: &egui::Ui, id: Id, text: &mut String, syn: Syntax, popup: bool) -> bool {
    let n = text.chars().count();
    let (a, b) = cursor_of(ui.ctx(), id).unwrap_or((n, n));
    let mut t: Vec<char> = text.chars().collect();
    let sel: Sel = (a.min(n), b.min(n));
    let alt_shift = Modifiers::ALT | Modifiers::SHIFT;
    let out: Option<(Vec<char>, Sel)> = ui.input_mut(|i| {
        let mut t2 = t.clone();
        if i.consume_key(Modifiers::SHIFT, Key::Tab) {
            let s = edit::indent_lines(&mut t2, sel, syn, true);
            return Some((t2, s));
        }
        if !popup && i.consume_key(Modifiers::NONE, Key::Tab) {
            let s = if edit::spans_lines(&t2, sel) {
                edit::indent_lines(&mut t2, sel, syn, false)
            } else {
                let col = sel.0
                    - t2[..sel.0]
                        .iter()
                        .rposition(|&c| c == '\n')
                        .map_or(0, |p| p + 1);
                let unit = syn.unit();
                let pad = vec![' '; unit - col % unit];
                let at = sel.0.min(sel.1);
                t2.splice(at..sel.0.max(sel.1), pad.iter().copied());
                (at + pad.len(), at + pad.len())
            };
            return Some((t2, s));
        }
        if i.consume_key(Modifiers::COMMAND, Key::Slash) {
            let s = edit::toggle_comment(&mut t2, sel, syn);
            return Some((t2, s));
        }
        if i.consume_key(alt_shift, Key::F) {
            let s = if sel.0 == sel.1 {
                edit::format_all(&mut t2, sel, syn)
            } else {
                edit::format_selection(&mut t2, sel, syn)
            };
            return Some((t2, s));
        }
        if i.consume_key(alt_shift, Key::ArrowDown) {
            let s = edit::duplicate_lines(&mut t2, sel);
            return Some((t2, s));
        }
        if i.consume_key(alt_shift, Key::ArrowUp) {
            edit::duplicate_lines(&mut t2, sel);
            return Some((t2, sel));
        }
        for (key, up) in [(Key::ArrowUp, true), (Key::ArrowDown, false)] {
            if i.consume_key(Modifiers::ALT, key) {
                return edit::move_lines(&mut t2, sel, up).map(|s| (t2, s));
            }
        }
        if !popup && i.consume_key(Modifiers::NONE, Key::Enter) {
            let insert = edit::newline_insert(&t2, sel.0.min(sel.1), sel.0.max(sel.1), syn);
            let at = sel.0.min(sel.1);
            let cursor = insert.find('$').map(|p| insert[..p].chars().count());
            let ins: Vec<char> = insert.chars().filter(|&c| c != '$').collect();
            let len = ins.len();
            t2.splice(at..sel.0.max(sel.1), ins);
            let p = at + cursor.unwrap_or(len);
            return Some((t2, (p, p)));
        }
        if i.key_pressed(Key::Backspace)
            && i.modifiers.is_none()
            && let Some(s) = edit::backspace(&mut t2, sel, syn)
        {
            i.consume_key(Modifiers::NONE, Key::Backspace);
            return Some((t2, s));
        }
        // a single typed bracket or quote
        let typed: Vec<&String> = i
            .events
            .iter()
            .filter_map(|e| match e {
                egui::Event::Text(s) => Some(s),
                _ => None,
            })
            .collect();
        let c = match typed.as_slice() {
            [s] if s.chars().count() == 1 => s.chars().next(),
            _ => None,
        };
        if let Some(c) = c
            && matches!(c, '(' | '[' | '{' | '"' | '\'' | ')' | ']' | '}')
            && syn != Syntax::Plain
        {
            i.events
                .retain(|e| !matches!(e, egui::Event::Text(s) if s.chars().count() == 1));
            let s = edit::type_char(&mut t2, sel, c, syn);
            return Some((t2, s));
        }
        None
    });
    let Some((new, s)) = out else {
        return false;
    };
    let changed = new != t;
    t = new;
    if changed {
        *text = t.iter().collect();
    }
    set_selection(ui.ctx(), id, s);
    changed
}

/// What a completion inserts: its continuation lines take the indentation of the line.
fn insert_text(text: &str, start: usize, insert: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    edit::indent_continuations(insert, &edit::line_indent(&chars, start))
}

fn popup_keys(ui: &egui::Ui, id: Id, text: &mut String, comp: &mut Completion) {
    let mut accept: Option<Item> = None;
    ui.input_mut(|i| {
        let n = comp.items.len();
        if i.consume_key(Modifiers::NONE, Key::ArrowDown) {
            comp.sel = (comp.sel + 1) % n;
        }
        if i.consume_key(Modifiers::NONE, Key::ArrowUp) {
            comp.sel = (comp.sel + n - 1) % n;
        }
        if i.consume_key(Modifiers::NONE, Key::Tab) || i.consume_key(Modifiers::NONE, Key::Enter) {
            accept = comp.items.get(comp.sel).cloned();
        }
        if i.consume_key(Modifiers::NONE, Key::Escape) {
            comp.items.clear();
        }
    });
    if let Some(it) = accept {
        let cur = cursor_of(ui.ctx(), id).map_or(comp.start, |c| c.1);
        let insert = insert_text(text, comp.start, &it.insert);
        replace(ui.ctx(), id, text, comp.start, cur, &insert);
        comp.items.clear();
    }
}

fn symbol_key(ui: &egui::Ui) -> Option<&'static str> {
    ui.input_mut(|i| {
        let hit = SYMBOL_KEYS
            .iter()
            .find(|(k, _)| i.consume_key(Modifiers::ALT, *k))
            .map(|(_, s)| *s);
        if hit.is_some() {
            // some platforms also send the key as typed text: the digit, or on macOS
            // the Option-layer character (Option+1 is ¡)
            i.events
                .retain(|e| !matches!(e, egui::Event::Text(t) if t.chars().count() == 1));
        }
        hit
    })
}

#[allow(clippy::too_many_arguments)]
fn text_area(
    ui: &mut egui::Ui,
    id: Id,
    text: &mut String,
    lang: Lang,
    errors: &[usize],
    hint: &str,
    keep_escape: bool,
    p: &Palette,
    font: &FontId,
) -> TextEditOutput {
    let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, _wrap: f32| {
        let mut job = match lang {
            Lang::Spec => highlight_spec(buf.as_str(), font.clone(), p, errors),
            Lang::Data => highlight_data(buf.as_str(), font.clone(), p, errors),
            Lang::Csharp => highlight_csharp(buf.as_str(), font.clone(), p, errors),
        };
        job.wrap.max_width = f32::INFINITY;
        ui.painter().layout_job(job)
    };
    let lines = text.split('\n').count().max(1);
    ui.horizontal_top(|ui| {
        // line-number gutter, painted after layout from the galley's own row positions
        let digits = lines.to_string().len().max(2) as f32;
        let gutter_w = digits * font.size * 0.62 + 10.0;
        let (gutter, _) = ui.allocate_exact_size(egui::vec2(gutter_w, 0.0), egui::Sense::hover());
        let gutter_x = gutter.right() - 4.0;
        let out = TextEdit::multiline(text)
            .id(id)
            .code_editor()
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::symmetric(6, 6))
            .hint_text(RichText::new(hint).font(font.clone()))
            .desired_width(f32::INFINITY)
            .desired_rows(lines.max(20))
            .layouter(&mut layouter)
            // keep focus on Escape while the popup is open (Escape closes it) or with Vim
            .event_filter(egui::EventFilter {
                tab: true,
                horizontal_arrows: true,
                vertical_arrows: true,
                escape: keep_escape,
            })
            .show(ui);
        let name = match lang {
            Lang::Spec => "Specification editor",
            Lang::Data => "Test case editor",
            Lang::Csharp => "C# editor",
        };
        let _ = out.response.response.clone().accessible_name(name);
        let mut line = 1;
        let mut new_line = true;
        for row in &out.galley.rows {
            if new_line {
                let pos = egui::pos2(gutter_x, out.galley_pos.y + row.pos.y);
                ui.painter().text(
                    pos,
                    egui::Align2::RIGHT_TOP,
                    line.to_string(),
                    font.clone(),
                    p.gutter,
                );
                line += 1;
            }
            new_line = row.ends_with_newline;
        }
        out
    })
    .inner
}

fn popup(
    ui: &egui::Ui,
    id: Id,
    comp: &Completion,
    out: &TextEditOutput,
    cursor: CCursor,
    p: &Palette,
    font: &FontId,
) -> Option<Item> {
    let rect = out
        .galley
        .pos_from_cursor(cursor)
        .translate(out.galley_pos.to_vec2());
    let mut clicked = None;
    egui::Area::new(id.with("completion"))
        .order(egui::Order::Foreground)
        .fixed_pos(rect.left_bottom() + egui::vec2(0.0, 2.0))
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for (k, it) in comp.items.iter().enumerate() {
                    let color = match it.kind {
                        Kind::Header => p.header,
                        Kind::Macro => p.macro_,
                        Kind::Keyword => p.keyword,
                        Kind::Var => p.text,
                        Kind::Type => p.ty,
                        Kind::Func => p.func,
                    };
                    let mut job = LayoutJob::default();
                    job.append(&it.label, 0.0, TextFormat::simple(font.clone(), color));
                    if !it.detail.is_empty() {
                        let small = FontId::new(font.size * 0.8, egui::FontFamily::Proportional);
                        job.append(
                            &format!("   {}", it.detail),
                            0.0,
                            TextFormat::simple(small, p.comment),
                        );
                    }
                    let resp = ui.add(
                        egui::Button::selectable(k == comp.sel, job)
                            .min_size(egui::vec2(220.0, 0.0)),
                    );
                    if resp.clicked() {
                        clicked = Some(it.clone());
                    }
                }
                ui.label(
                    RichText::new("↑↓ choose · Tab/Enter insert · Esc close")
                        .small()
                        .color(p.comment),
                );
            });
        });
    clicked
}
