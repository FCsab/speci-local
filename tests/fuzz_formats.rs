#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Fuzzing and property tests for everything around the evaluator: the C# importer, the `.sp`
//! project files, the clipboard lines and links, the reduction tables, and the arithmetic of
//! the evaluator itself (checked against Rust's own integer arithmetic).
//!
//! Like `fuzz.rs` the generator is a small fixed-seed xorshift, so a failure is reproducible;
//! `FUZZ_ROUNDS` raises the number of rounds (default 150).

use speci_local::convert::{self, Op};
use speci_local::file::{self, Doc};
use speci_local::stuki::format as stformat;
use speci_local::stuki::from_csharp::from_csharp;
use speci_local::stuki::model::Program;
use speci_local::{parse, run_test};
use std::panic::{AssertUnwindSafe, catch_unwind};

const SPEC: &str = "In: n∈N, nums∈Z[1..n]\nOut: ind∈N\nPre: ∃i∈[1..n]:(nums[i] mod 2 = 1)\nPost: ind=SELECT(i>=1, nums[i] mod 2 = 1) and n=n";
const TEST: &str = "n: 3\nnums: [2, 4, 7]\nind: 3";

const CSHARP: &[&str] = &[
    "using System;\nclass P {\n    static int Fib(int n) {\n        int a = 0, b = 1;\n        for (int i = 0; i < n; i++) { int t = a + b; a = b; b = t; }\n        return a;\n    }\n    static void Main() { Console.WriteLine(Fib(10)); }\n}",
    "int n = int.Parse(Console.ReadLine());\nint s = 0;\nwhile (n > 0) { s += n % 10; n /= 10; }\nif (s > 5) { Console.WriteLine(s); } else { Console.WriteLine(-1); }",
    "string w = \"héllo\"; // é\nint c = 0;\nforeach (char ch in w) { switch (ch) { case 'l': c++; break; default: break; } }\nConsole.WriteLine($\"{c} of {w.Length}\");",
    "static bool Prime(int x) {\n    if (x < 2) return false;\n    for (int d = 2; d * d <= x; d++) if (x % d == 0) return false;\n    return true;\n}\nstatic void Main() {\n    int[] a = new int[5];\n    for (int i = 0; i < a.Length; i++) a[i] = i * i;\n    do { a[0]++; } while (a[0] < 3 && !Prime(a[1]));\n}",
];

const CS_PIECES: &[&str] = &[
    "{",
    "}",
    "(",
    ")",
    "[",
    "]",
    ";",
    ",",
    "\"",
    "'",
    "//",
    "/*",
    "*/",
    "\n",
    " ",
    "if",
    "else",
    "for",
    "while",
    "do",
    "switch",
    "case",
    "default:",
    "return",
    "int",
    "string",
    "new ",
    "=>",
    "++",
    "--",
    "?",
    ":",
    "\\",
    "@\"",
    "$\"",
    "{{",
    "}}",
    "0x",
    "1e",
    "\u{0}",
    "é",
    "class ",
    "static ",
    "void ",
    "Main",
    "break;",
    "continue;",
    "=",
    "==",
    "&&",
    "||",
    "!",
    "<",
    ">",
    "9223372036854775808",
    "'\\u00",
    "#region",
];

const SP_PIECES: &[&str] = &[
    "/*",
    "*/",
    "\n",
    "\r\n",
    "\u{feff}",
    "// speci-local: ",
    "{",
    "}",
    "\"",
    "\\",
    "SPECI1:",
    "STUKI1:",
    "---",
    "Title:",
    "Fn:",
    "Post:",
    "[",
    "]",
    "\u{0}",
    "é",
    "∀",
    "*\\/",
    "{\"",
    "\"diagrams\":",
    "null",
];

