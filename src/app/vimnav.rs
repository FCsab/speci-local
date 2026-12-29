//! The Vim keys outside the text editors, so that the keyboard alone does it: `Ctrl+Alt+V`
//! switches the Vim keybindings on and off, and while they are on (and no text field has the
//! keyboard) `gt` / `gT` go to the next / previous tool and `]t` / `[t` to the next / previous
//! test case, the same keys as in the terminal version.

use super::{App, Tool};
use eframe::egui::{self, Event, Key, Modifiers};

impl Tool {
    /// The next (or previous) tool, wrapping around.
    pub const fn step(self, forward: bool) -> Self {
        match (self, forward) {
            (Self::Spec, true) | (Self::Code, false) => Self::Stuki,
            (Self::Stuki, true) => Self::Code,
            (Self::Code, true) | (Self::Stuki, false) => Self::Spec,
            (Self::Spec, false) => Self::Code,
        }
    }
}

impl App {
    /// The keys of this frame. Returns true when Vim was switched with the keyboard.
    pub(super) fn vim_keys(&mut self, ctx: &egui::Context) -> bool {
        let toggle = ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::ALT, Key::V));
        if toggle {
            self.vim_set(!self.vim);
            return true;
        }
        if !self.vim || ctx.egui_wants_keyboard_input() {
            self.vim_pending = None;
            return false;
        }
        let typed: Vec<char> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    Event::Text(t) => Some(t.chars()),
                    _ => None,
                })
                .flatten()
                .collect()
        });
        for c in typed {
            match (self.vim_pending.take(), c) {
                (Some('g'), 't') => self.tool = self.tool.step(true),
                (Some('g'), 'T') => self.tool = self.tool.step(false),
                (Some(']'), 't') => self.step_test(true),
                (Some('['), 't') => self.step_test(false),
                (_, c @ ('g' | ']' | '[')) => self.vim_pending = Some(c),
                _ => {}
            }
        }
        false
    }

    /// Switches the Vim keybindings (and forgets what the engine was in the middle of).
    pub(super) fn vim_set(&mut self, on: bool) {
        self.vim = on;
        self.vim_state.reset();
        self.vim_pending = None;
    }

    fn step_test(&mut self, forward: bool) {
        let n = self.doc.tests.len().max(1);
        self.current = if forward {
            (self.current + 1) % n
        } else {
            (self.current + n - 1) % n
        };
    }
}
