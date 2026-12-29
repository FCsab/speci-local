//! The structograms as text, for tests.

use super::model::{Kind, Node, Program};

/// The structograms as indented text: `[while i=1..n]`, `[if c]` … `[else]`, `[case c]`.
pub(crate) fn outline(p: &Program) -> String {
    fn block(nodes: &[Node], depth: usize, out: &mut String) {
        let pad = "  ".repeat(depth);
        for n in nodes {
            match &n.kind {
                Kind::Noop => out.push_str(&format!("{pad}-\n")),
                Kind::Statement(t) => {
                    let mark = if n.bg.is_some() { " (!)" } else { "" };
                    out.push_str(&format!("{pad}{}{mark}\n", t.text));
                }
                Kind::If { cond, yes, no } => {
                    out.push_str(&format!("{pad}[if {}]\n", cond.text));
                    block(yes, depth + 1, out);
                    if !(no.len() == 1 && no[0].is_noop()) {
                        out.push_str(&format!("{pad}[else]\n"));
                        block(no, depth + 1, out);
                    }
                }
                Kind::While { cond, body } => {
                    out.push_str(&format!("{pad}[while {}]\n", cond.text));
                    block(body, depth + 1, out);
                }
                Kind::Repeat { cond, body } => {
                    out.push_str(&format!("{pad}[repeat {}]\n", cond.text));
                    block(body, depth + 1, out);
                }
                Kind::Switch { cases } => {
                    for c in cases {
                        let cond = c.cond.as_ref().map_or("else", |c| &c.text);
                        out.push_str(&format!("{pad}[case {cond}]\n"));
                        block(&c.body, depth + 1, out);
                    }
                }
            }
        }
    }
    let mut s = String::new();
    for d in &p.diagrams {
        s.push_str(&format!("== {}\n", d.name.text));
        if d.show_variables {
            s.push_str(&format!("vars {}\n", d.variables.text));
        }
        block(&d.body, 0, &mut s);
        if d.show_header && d.show_return {
            s.push_str(&format!("return {}\n", d.ret.text));
        }
    }
    s
}