/// How Rust compares two numbers.
type Cmp = fn(i64, i64) -> bool;

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }

    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len())]
    }

    fn i64(&mut self) -> i64 {
        // mostly small values, sometimes the extremes where the overflow checks matter
        match self.below(8) {
            0 => i64::MAX - self.below(3) as i64,
            1 => i64::MIN + self.below(3) as i64,
            2 => (self.0 as i64) >> self.below(40),
            _ => self.below(2001) as i64 - 1000,
        }
    }
}

/// Small damages of the kind a text goes through while it is edited.
fn damage(text: &str, pieces: &[&str], rng: &mut Rng) -> String {
    let mut chars: Vec<char> = text.chars().collect();
    for _ in 0..=rng.below(4) {
        let at = rng.below(chars.len() + 1);
        match rng.below(5) {
            0 if at < chars.len() => {
                chars.remove(at);
            }
            1 => {
                let end = (at + rng.below(15)).min(chars.len());
                chars.drain(at..end);
            }
            2 => chars.truncate(at),
            3 => {
                let end = (at + rng.below(25)).min(chars.len());
                let copy: Vec<char> = chars[at..end].to_vec();
                chars.splice(at..at, copy);
            }
            _ => {
                let piece = rng.pick(pieces);
                chars.splice(at..at, piece.chars());
            }
        }
    }
    chars.into_iter().collect()
}

fn rounds() -> usize {
    std::env::var("FUZZ_ROUNDS")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(150)
}

