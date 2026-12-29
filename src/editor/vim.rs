//! The egui side of the Vim keybindings: the keys come out of the frame's input before the
//! `TextEdit` sees them, and the cursor (or the Visual selection) goes back into its state.
//! The commands themselves are the engine's ([`crate::vim`]).

use eframe::egui::{self, Event, Id, Key, Modifiers, text::CCursor, text::CCursorRange};

use super::{cursor_of, set_cursor};
use crate::vim::{BACK, CTRL_A, CTRL_R, CTRL_X, ENTER, ESC, Vim, clamp_normal};

/// Run the keys of this frame. Call before the `TextEdit` is shown, while it has focus.
/// Insert mode leaves everything to the `TextEdit` except Escape; the other modes run the
/// keys as commands on the text and the cursor.
pub fn handle(vim: &mut Vim, ctx: &egui::Context, id: Id, text: &mut String) {
    let key = id.value();
    vim.focus(key);
    let n = text.chars().count();
    let (a, b) = cursor_of(ctx, id).unwrap_or((n, n));
    if vim.inserting() {
        let esc = ctx.input_mut(|i| {
            i.consume_key(Modifiers::NONE, Key::Escape)
                || i.consume_key(Modifiers::CTRL, Key::OpenBracket)
        });
        if esc {
            let (mut t, mut p) = (text.chars().collect::<Vec<_>>(), b);
            vim.escape(key, &mut t, &mut p);
            set_cursor(ctx, id, p);
        }
        return;
    }
    if vim.is_visual() && vim.shown() != Some((a, b)) {
        // the mouse moved the cursor
        vim.drop_visual();
    }
    let keys = take_keys(ctx);
    if !vim.is_visual() && a != b && keys.is_empty() {
        // a selection made with the mouse: leave it alone until a key comes
        return;
    }
    let mut t: Vec<char> = text.chars().collect();
    let mut p = if vim.is_visual() {
        vim.visual_cursor().unwrap_or(b)
    } else {
        b
    };
    let mut changed = false;
    for k in keys {
        changed |= vim.feed(key, &mut t, &mut p, k);
    }
    if changed {
        *text = t.iter().collect();
    }
    show(vim, ctx, id, &t, p);
}

/// Write the cursor (or the visual selection) back to the `TextEdit`.
fn show(vim: &mut Vim, ctx: &egui::Context, id: Id, t: &[char], p: usize) {
    vim.set_shown(None);
    match vim.visual_range(t, p) {
        Some((s, e)) => {
            let (pri, sec) = if p >= vim.anchor() { (e, s) } else { (s, e) };
            set_range(ctx, id, pri, sec);
            vim.set_shown(Some((s, e)));
        }
        None if vim.inserting() => set_cursor(ctx, id, p),
        None => set_cursor(ctx, id, clamp_normal(t, p)),
    }
}

/// The keys of this frame as chars, removed from the input so the `TextEdit` doesn't see them.
fn take_keys(ctx: &egui::Context) -> Vec<char> {
    ctx.input_mut(|i| {
        let mut out = vec![];
        i.events.retain(|e| match e {
            Event::Text(t) => {
                out.extend(t.chars());
                false
            }
            Event::Key {
                key,
                pressed,
                modifiers,
                ..
            } => {
                if !pressed {
                    return false;
                }
                let k = if modifiers.command || modifiers.ctrl {
                    match key {
                        Key::R => Some(CTRL_R),
                        Key::A => Some(CTRL_A),
                        Key::X => Some(CTRL_X),
                        Key::OpenBracket => Some(ESC),
                        Key::Z if modifiers.shift => Some(CTRL_R),
                        Key::Z => Some('u'),
                        _ => None,
                    }
                } else {
                    match key {
                        Key::Escape => Some(ESC),
                        Key::Enter => Some(ENTER),
                        Key::Backspace => Some(BACK),
                        Key::ArrowLeft => Some('h'),
                        Key::ArrowRight => Some('l'),
                        Key::ArrowUp => Some('k'),
                        Key::ArrowDown => Some('j'),
                        Key::Home => Some('0'),
                        Key::End => Some('$'),
                        Key::Delete => Some('x'),
                        _ => None,
                    }
                };
                out.extend(k);
                false
            }
            Event::Paste(_) | Event::Cut | Event::Ime(_) => false,
            _ => true,
        });
        out
    })
}

fn set_range(ctx: &egui::Context, id: Id, primary: usize, secondary: usize) {
    let mut state = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
    let (mut a, mut b) = (CCursor::default(), CCursor::default());
    a.index.0 = primary;
    b.index.0 = secondary;
    state.cursor.set_char_range(Some(CCursorRange {
        primary: a,
        secondary: b,
        h_pos: None,
    }));
    state.store(ctx, id);
}