/// Run `f` on a thread with the stack of the evaluator, and report the input of a panic.
fn never_panics<F>(label: &'static str, f: F)
where
    F: FnOnce(&mut dyn FnMut(&str, &mut dyn FnMut())) + Send + 'static,
{
    std::thread::Builder::new()
        .stack_size(speci_local::eval::EVAL_STACK)
        .spawn(move || {
            let mut guard = |input: &str, body: &mut dyn FnMut()| {
                assert!(
                    catch_unwind(AssertUnwindSafe(body)).is_ok(),
                    "{label} panicked on:\n{input}"
                );
            };
            f(&mut guard);
        })
        .expect("a thread")
        .join()
        .unwrap_or_else(|e| std::panic::resume_unwind(e));
}

fn project_text() -> String {
    let doc = Doc {
        title: "Fuzz".into(),
        spec: SPEC.into(),
        tests: vec![TEST.into(), "n: 1\nnums: [1]\nind: 1".into()],
    };
    file::to_project(&doc, &Program::default(), "int x = 1;")
}

// ---------------------------------------------------------------------------------- C#

#[test]
fn damaged_csharp_never_panics() {
    never_panics("the C# importer", |guard| {
        let mut rng = Rng(0xC5_4A_12_77_0B_9D_31_E5);
        for round in 0..rounds() {
            for source in CSHARP {
                let text = if round == 0 {
                    source.to_string()
                } else {
                    damage(source, CS_PIECES, &mut rng)
                };
                guard(&text, &mut || {
                    if let Ok(done) = from_csharp(&text) {
                        // what was imported can be written and read back
                        let json = stformat::to_st(&done.program);
                        let again = stformat::from_st(&json).expect("our own output reads back");
                        assert!(
                            again.content_is(&done.program.content()),
                            "a structogram changed on a round trip through its file format"
                        );
                    }
                });
            }
        }
    });
}

#[test]
fn every_prefix_of_a_csharp_program_is_handled() {
    never_panics("the C# importer", |guard| {
        for source in CSHARP {
            for (end, _) in source.char_indices().chain([(source.len(), ' ')]) {
                let text = &source[..end];
                guard(text, &mut || {
                    let _ = from_csharp(text);
                });
            }
        }
    });
}

// ----------------------------------------------------------------------- project files

#[test]
fn damaged_project_files_never_panic() {
    let original = project_text();
    never_panics("reading a project file", move |guard| {
        let mut rng = Rng(0x51_A9_E0_3C_77_D2_48_0F);
        for _ in 0..rounds() * 4 {
            let text = damage(&original, SP_PIECES, &mut rng);
            guard(&text, &mut || {
                let _ = file::from_project(&text);
                let _ = file::from_sp(&text);
                let _ = file::code_of(&text);
                let _ = file::code_settings_of(&text);
                let _ = file::from_clipboard(&text);
            });
        }
    });
}

#[test]
fn a_project_survives_saving_and_loading() {
    let text = project_text();
    let project = file::from_project(&text).expect("a project we wrote reads back");
    assert_eq!(project.doc.title, "Fuzz");
    assert_eq!(project.doc.spec.trim(), SPEC);
    assert_eq!(project.doc.tests.len(), 2);
    assert_eq!(project.code.as_deref().map(str::trim), Some("int x = 1;"));
    // and saving what was read gives the same file
    let stuki = project.stuki.unwrap_or_default();
    let code = project.code.unwrap_or_default();
    assert_eq!(file::to_project(&project.doc, &stuki, &code), text);
}

#[test]
fn saving_a_document_is_a_fixed_point() {
    never_panics("saving a document", |guard| {
        let mut rng = Rng(0x7E_12_90_AB_4C_D3_05_66);
        let junk = [
            "*/", "/*", "\n", "\r\n", " ", "é", "{", "}", "Title:", "\t", "∀", "\"", "\\",
        ];
        for _ in 0..rounds() * 4 {
            let random_text =
                |rng: &mut Rng| -> String { (0..rng.below(8)).map(|_| rng.pick(&junk)).collect() };
            let doc = Doc {
                title: random_text(&mut rng).replace(['\r', '\n'], " "),
                spec: random_text(&mut rng),
                tests: (0..rng.below(4)).map(|_| random_text(&mut rng)).collect(),
            };
            let shown = format!("{doc:?}");
            guard(&shown, &mut || {
                // the first save may normalise (line endings, blanks around the text); after
                // that, saving and loading must not change the file any more
                let once = file::to_sp(&file::from_sp(&file::to_sp(&doc)));
                let twice = file::to_sp(&file::from_sp(&once));
                assert_eq!(once, twice, "saving and loading changed a saved file");
            });
        }
    });
}

// ------------------------------------------------------------------------- conversions

#[test]
fn damaged_clipboard_lines_and_links_never_panic() {
    let doc = Doc {
        title: String::new(),
        spec: SPEC.into(),
        tests: vec![TEST.into()],
    };
    let line = file::to_compact(&doc, &Program::default());
    let link = convert::run(Op::ToUrl, &line)
        .expect("a line becomes a link")
        .text;
    assert!(convert::is_link(&link) && convert::is_line(&line));
    let seeds = [line, link, CSHARP[0].to_string(), CSHARP[1].to_string()];
    never_panics("the converters", move |guard| {
        let mut rng = Rng(0x13_37_C0_DE_BA_5E_0F_F1);
        let extra = [
            "SPECI1:", "STUKI1:", "?data=", "https://", "=", "%", "-", "_", " ", "\n", "A",
        ];
        for _ in 0..rounds() {
            for seed in &seeds {
                let text = damage(seed, &extra, &mut rng);
                guard(&text, &mut || {
                    for op in Op::ALL {
                        let _ = convert::run(op, &text);
                    }
                    let _ = convert::is_link(&text);
                    let _ = convert::is_line(&text);
                });
            }
        }
    });
}

#[test]
fn a_clipboard_line_and_its_link_convert_back_and_forth() {
    let doc = Doc {
        title: String::new(),
        spec: SPEC.into(),
        tests: vec![TEST.into()],
    };
    let line = file::to_compact(&doc, &Program::default());
    let link = convert::run(Op::ToUrl, &line).expect("to a link").text;
    let back = convert::run(Op::ToLine, &link).expect("to a line").text;
    assert_eq!(back.trim(), line.trim());
    let content = convert::run(Op::Decode, &link)
        .expect("to the content")
        .text;
    assert!(
        content.contains("Post:"),
        "the decoded text is the specification"
    );
}

#[test]
fn random_text_after_a_prefix_is_an_error_not_a_panic() {
    let mut rng = Rng(0xAB_CD_EF_01_23_45_67_89);
    let alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_+/= \n€é";
    let chars: Vec<char> = alphabet.chars().collect();
    for _ in 0..rounds() * 4 {
        let body: String = (0..rng.below(200))
            .map(|_| chars[rng.below(chars.len())])
            .collect();
        for prefix in ["SPECI1:", "STUKI1:", ""] {
            let text = format!("{prefix}{body}");
            for op in Op::ALL {
                let _ = convert::run(op, &text);
            }
            let _ = file::from_clipboard(&text);
        }
    }
}

// ------------------------------------------------------------------- reduction tables

#[test]
fn applying_a_reduction_table_twice_changes_nothing_more() {
    let block = format!("{}\na | b\n1 | 2\n*/", speci_local::reduction::MARK);
    never_panics("the reduction table", move |guard| {
        let mut rng = Rng(0x0D_15_EA_5E_00_BA_BE_01);
        let extra = ["//", "/*", "*/", "\n", " ", "REDUCTION", "|", "Post:"];
        for _ in 0..rounds() * 2 {
            let spec = damage(SPEC, &extra, &mut rng);
            guard(&spec, &mut || {
                let once = speci_local::reduction::apply(&spec, &block);
                let twice = speci_local::reduction::apply(&once, &block);
                assert_eq!(once, twice, "the table was doubled");
            });
        }
    });
}

// ------------------------------------------------------------------ missing blocks

#[test]
fn a_specification_without_its_conditions_is_reported() {
    for text in [
        "In: n∈N\nOut: m∈N\nPost: m=n",
        "In: n∈N\nOut: m∈N\nPre: n>0",
        "In: n∈N\nOut: m∈N",
        "",
    ] {
        let diags = parse(text).expect_err(text);
        assert!(!diags.is_empty(), "no message for {text:?}");
    }
}

// ------------------------------------------------------------- arithmetic vs. Rust

/// Is `a op b` (with the evaluator's own checks) what Rust computes? `None` where the
/// evaluator has to refuse (overflow, division by zero).
fn rust_result(op: &str, a: i64, b: i64) -> Option<i64> {
    match op {
        "+" => a.checked_add(b),
        "-" => a.checked_sub(b),
        "*" => a.checked_mul(b),
        "div" if a >= 0 && b > 0 => Some(a / b),
        "mod" if a >= 0 && b > 0 => Some(a % b),
        _ => None,
    }
}

fn arithmetic_verdict(op: &str, a: i64, b: i64, claimed: i64) -> bool {
    let spec = format!("In: a∈Z, b∈Z\nOut: r∈Z\nPre: -\nPost: r=a {op} b");
    let parsed = parse(&spec).expect("a valid specification");
    let outcome = run_test(&parsed, &format!("a: {a}\nb: {b}\nr: {claimed}"));
    assert!(
        outcome.pass || !outcome.diags.is_empty(),
        "failed without a message: a {op} b with a={a}, b={b}"
    );
    outcome.pass
}

#[test]
fn the_evaluator_agrees_with_rust_on_integer_arithmetic() {
    never_panics("the arithmetic", |guard| {
        let mut rng = Rng(0x2545_F491_4F6C_DD1D);
        let ops = ["+", "-", "*", "div", "mod"];
        for _ in 0..rounds() * 4 {
            let op = rng.pick(&ops);
            let (a, b) = (rng.i64(), rng.i64());
            let shown = format!("{a} {op} {b}");
            guard(&shown, &mut || match rust_result(op, a, b) {
                Some(r) => {
                    assert!(
                        arithmetic_verdict(op, a, b, r),
                        "{a} {op} {b} should be {r}"
                    );
                    if let Some(wrong) = r.checked_add(1) {
                        assert!(
                            !arithmetic_verdict(op, a, b, wrong),
                            "{a} {op} {b} is not {wrong}"
                        );
                    }
                }
                // overflow, a zero divisor, … : whatever the verdict, it must not panic;
                // the claimed result can only be wrong, so it must not pass
                None if matches!(op, "+" | "-" | "*") => {
                    assert!(
                        !arithmetic_verdict(op, a, b, a.wrapping_add(b)),
                        "{a} {op} {b} overflows but passed"
                    );
                }
                None => {
                    let _ = arithmetic_verdict(op, a, b, 0);
                }
            });
        }
    });
}

#[test]
fn comparisons_agree_with_rust() {
    never_panics("the comparisons", |guard| {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        let ops: [(&str, Cmp); 6] = [
            ("=", |a, b| a == b),
            ("!=", |a, b| a != b),
            ("<", |a, b| a < b),
            (">", |a, b| a > b),
            ("<=", |a, b| a <= b),
            (">=", |a, b| a >= b),
        ];
        for _ in 0..rounds() * 4 {
            let (op, f) = ops[rng.below(ops.len())];
            let (a, b) = if rng.below(3) == 0 {
                let x = rng.i64();
                (x, x)
            } else {
                (rng.i64(), rng.i64())
            };
            let shown = format!("{a} {op} {b}");
            guard(&shown, &mut || {
                let spec = format!("In: a∈Z, b∈Z\nOut: c∈L\nPre: -\nPost: c=(a {op} b)");
                let parsed = parse(&spec).expect("a valid specification");
                let truth = f(a, b);
                let right = run_test(&parsed, &format!("a: {a}\nb: {b}\nc: {truth}"));
                assert!(right.pass, "{shown} should be {truth}: {:?}", right.diags);
                let wrong = run_test(&parsed, &format!("a: {a}\nb: {b}\nc: {}", !truth));
                assert!(
                    !wrong.pass && !wrong.diags.is_empty(),
                    "{shown} is not {}",
                    !truth
                );
            });
        }
    });
}

// ------------------------------------------------- regressions found by the fuzzing above

#[test]
fn a_cut_off_csharp_statement_is_an_error_not_a_panic() {
    // `using` / a literal that never ends used to index past the end of the program
    for source in [
        "using",
        "using System;\nclassP { static void Main() { for (int i = 0;// i < n; i++) { } } }",
        "int x = \"never closed;\nint y = 2;",
        "do",
        "switch (x",
    ] {
        let _ = from_csharp(source);
    }
}

#[test]
fn a_switch_without_cases_leaves_no_structogram_node_behind() {
    let done = from_csharp("int x = 1;\nswitch (x) { }\nx = 2;").expect("a plain snippet");
    let again = stformat::from_st(&stformat::to_st(&done.program)).expect("reads back");
    assert!(again.content_is(&done.program.content()));
}

#[test]
fn neighbours_of_the_extreme_integers_are_ordered_exactly() {
    // through f64 these pairs are equal, so `<` and MAX used to get them wrong
    let spec = "In: a∈Z, b∈Z\nOut: c∈L\nPre: -\nPost: c=(a<b)";
    let parsed = parse(spec).expect("valid");
    for (a, b, truth) in [
        (i64::MIN, i64::MIN + 1, true),
        (i64::MAX - 1, i64::MAX, true),
        (i64::MAX, i64::MAX - 1, false),
    ] {
        let o = run_test(&parsed, &format!("a: {a}\nb: {b}\nc: {truth}"));
        assert!(o.pass, "{a} < {b} should be {truth}: {:?}", o.diags);
    }
    let spec = "In: v∈Z[1..2]\nOut: ind∈N, mx∈Z\nPre: -\nPost: (ind,mx)=MAX(i=1..2,v[i])";
    let parsed = parse(spec).expect("valid");
    let o = run_test(
        &parsed,
        "v: [9223372036854775806, 9223372036854775807]\nind: 2\nmx: 9223372036854775807",
    );
    assert!(o.pass, "MAX of two huge neighbours: {:?}", o.diags);
}
