//! C# method(s) → structograms (Stuki): a hand-rolled recursive-descent scanner (no C# compiler
//! behind it) tuned for textbook algorithms. Every method found becomes its own structogram,
//! written the way `From spec` writes them, so that **Run tests** can run them on the test cases
//! of the specification:
//!
//! - statements are `x:=expr`, conditions are specification expressions (`=`, `≤`, `and` / `és`,
//!   `mod`, `div`, `abs(x)`, `length(a)`), see [`expr`];
//! - `for (int i = lo; i <= hi; i++)` is the count loop `i=lo..hi` when nothing in the body changes
//!   `i` or the bounds; other loops are `while` / `do … while`;
//! - the input and the output are one statement each: `In: n, x` first and `Out: s` last (`Be:` and
//!   `Ki:` for a Hungarian specification), whatever the program does to read and print them
//!   (`ReadLine`, `Split`, `int.Parse`, loops over the elements, `WriteLine` with texts around the
//!   values); see [`Context`];
//! - the program runs with its input and output redirected: `Console.Is…Redirected` is `true`,
//!   the branch that would not run is left out, and what only works at a console (`ReadKey`,
//!   `Clear`, `Console.Error`, colors, …) is ignored;
//! - `void` helper methods called as statements (`Input(out n, out a);`) are inlined, the other
//!   methods become functions: `Name(a:Integer, b:Integer):Integer`, the trailing `return` is the
//!   footer;
//! - a declaration is a name in the variables box (the specification's own variables are not),
//!   `new int[n + 1]` and the like are left out, `x ? a : b` assigned to a variable is a decision.
//!
//! Also flattened: `try`/`catch`/`finally`, `using`/`lock`/`fixed`, `checked`/`unchecked`/`unsafe`.
//! Anything the runner cannot run stays as a statement (and is listed in
//! [`Converted::unrunnable`]): `break`, `continue`, a `return` in the middle, `foreach`, calls that
//! are not functions. Not supported: lambdas/LINQ, local functions, properties, attributes.

use std::cell::RefCell;
use std::collections::HashSet;

use super::model::{Case, Diagram, Kind, Node, Program};
use super::rich::Rich;
use crate::parser::{Fragment, Role, Spec, Type, parse_fragment};
use expr::{E, Scope, Ty};

mod expr;
#[cfg(test)]
mod tests;

type Res<T> = Result<T, String>;

/// What the conversion made.
pub struct Converted {
    pub program: Program,
    /// The names of the methods that became structograms, in source order.
    pub methods: Vec<String>,
    /// The statements and conditions the runner cannot run (`break`, a call that is not a
    /// function, …), as they are written in the structograms.
    pub unrunnable: Vec<String>,
}

impl Converted {
    /// `; can't be run: `break`, `foo(a)` (and 2 more)`: what the runner will stop at, or nothing.
    pub fn unrunnable_note(&self) -> String {
        if self.unrunnable.is_empty() {
            return String::new();
        }
        let shown: Vec<String> = self
            .unrunnable
            .iter()
            .take(3)
            .map(|u| format!("`{u}`"))
            .collect();
        let more = self.unrunnable.len().saturating_sub(3);
        let more = if more > 0 {
            format!(" (and {more} more)")
        } else {
            String::new()
        };
        format!("; the runner can't run {}{more}", shown.join(", "))
    }
}

/// What the program is converted for: the specification it belongs to, if any.
///
/// With it the structograms use the specification's language, the variables `In:` and `Out:`
/// name are the specification's, and the variables box leaves the specification's variables out.
#[derive(Clone, Default, Debug)]
pub struct Context {
    /// A Hungarian specification (`Be:` … `Uf:`): `és` / `vagy` / `nem`, `Be:` / `Ki:`.
    pub hungarian: bool,
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
    /// Every variable of the specification with its type written as in C#.
    pub spec_vars: Vec<(String, String)>,
}

impl Context {
    pub fn from_spec(spec: &Spec) -> Context {
        fn cs(t: &Type) -> String {
            match t {
                Type::Nat | Type::Int | Type::Interval(..) => "int".into(),
                Type::Real => "double".into(),
                Type::Bool => "bool".into(),
                Type::Str => "string".into(),
                Type::Char => "char".into(),
                Type::Array { elem, .. } => format!("{}[]", cs(elem)),
                Type::Record(_) | Type::Named(_) => "object".into(),
            }
        }
        let names = |role: Role| {
            spec.decls
                .iter()
                .filter(|d| d.role == role)
                .map(|d| d.name.clone())
                .collect()
        };
        Context {
            hungarian: spec.post_kw == "Uf:",
            inputs: names(Role::In),
            outputs: names(Role::Out),
            spec_vars: spec
                .decls
                .iter()
                .map(|d| (d.name.clone(), cs(&d.ty)))
                .collect(),
        }
    }
}

/// The words of the language.
struct W {
    input: &'static str,
    out: &'static str,
    int: &'static str,
    real: &'static str,
    boolean: &'static str,
    string: &'static str,
    character: &'static str,
    array: &'static str,
    or: &'static str,
}

const HU: W = W {
    input: "Be:",
    out: "Ki:",
    int: "Egész",
    real: "Valós",
    boolean: "Logikai",
    string: "Szöveg",
    character: "Karakter",
    array: "Tömb",
    or: "vagy",
};

const EN: W = W {
    input: "In:",
    out: "Out:",
    int: "Integer",
    real: "Real",
    boolean: "Boolean",
    string: "String",
    character: "Character",
    array: "Array",
    or: "or",
};

/// The sample the old script called `--dummy`: `Main` and a Fibonacci function.
pub const DEMO_SOURCE: &str = "public class Program
{
    public static void Main(string[] args)
    {
        Console.WriteLine(\"Enter n:\");
        int n = int.Parse(Console.ReadLine());
        Console.WriteLine(Fibonacci(n));
    }

    public static int Fibonacci(int n)
    {
        int a = 0;
        int b = 1;
        for (int i = 0; i < n; i++)
        {
            int tmp = a + b;
            a = b;
            b = tmp;
        }
        return a;
    }
}
";

/// Converts the C# source (a whole class, or just methods) into structograms.
pub fn from_csharp(source: &str) -> Res<Converted> {
    from_csharp_with(source, &Context::default())
}

/// [`from_csharp`] for the program of a specification.
pub fn from_csharp_with(source: &str, ctx: &Context) -> Res<Converted> {
    let src: Vec<char> = strip_comments(source).chars().collect();
    let mut methods = find_methods(&src)?;
    if methods.is_empty() {
        // loose statements (a snippet, or a top-level program): one body called Main
        let has_type = ["class", "struct", "interface", "namespace"]
            .iter()
            .any(|k| (0..src.len()).any(|i| match_word(&src, i, k) && word_start(&src, i)));
        if has_type || src.iter().all(|c| c.is_whitespace()) {
            return Err(
                "Could not find a method (Type Name(...) { ... }) in the C# program".to_string(),
            );
        }
        methods.push(Method {
            name: "Main".into(),
            params: String::new(),
            ret: "void".into(),
            body: (0, src.len()),
        });
    }
    let inlined = RefCell::new(HashSet::new());
    let built: Vec<Res<Diagram>> = methods
        .iter()
        .map(|m| build(m, &src, &methods, ctx, &inlined))
        .collect();
    let inlined = inlined.into_inner();
    let (mut diagrams, mut names) = (Vec::new(), Vec::new());
    for (m, d) in methods.iter().zip(built) {
        // a helper that was written into its callers is not a structogram of its own
        if m.name != "Main" && inlined.contains(&m.name) {
            continue;
        }
        diagrams.push(d?);
        names.push(m.name.clone());
    }
    let unrunnable = diagrams
        .iter()
        .flat_map(|d| not_runnable(&d.body))
        .collect();
    Ok(Converted {
        program: Program {
            diagrams,
            ..Program::default()
        },
        methods: names,
        unrunnable,
    })
}

/// One method as a diagram.
fn build(
    m: &Method,
    src: &[char],
    methods: &[Method],
    ctx: &Context,
    inlined: &RefCell<HashSet<String>>,
) -> Res<Diagram> {
    let mut p = Parser {
        s: src,
        src,
        methods,
        ctx,
        inlined,
        vars: Vec::new(),
        params: Vec::new(),
        readers: HashSet::new(),
        stack: vec![m.name.clone()],
        ret: None,
        compound: false,
    };
    p.params(&m.params);
    let body = p.statements(m.body.0, m.body.1, true)?;
    let is_main = m.name == "Main";
    let body = p.finish(body, is_main);
    let w = p.w();
    let mut d = Diagram::new();
    d.show_return = false;
    if is_main {
        d.name = Rich::plain(&m.name);
    } else {
        let params: Vec<String> = p
            .params
            .iter()
            .map(|n| format!("{n}:{}", p.type_word(&p.var_type(n))))
            .collect();
        let ret = if m.ret == "void" || m.ret.is_empty() {
            String::new()
        } else {
            format!(":{}", p.type_word(&m.ret))
        };
        d.name = Rich::plain(&format!("{}({}){ret}", m.name, params.join(", ")));
        d.show_header = true;
        d.show_return = p.ret.is_some();
        d.ret = Rich::plain(p.ret.as_deref().unwrap_or(""));
    }
    d.body = seq(body);
    let vars = p.box_vars(&d.body);
    d.show_variables = !vars.is_empty();
    d.variables = Rich::plain(&super::model::group_variables(&vars, ":").join(", "));
    let _ = w;
    Ok(d)
}

fn seq(items: Vec<Node>) -> Vec<Node> {
    if items.is_empty() {
        vec![Node::noop()]
    } else {
        items
    }
}

fn stmt(text: String) -> Node {
    node(Kind::Statement(Rich::plain(&text)))
}

fn node(kind: Kind) -> Node {
    Node {
        id: super::model::fresh_id(),
        bg: None,
        kind,
    }
}

fn is_noop(n: &Node) -> bool {
    match &n.kind {
        Kind::Noop => true,
        Kind::Statement(t) => matches!(t.text.trim(), "" | "-"),
        _ => false,
    }
}

fn all_noop(v: &[Node]) -> bool {
    v.iter().all(is_noop)
}

/// `x:=0` twice in a row (a declaration with a value, then the same value in the process part)
/// is once: only an assignment that does not depend on its own target can be dropped.
fn dedupe(nodes: Vec<Node>) -> Vec<Node> {
    let mut out: Vec<Node> = Vec::new();
    for n in nodes {
        if let (Kind::Statement(a), Some(Kind::Statement(b))) =
            (&n.kind, out.last().map(|l| &l.kind))
            && a.text == b.text
            && let Some((target, value)) = a.text.split_once(":=")
            && !mentions(value, target.trim())
        {
            continue;
        }
        out.push(n);
    }
    out
}

/// `In: …` / `Out: …`: the statements that show the input and the output.
fn io_kind(n: &Node) -> Option<bool> {
    let Kind::Statement(t) = &n.kind else {
        return None;
    };
    let t = t.text.trim_start();
    if t.starts_with("In:") || t.starts_with("Be:") {
        Some(true)
    } else if t.starts_with("Out:") || t.starts_with("Ki:") {
        Some(false)
    } else {
        None
    }
}

fn io_items(n: &Node) -> Vec<String> {
    let Kind::Statement(t) = &n.kind else {
        return vec![];
    };
    let rest = t.text.trim_start().split_once(':').map_or("", |x| x.1);
    split_top(rest, ',', false)
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

/// The names a list of statements gives a value (`x:=…`, `a[i]:=…`).
fn assigned(nodes: &[Node], out: &mut HashSet<String>) {
    for n in nodes {
        match &n.kind {
            Kind::Statement(t) => {
                if let Some((target, _)) = t.text.split_once(":=") {
                    let name: String = target
                        .trim_start_matches('(')
                        .chars()
                        .take_while(|c| is_word(*c))
                        .collect();
                    out.insert(name);
                    // a tuple: `(a, b):=f(x)`
                    for part in target.trim_matches(['(', ')', ' ']).split(',') {
                        out.insert(part.trim().chars().take_while(|c| is_word(*c)).collect());
                    }
                }
            }
            Kind::If { yes, no, .. } => {
                assigned(yes, out);
                assigned(no, out);
            }
            Kind::While { body, .. } | Kind::Repeat { body, .. } => assigned(body, out),
            Kind::Switch { cases } => cases.iter().for_each(|c| assigned(&c.body, out)),
            Kind::Noop => {}
        }
    }
}

/// Every word in the texts of the statements, conditions and the return text.
fn used(nodes: &[Node], out: &mut HashSet<String>) {
    let words = |t: &str, out: &mut HashSet<String>| {
        let mut cur = String::new();
        for c in t.chars().chain(std::iter::once(' ')) {
            if is_word(c) {
                cur.push(c);
            } else if !cur.is_empty() {
                out.insert(std::mem::take(&mut cur));
            }
        }
    };
    for n in nodes {
        match &n.kind {
            Kind::Statement(t) => words(&t.text, out),
            Kind::If { cond, yes, no } => {
                words(&cond.text, out);
                used(yes, out);
                used(no, out);
            }
            Kind::While { cond, body } | Kind::Repeat { cond, body } => {
                words(&cond.text, out);
                used(body, out);
            }
            Kind::Switch { cases } => {
                for c in cases {
                    if let Some(t) = &c.cond {
                        words(&t.text, out);
                    }
                    used(&c.body, out);
                }
            }
            Kind::Noop => {}
        }
    }
}

/// The statements and conditions the runner cannot run.
fn not_runnable(nodes: &[Node]) -> Vec<String> {
    let mut bad = Vec::new();
    let check = |text: &str, want_step: bool, bad: &mut Vec<String>| {
        let t = text.trim();
        let ok = match parse_fragment(t, 0, t.len()) {
            Ok(Fragment::Assign(..)) => want_step,
            Ok(_) => !want_step,
            Err(_) => false,
        };
        if !ok {
            bad.push(t.to_string());
        }
    };
    for n in nodes {
        match &n.kind {
            Kind::Statement(t) => {
                if !is_noop(n) && io_kind(n).is_none() {
                    check(&t.text, true, &mut bad);
                }
            }
            Kind::If { cond, yes, no } => {
                check(&cond.text, false, &mut bad);
                bad.extend(not_runnable(yes));
                bad.extend(not_runnable(no));
            }
            Kind::While { cond, body } | Kind::Repeat { cond, body } => {
                check(&cond.text, false, &mut bad);
                bad.extend(not_runnable(body));
            }
            Kind::Switch { cases } => {
                for c in cases {
                    if let Some(t) = &c.cond {
                        check(&t.text, false, &mut bad);
                    }
                    bad.extend(not_runnable(&c.body));
                }
            }
            Kind::Noop => {}
        }
    }
    bad
}

// ------------------------------------------------------------------ scanning helpers

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn word_start(s: &[char], i: usize) -> bool {
    i == 0 || !is_word(s[i - 1])
}

fn at(s: &[char], i: usize, lit: &str) -> bool {
    lit.chars().zip(i..).all(|(c, j)| s.get(j) == Some(&c))
}

/// `lit` at `i` as a whole word.
fn match_word(s: &[char], i: usize, lit: &str) -> bool {
    at(s, i, lit) && s.get(i + lit.chars().count()).is_none_or(|c| !is_word(*c))
}

fn skip_ws(s: &[char], mut i: usize, limit: usize) -> usize {
    while i < limit && s[i].is_whitespace() {
        i += 1;
    }
    i
}

/// `[A-Za-z_]\w*` at `i`.
fn peek_word(s: &[char], i: usize) -> Option<String> {
    let c = *s.get(i)?;
    if !(c.is_ascii_alphabetic() || c == '_') {
        return None;
    }
    Some(s[i..].iter().take_while(|c| is_word(**c)).collect())
}

fn text(s: &[char]) -> String {
    s.iter().collect()
}

/// If a string or character literal starts at `i`, the index after it.
fn skip_literal(s: &[char], i: usize) -> Option<usize> {
    let n = s.len();
    let q = s[i];
    if q != '"' && q != '\'' {
        return None;
    }
    let verbatim =
        q == '"' && ((i > 0 && s[i - 1] == '@') || (i > 1 && s[i - 1] == '$' && s[i - 2] == '@'));
    let mut j = i + 1;
    while j < n {
        if verbatim {
            if s[j] == '"' {
                if s.get(j + 1) == Some(&'"') {
                    j += 2;
                    continue;
                }
                return Some(j + 1);
            }
        } else if s[j] == '\\' {
            j += 2;
            continue;
        } else if s[j] == q {
            return Some(j + 1);
        }
        j += 1;
    }
    Some(n)
}

/// The match of the bracket at `open`, literals skipped.
fn find_matching(s: &[char], open: usize) -> Res<usize> {
    let o = s.get(open).copied().unwrap_or(' ');
    let c = match o {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        _ => return Err(format!("expected a bracket at character {open}")),
    };
    let (mut depth, mut i) = (0i32, open);
    while i < s.len() {
        if let Some(j) = skip_literal(s, i) {
            i = j;
            continue;
        }
        if s[i] == o {
            depth += 1;
        } else if s[i] == c {
            depth -= 1;
            if depth == 0 {
                return Ok(i);
            }
        }
        i += 1;
    }
    Err(format!("Unbalanced {o} (starting at character {open})"))
}

/// The `;` that ends the statement starting at `i`.
fn find_stmt_end(s: &[char], i: usize, limit: usize) -> usize {
    let (mut depth, mut j) = (0i32, i);
    while j < limit {
        if let Some(k) = skip_literal(s, j) {
            j = k;
            continue;
        }
        match s[j] {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ';' if depth == 0 => return j,
            _ => {}
        }
        j += 1;
    }
    limit
}

/// Splits at `sep` outside brackets and literals (`angles`: `<…>` count as brackets too, for
/// parameter lists such as `Dictionary<int, string> d`).
fn split_top(s: &str, sep: char, angles: bool) -> Vec<String> {
    let s: Vec<char> = s.chars().collect();
    let (mut parts, mut depth, mut start, mut i) = (Vec::new(), 0i32, 0, 0);
    while i < s.len() {
        if let Some(j) = skip_literal(&s, i) {
            i = j;
            continue;
        }
        match s[i] {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            '<' if angles => depth += 1,
            '>' if angles => depth -= 1,
            c if c == sep && depth == 0 => {
                parts.push(text(&s[start..i]));
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    parts.push(text(&s[start..]));
    parts
}

/// Removes comments and the preprocessor lines that carry no code (`#region`, `#pragma`, …);
/// `#if`/`#else`/`#endif` stay so both sides of a condition remain visible.
fn strip_comments(src: &str) -> String {
    let mut pre = String::with_capacity(src.len());
    for (i, line) in src.split('\n').enumerate() {
        if i > 0 {
            pre.push('\n');
        }
        if let Some(rest) = line.trim_start_matches([' ', '\t']).strip_prefix('#') {
            let w: String = rest.chars().take_while(|c| is_word(*c)).collect();
            if matches!(
                w.as_str(),
                "region" | "endregion" | "pragma" | "nullable" | "define" | "undef"
            ) {
                continue;
            }
        }
        pre.push_str(line);
    }
    let s: Vec<char> = pre.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if s[i] == '/' && s.get(i + 1) == Some(&'/') {
            while i < s.len() && s[i] != '\n' {
                i += 1;
            }
        } else if s[i] == '/' && s.get(i + 1) == Some(&'*') {
            i = (i + 2..s.len())
                .find(|&j| s[j] == '*' && s.get(j + 1) == Some(&'/'))
                .map_or(s.len(), |j| j + 2);
            out.push(' ');
        } else if let Some(j) = skip_literal(&s, i) {
            out.extend(&s[i..j.min(s.len())]);
            i = j;
        } else {
            out.push(s[i]);
            i += 1;
        }
    }
    out
}

/// Statement text on one line.
fn one_line(t: &str) -> String {
    t.split('\n').map(str::trim).collect::<Vec<_>>().join(" ")
}

// ------------------------------------------------------------------ the body parser

struct Parser<'a> {
    s: &'a [char],
    /// The whole program (the bodies of the methods that are inlined are in it).
    src: &'a [char],
    methods: &'a [Method],
    ctx: &'a Context,
    /// The `void` methods that were written into a caller.
    inlined: &'a RefCell<HashSet<String>>,
    /// `(name, type)`, in declared order.
    vars: Vec<(String, String)>,
    params: Vec<String>,
    /// Variables that hold what was read from the console (`string[] sor = … .Split(' ')`).
    readers: HashSet<String>,
    /// The methods being inlined.
    stack: Vec<String>,
    ret: Option<String>,
    /// The statement just parsed has a body of its own (a loop, a decision, a block, …).
    compound: bool,
}

/// What a condition is once `Console.Is…Redirected` is known.
enum Cond {
    Const(bool),
    Text(String),
}

/// A `for` that is a count loop: `for (int i = lo; i <= hi; i++)`.
struct Count {
    var: String,
    typ: String,
    lo: String,
    lo_raw: String,
    hi: String,
    /// The names the bounds depend on.
    bounds: Vec<String>,
}

/// Words that look like `Type name` at the start of a statement but are not declarations.
const NOT_TYPES: [&str; 12] = [
    "await", "goto", "new", "throw", "return", "yield", "case", "else", "in", "is", "as", "do",
];

fn mentions(text: &str, var: &str) -> bool {
    text.split(|c: char| !is_word(c)).any(|w| w == var)
}

/// `a[i]`, `t[i,j]` without the indexes that mention `var`: what a loop over `var` shows.
fn without_index(item: &str, var: &str) -> Option<String> {
    let Some((base, rest)) = item.split_once('[') else {
        return (!mentions(item, var)).then(|| item.to_string());
    };
    let idx = rest.strip_suffix(']')?;
    if mentions(base, var) {
        return None;
    }
    let keep: Vec<String> = split_top(idx, ',', false)
        .into_iter()
        .filter(|p| !mentions(p, var))
        .collect();
    Some(if keep.is_empty() {
        base.to_string()
    } else {
        format!("{base}[{}]", keep.join(","))
    })
}

fn literal(e: &E) -> bool {
    match e {
        E::Num(_) | E::Str(_) | E::Chr(_) | E::Bool(_) => true,
        E::Un(_, x) | E::Paren(x) | E::Cast(_, x) => literal(x),
        E::New {
            init: Some(items), ..
        } => items.iter().all(literal),
        E::Tuple(v) => v.iter().all(literal),
        _ => false,
    }
}

fn stringy(e: &E) -> bool {
    match e {
        E::Str(_) | E::Chr(_) | E::Interp(_) => true,
        E::Bin("+", a, b) => stringy(a) || stringy(b),
        E::Paren(x) => stringy(x),
        _ => false,
    }
}

fn out_targets(e: &E) -> Vec<&E> {
    let mut v = Vec::new();
    expr::walk(e, &mut |x| {
        if let E::Out(t) = x {
            v.push(&**t);
        }
    });
    v
}

fn cs_type_of(t: &Ty) -> String {
    match t {
        Ty::Int => "int".into(),
        Ty::Real => "double".into(),
        Ty::Bool => "bool".into(),
        Ty::Str => "string".into(),
        Ty::Char => "char".into(),
        Ty::Arr(e) => format!("{}[]", cs_type_of(e)),
        Ty::Tup(parts) => format!(
            "({})",
            parts
                .iter()
                .map(|(_, t)| cs_type_of(t))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Ty::Other => "var".into(),
    }
}

/// The name of a parameter: `out int n` → `n`.
fn param_name(p: &str) -> String {
    let p = p.split('=').next().unwrap_or("").trim();
    p.rsplit(char::is_whitespace)
        .next()
        .unwrap_or("")
        .to_string()
}

/// `out n`, `ref x` → `n`, `x`.
fn strip_modifier(a: &str) -> &str {
    for m in ["out", "ref", "in"] {
        if let Some(r) = a
            .strip_prefix(m)
            .filter(|r| r.starts_with(char::is_whitespace))
        {
            return r.trim_start();
        }
    }
    a
}

/// The body of a method with its parameters replaced by the arguments of a call.
fn subst(body: &[char], map: &[(String, String)]) -> Vec<char> {
    let simple = |a: &str| a.chars().all(|c| is_word(c) || "[].".contains(c)) && !a.is_empty();
    let mut out = Vec::with_capacity(body.len());
    let mut i = 0;
    while i < body.len() {
        if let Some(j) = skip_literal(body, i) {
            out.extend(&body[i..j.min(body.len())]);
            i = j;
        } else if (body[i].is_alphabetic() || body[i] == '_') && word_start(body, i) {
            let w: String = body[i..].iter().take_while(|c| is_word(**c)).collect();
            let member = body[..i].iter().rev().find(|c| !c.is_whitespace()) == Some(&'.');
            match map.iter().find(|(p, _)| *p == w) {
                Some((_, a)) if !member => {
                    if simple(a) {
                        out.extend(a.chars());
                    } else {
                        out.push('(');
                        out.extend(a.chars());
                        out.push(')');
                    }
                }
                _ => out.extend(w.chars()),
            }
            i += w.chars().count();
        } else {
            out.push(body[i]);
            i += 1;
        }
    }
    out
}

impl Parser<'_> {
    fn w(&self) -> &'static W {
        if self.ctx.hungarian { &HU } else { &EN }
    }

    fn add_var(&mut self, name: &str, typ: &str) {
        let e = (name.to_string(), typ.to_string());
        if !self.vars.contains(&e) {
            self.vars.push(e);
        }
    }

    fn var_type(&self, name: &str) -> String {
        self.vars
            .iter()
            .rev()
            .find(|v| v.0 == name)
            .or_else(|| self.ctx.spec_vars.iter().find(|v| v.0 == name))
            .map_or_else(String::new, |v| v.1.clone())
    }

    fn ty_of(&self, name: &str) -> Ty {
        if let Some(f) = name.strip_suffix("()") {
            return self
                .methods
                .iter()
                .find(|m| m.name == f)
                .map_or(Ty::Other, |m| Ty::from_cs(&m.ret));
        }
        Ty::from_cs(&self.var_type(name))
    }

    fn text(&self, e: &E) -> String {
        let ty = |n: &str| self.ty_of(n);
        Scope {
            hu: self.ctx.hungarian,
            ty_of: &ty,
        }
        .print(e)
    }

    fn ty(&self, e: &E) -> Ty {
        let ty = |n: &str| self.ty_of(n);
        Scope {
            hu: self.ctx.hungarian,
            ty_of: &ty,
        }
        .ty(e)
    }

    /// A C# expression in the specification's language (as written when it cannot be read).
    fn expr_text(&self, raw: &str) -> String {
        match expr::parse(raw).map(expr::fold) {
            Some(e) => self.text(&e),
            None => raw.trim().to_string(),
        }
    }

    fn cond(&self, raw: &str) -> Cond {
        match expr::parse(raw).map(expr::fold) {
            Some(E::Bool(b)) => Cond::Const(b),
            Some(e) => Cond::Text(self.text(&e)),
            None => Cond::Text(raw.trim().to_string()),
        }
    }

    fn cond_text(&self, c: Cond) -> String {
        match c {
            Cond::Text(t) => t,
            Cond::Const(b) => self.text(&E::Bool(b)),
        }
    }

    /// A C# type as a Stuki type: `int` → `Integer`, `double[]` → `Array[1..:Real]`.
    fn type_word(&self, cs: &str) -> String {
        let w = self.w();
        let cs = cs.trim();
        match Ty::from_cs(cs) {
            Ty::Int => w.int.into(),
            Ty::Real => w.real.into(),
            Ty::Bool => w.boolean.into(),
            Ty::Str => w.string.into(),
            Ty::Char => w.character.into(),
            Ty::Arr(_) => {
                let elem = match cs.strip_suffix(']') {
                    Some(r) => &cs[..r.rfind('[').unwrap_or(0)],
                    None => cs
                        .strip_prefix("List<")
                        .and_then(|r| r.strip_suffix('>'))
                        .unwrap_or(""),
                };
                format!("{}[1..:{}]", w.array, self.type_word(elem))
            }
            // a function with several results: `Boolean x Integer`
            Ty::Tup(parts) => parts
                .iter()
                .map(|(_, t)| self.ty_word(t))
                .collect::<Vec<_>>()
                .join(" x "),
            Ty::Other => cs.to_string(),
        }
    }

    /// [`Parser::type_word`] of a type that is already read.
    fn ty_word(&self, t: &Ty) -> String {
        self.type_word(&cs_type_of(t))
    }

    fn params(&mut self, list: &str) {
        for p in split_top(list, ',', true) {
            let mut p = p.trim().to_string();
            if p.is_empty() {
                continue;
            }
            for m in ["ref", "out", "in", "params", "this"] {
                if let Some(r) = p
                    .strip_prefix(m)
                    .filter(|r| r.starts_with(char::is_whitespace))
                {
                    p = r.trim_start().to_string();
                    break;
                }
            }
            if let Some(i) = p.find('=') {
                p.truncate(i);
                p = p.trim().to_string();
            }
            match p.rsplit_once(char::is_whitespace) {
                Some((t, n)) => {
                    self.add_var(n.trim(), t.trim());
                    self.params.push(n.trim().to_string());
                }
                None => {
                    self.add_var(&p, "var");
                    self.params.push(p.clone());
                }
            }
        }
    }

    // ---------------------------------------------------------------- input and output

    /// An `In:` or `Out:` statement.
    fn io_node(&self, input: bool, items: Vec<String>) -> Node {
        let w = self.w();
        let mut seen: Vec<String> = Vec::new();
        for i in items {
            if !seen.contains(&i) {
                seen.push(i);
            }
        }
        let word = if input { w.input } else { w.out };
        stmt(format!("{word} {}", seen.join(", ")))
    }

    /// The name an assignment target changes: `a` for `a[i]`.
    fn base(&self, e: &E) -> String {
        expr::base_name(e).map_or_else(|| self.text(e), str::to_string)
    }

    /// Does the expression read what the console gives (or what was read from it)?
    fn reads_console(&self, e: &E) -> bool {
        let mut hit = false;
        expr::walk(e, &mut |x| match x {
            E::Call(..) => {
                if let Some((_, name, _)) = expr::console_call(x)
                    && matches!(name, "ReadLine" | "Read" | "ReadToEnd" | "ReadKey")
                {
                    hit = true;
                }
            }
            E::Id(n) if self.readers.contains(n) => hit = true,
            _ => {}
        });
        hit
    }

    /// Is `l = r` the line that reads a whole line of the input into a variable that is only
    /// there to be cut into values (`sor = Console.ReadLine().Split(' ')`)?
    fn is_reader(&self, l: &str, r: &E) -> bool {
        if self.ctx.inputs.iter().any(|i| i == l) {
            return false;
        }
        let mut split = false;
        expr::walk(r, &mut |x| {
            if let E::Call(c, _) = x
                && matches!(&**c, E::Member(_, m) if m == "Split")
            {
                split = true;
            }
        });
        split || matches!(self.ty_of(l), Ty::Arr(_))
    }

    /// What is shown by `Console.Write(…)`: the variables and expressions, not the texts.
    fn out_items(&self, args: &[E]) -> Vec<String> {
        // `Write("{0} {1}", a, b)`: the first argument is the format
        let vals: &[E] = match args.first() {
            Some(E::Str(_)) if args.len() > 1 => &args[1..],
            _ => args,
        };
        let mut out = Vec::new();
        for a in vals {
            self.collect_out(a, &mut out);
        }
        out
    }

    fn collect_out(&self, e: &E, out: &mut Vec<String>) {
        match e {
            E::Str(_) | E::Chr(_) | E::Num(_) | E::Null => {}
            E::Interp(parts) => parts.iter().for_each(|p| self.collect_out(p, out)),
            E::Paren(x) if stringy(x) => self.collect_out(x, out),
            E::Bin("+", a, b) if stringy(e) => {
                self.collect_out(a, out);
                self.collect_out(b, out);
            }
            E::Call(c, args) => match (&**c, args.as_slice()) {
                (E::Member(b, m), [_, arr])
                    if m == "Join"
                        && matches!(&**b, E::Id(t) if t == "string" || t == "String") =>
                {
                    self.collect_out(arr, out);
                }
                (E::Member(x, m), []) if m == "ToString" => self.collect_out(x, out),
                _ => out.push(self.text(e)),
            },
            _ => out.push(self.text(e)),
        }
    }

    /// Statements about the console: what is read or shown becomes `In:` / `Out:`, what would
    /// not work with the input and output redirected is left out.
    fn console_statement(&self, e: &E) -> Option<Vec<Node>> {
        if let Some((stream, name, args)) = expr::console_call(e) {
            return Some(match name {
                "Write" | "WriteLine" if stream != Some("Error") => {
                    let items = self.out_items(args);
                    if items.is_empty() {
                        vec![]
                    } else {
                        vec![self.io_node(false, items)]
                    }
                }
                // ReadLine on its own, ReadKey, Clear, Beep, SetCursorPosition, Error.WriteLine, …
                _ => vec![],
            });
        }
        match e {
            // `Console.OutputEncoding = …`, `Console.ForegroundColor = …`
            E::Assign(_, l, _) if matches!(&**l, E::Member(b, _) if expr::is_console(b)) => {
                Some(vec![])
            }
            // `Thread.Sleep(…)`
            E::Call(c, _) if matches!(&**c, E::Member(b, m) if m == "Sleep" && matches!(&**b, E::Id(t) if t == "Thread")) => {
                Some(vec![])
            }
            _ => None,
        }
    }

    /// Adjacent `In:` (or `Out:`) statements are one.
    fn tidy(&self, items: Vec<Node>) -> Vec<Node> {
        let mut out: Vec<Node> = Vec::new();
        for n in items {
            match (io_kind(&n), out.pop()) {
                (Some(k), Some(last)) if io_kind(&last) == Some(k) => {
                    let mut all = io_items(&last);
                    all.extend(io_items(&n));
                    out.push(self.io_node(k, all));
                }
                (_, last) => {
                    out.extend(last);
                    out.push(n);
                }
            }
        }
        dedupe(out)
    }

    /// The top of a method: one `In:` first, and (for the main program of a specification) an
    /// `In:` and an `Out:` even when the program reads and shows nothing.
    fn finish(&self, mut body: Vec<Node>, is_main: bool) -> Vec<Node> {
        let ins: Vec<String> = body
            .iter()
            .filter(|n| io_kind(n) == Some(true))
            .flat_map(io_items)
            .collect();
        if !ins.is_empty() {
            let at = body
                .iter()
                .position(|n| io_kind(n) == Some(true))
                .unwrap_or(0);
            // initial values (`db:=0`) before the input do not matter: the input goes first
            let plain = body[..at]
                .iter()
                .all(|n| matches!(n.kind, Kind::Statement(_)));
            body.retain(|n| io_kind(n) != Some(true));
            let node = self.io_node(true, ins);
            body.insert(if plain { 0 } else { at.min(body.len()) }, node);
        } else if is_main && !self.ctx.inputs.is_empty() {
            body.insert(0, self.io_node(true, self.ctx.inputs.clone()));
        }
        if is_main
            && !body.iter().any(|n| io_kind(n) == Some(false))
            && !self.ctx.outputs.is_empty()
        {
            body.push(self.io_node(false, self.ctx.outputs.clone()));
        }
        dedupe(body)
    }

    /// The variables of the variables box: declared, used, and not the specification's own, not a
    /// parameter, not what only holds a line of the input.
    fn box_vars(&self, body: &[Node]) -> Vec<(String, String)> {
        let mut seen = HashSet::new();
        used(body, &mut seen);
        if let Some(part) = &self.ret {
            seen.extend(part.split(|c: char| !is_word(c)).map(str::to_string));
        }
        self.vars
            .iter()
            .filter(|(n, _)| {
                seen.contains(n)
                    && !self.params.contains(n)
                    && !self.readers.contains(n)
                    && !self.ctx.spec_vars.iter().any(|v| &v.0 == n)
            })
            .map(|(n, t)| (n.clone(), self.type_word(t)))
            .collect()
    }

    // ---------------------------------------------------------------- statements

    fn statements(&mut self, i: usize, limit: usize, top: bool) -> Res<Vec<Node>> {
        let mut items = Vec::new();
        let mut pos = i;
        loop {
            pos = skip_ws(self.s, pos, limit);
            if pos >= limit {
                break;
            }
            let (more, p) = self.statement(pos, limit, top)?;
            items.extend(more);
            pos = p;
        }
        Ok(self.tidy(items))
    }

    /// A `{ block }` or a single statement.
    fn body(&mut self, pos: usize, limit: usize) -> Res<(Vec<Node>, usize)> {
        let pos = skip_ws(self.s, pos, limit);
        if pos < limit && self.s[pos] == '{' {
            let close = find_matching(self.s, pos)?;
            let items = self.statements(pos + 1, close, false)?;
            return Ok((items, close + 1));
        }
        let (items, p) = self.statement(pos, limit, false)?;
        Ok((self.tidy(items), p))
    }

    fn paren(&self, pos: usize, limit: usize, what: &str) -> Res<(String, usize)> {
        let pos = skip_ws(self.s, pos, limit);
        if self.s.get(pos) != Some(&'(') {
            return Err(format!("expected '(' after {what}"));
        }
        let close = find_matching(self.s, pos)?;
        Ok((text(&self.s[pos + 1..close]), close + 1))
    }

    fn statement(&mut self, pos: usize, limit: usize, top: bool) -> Res<(Vec<Node>, usize)> {
        let before = self.vars.len();
        self.compound = false;
        let (nodes, p) = self.statement_inner(pos, limit, top)?;
        // what a loop or decision declared is not needed when only `In:` / `Out:` is left of it
        if std::mem::take(&mut self.compound)
            && (nodes.is_empty() || nodes.iter().all(|n| io_kind(n).is_some()))
        {
            self.vars.truncate(before);
        }
        Ok((nodes, p))
    }

    fn statement_inner(&mut self, pos: usize, limit: usize, top: bool) -> Res<(Vec<Node>, usize)> {
        let s = self.s;
        // a statement starts inside its block (an unterminated literal can run past the end)
        if pos >= limit.min(s.len()) {
            return Err("the program ends in the middle of a statement".into());
        }
        let word = peek_word(s, pos).unwrap_or_default();
        match word.as_str() {
            "if" => {
                let (nodes, p) = self.parse_if(pos, limit)?;
                return Ok((nodes, p));
            }
            "while" => {
                let (cond, p) = self.paren(pos + 5, limit, "while")?;
                let (body, p) = self.body(p, limit)?;
                self.compound = true;
                let nodes = match self.cond(&cond) {
                    Cond::Const(false) => vec![],
                    _ if all_noop(&body) => vec![],
                    c => vec![node(Kind::While {
                        cond: Rich::plain(&self.cond_text(c)),
                        body: seq(body),
                    })],
                };
                return Ok((nodes, p));
            }
            "do" => {
                let (body, p) = self.body(pos + 2, limit)?;
                let p = skip_ws(s, p, limit);
                if !match_word(s, p, "while") {
                    return Err("expected 'while' after the do block".into());
                }
                let (cond, p) = self.paren(p + 5, limit, "while")?;
                let mut p = skip_ws(s, p, limit);
                if s.get(p) == Some(&';') {
                    p += 1;
                }
                self.compound = true;
                let nodes = match self.cond(&cond) {
                    // once
                    Cond::Const(false) => body,
                    _ if all_noop(&body) => vec![],
                    c => vec![node(Kind::Repeat {
                        cond: Rich::plain(&self.cond_text(c)),
                        body: seq(body),
                    })],
                };
                return Ok((nodes, p));
            }
            "for" => return self.parse_for(pos, limit),
            "foreach" => return self.parse_foreach(pos, limit),
            "switch" => return self.parse_switch(pos, limit),
            "try" => return self.parse_try(pos, limit),
            "using" | "lock" | "fixed" => {
                let p = skip_ws(s, pos + word.len(), limit);
                let p = if s.get(p) == Some(&'(') {
                    skip_ws(s, find_matching(s, p)? + 1, limit)
                } else {
                    p
                };
                let r = self.body(p, limit)?;
                self.compound = true;
                return Ok(r);
            }
            "checked" | "unchecked" | "unsafe" => {
                let p = skip_ws(s, pos + word.len(), limit);
                if s.get(p) == Some(&'{') {
                    let r = self.body(p, limit)?;
                    self.compound = true;
                    return Ok(r);
                }
            }
            _ => {}
        }
        if s[pos] == '{' {
            let close = find_matching(s, pos)?;
            let items = self.statements(pos + 1, close, false)?;
            self.compound = true;
            return Ok((items, close + 1));
        }
        if word == "break" || word == "continue" {
            let semi = find_stmt_end(s, pos, limit);
            return Ok((vec![stmt(text(&s[pos..semi]).trim().to_string())], semi + 1));
        }
        if word == "return" {
            let semi = find_stmt_end(s, pos, limit);
            let raw = one_line(&text(&s[pos + 6..semi]));
            let expr = if raw.trim().is_empty() {
                String::new()
            } else {
                self.expr_text(&raw)
            };
            let next = semi + 1;
            if top && s[next.min(limit)..limit].iter().all(|c| c.is_whitespace()) {
                if !expr.is_empty() {
                    self.ret = Some(expr);
                }
                return Ok((vec![], next));
            }
            let t = if expr.is_empty() {
                "return".to_string()
            } else {
                format!("return {expr}")
            };
            return Ok((vec![stmt(t)], next));
        }
        let semi = find_stmt_end(s, pos, limit);
        let raw = one_line(&text(&s[pos..semi]));
        let raw = raw.trim();
        let next = semi + 1;
        if raw.is_empty() {
            return Ok((vec![], next));
        }
        if let Some(items) = self.try_inline(raw)? {
            self.compound = true;
            return Ok((items, next));
        }
        if let Some(items) = self.declaration(raw) {
            return Ok((items, next));
        }
        Ok((self.simple(raw), next))
    }

    /// A call of a `void` method of the program (`Input(out n, out a);`) is the method's body,
    /// with the arguments in place of the parameters.
    fn try_inline(&mut self, raw: &str) -> Res<Option<Vec<Node>>> {
        let rc: Vec<char> = raw.chars().collect();
        let Some(name) = peek_word(&rc, 0) else {
            return Ok(None);
        };
        let open = skip_ws(&rc, name.chars().count(), rc.len());
        if rc.get(open) != Some(&'(') {
            return Ok(None);
        }
        let Ok(close) = find_matching(&rc, open) else {
            return Ok(None);
        };
        if rc[close + 1..].iter().any(|c| !c.is_whitespace()) {
            return Ok(None);
        }
        let methods = self.methods;
        let src = self.src;
        let Some(m) = methods.iter().find(|m| m.name == name && m.ret == "void") else {
            return Ok(None);
        };
        if name == "Main" || self.stack.contains(&name) || self.stack.len() > 6 {
            return Ok(None);
        }
        let params: Vec<String> = split_top(&m.params, ',', true)
            .into_iter()
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .collect();
        let args: Vec<String> = split_top(&text(&rc[open + 1..close]), ',', false)
            .into_iter()
            .map(|a| a.trim().to_string())
            .filter(|a| !a.is_empty())
            .collect();
        if params.len() != args.len() {
            return Ok(None);
        }
        let mut map = Vec::new();
        for (p, a) in params.iter().zip(&args) {
            let a = strip_modifier(a);
            let ac: Vec<char> = a.chars().collect();
            let a = match split_type(&ac) {
                // `out int n`: the call declares it
                Some((t, rest))
                    if peek_word(&rest.chars().collect::<Vec<_>>(), 0).as_deref()
                        == Some(rest.trim()) =>
                {
                    self.add_var(rest.trim(), &t);
                    rest.trim().to_string()
                }
                _ => a.to_string(),
            };
            map.push((param_name(p), a));
        }
        let buf = subst(&src[m.body.0..m.body.1], &map);
        self.inlined.borrow_mut().insert(name.clone());
        let mut stack = self.stack.clone();
        stack.push(name);
        let mut sub = Parser {
            s: &buf,
            src,
            methods,
            ctx: self.ctx,
            inlined: self.inlined,
            vars: std::mem::take(&mut self.vars),
            params: Vec::new(),
            readers: std::mem::take(&mut self.readers),
            stack,
            ret: None,
            compound: false,
        };
        let r = sub.statements(0, buf.len(), false);
        self.vars = sub.vars;
        self.readers = sub.readers;
        r.map(Some)
    }

    fn parse_try(&mut self, pos: usize, limit: usize) -> Res<(Vec<Node>, usize)> {
        let s = self.s;
        let (mut all, mut p) = self.body(pos + 3, limit)?;
        loop {
            let q = skip_ws(s, p, limit);
            let w = peek_word(s, q).unwrap_or_default();
            if w != "catch" && w != "finally" {
                break;
            }
            let mut q = skip_ws(s, q + w.len(), limit);
            if s.get(q) == Some(&'(') {
                q = skip_ws(s, find_matching(s, q)? + 1, limit);
            }
            if match_word(s, q, "when") {
                q = skip_ws(s, q + 4, limit);
                if s.get(q) == Some(&'(') {
                    q = skip_ws(s, find_matching(s, q)? + 1, limit);
                }
            }
            let (more, np) = self.body(q, limit)?;
            all.extend(more);
            p = np;
        }
        self.compound = true;
        Ok((self.tidy(all), p))
    }

    /// `Type name [= value], …`: the variables go to the box, the values become assignments.
    fn declaration(&mut self, raw: &str) -> Option<Vec<Node>> {
        let raw = ["const ", "readonly ", "static "]
            .iter()
            .find_map(|m| raw.strip_prefix(m))
            .map_or(raw, str::trim_start);
        let c: Vec<char> = raw.chars().collect();
        let (typ, rest) = split_type(&c)?;
        let mut decls: Vec<(String, Option<String>)> = Vec::new();
        for d in split_top(&rest, ',', false) {
            let d = d.trim();
            if d.is_empty() {
                continue;
            }
            let (name, expr) = d
                .split_once('=')
                .map_or((d, None), |(n, e)| (n.trim(), Some(e.trim().to_string())));
            if peek_word(&name.chars().collect::<Vec<_>>(), 0).as_deref() != Some(name) {
                return None;
            }
            decls.push((name.to_string(), expr));
        }
        if decls.is_empty() {
            return None;
        }
        for (name, expr) in &decls {
            // `var` has the type of its value
            let mut t = typ.clone();
            if t == "var"
                && let Some(e) = expr.as_deref().and_then(expr::parse)
            {
                t = cs_type_of(&self.ty(&e));
            }
            self.add_var(name, &t);
        }
        let mut items = Vec::new();
        for (name, expr) in decls {
            if let Some(e) = expr {
                // `int[] a = { 1, 2 };`
                let e = if e.starts_with('{') {
                    format!("new {typ} {e}")
                } else {
                    e
                };
                items.extend(self.simple(&format!("{name} = {e}")));
            }
        }
        Some(items)
    }

    /// A statement that is an expression: an assignment, a call, `i++`.
    fn simple(&mut self, raw: &str) -> Vec<Node> {
        match expr::parse(raw).map(expr::fold) {
            Some(e) => self.lower(e),
            None => vec![stmt(raw.trim().to_string())],
        }
    }

    fn lower(&mut self, e: E) -> Vec<Node> {
        if let Some(nodes) = self.console_statement(&e) {
            return nodes;
        }
        if !matches!(e, E::Assign("=", ..)) && self.reads_console(&e) {
            // `int.TryParse(sor[0], out n);`
            let outs: Vec<String> = out_targets(&e).iter().map(|t| self.base(t)).collect();
            return if outs.is_empty() {
                vec![]
            } else {
                vec![self.io_node(true, outs)]
            };
        }
        match e {
            E::Assign("=", l, r) => self.assign(*l, *r),
            e => vec![stmt(self.text(&e))],
        }
    }

    fn assign(&mut self, l: E, r: E) -> Vec<Node> {
        // `x = c ? a : b` is a decision
        if let E::Cond(c, a, b) = r {
            return match expr::fold(*c) {
                E::Bool(true) => self.assign(l, *a),
                E::Bool(false) => self.assign(l, *b),
                c => {
                    let yes = self.assign(l.clone(), *a);
                    let no = self.assign(l, *b);
                    vec![node(Kind::If {
                        cond: Rich::plain(&self.text(&c)),
                        yes: seq(yes),
                        no: seq(no),
                    })]
                }
            };
        }
        // `a = new int[n + 1];`: the specification's arrays are just there
        if matches!(
            &r,
            E::New {
                array: true,
                init: None,
                ..
            }
        ) {
            return vec![];
        }
        if self.reads_console(&r) {
            let outs: Vec<String> = out_targets(&r).iter().map(|t| self.base(t)).collect();
            if !outs.is_empty() {
                return vec![self.io_node(true, outs)];
            }
            if let E::Id(n) = &l
                && self.is_reader(n, &r)
            {
                self.readers.insert(n.clone());
                return vec![];
            }
            return vec![self.io_node(true, vec![self.base(&l)])];
        }
        // the test values of the specification's inputs: `n = 5;`
        if let Some(n) = expr::base_name(&l)
            && self.ctx.inputs.iter().any(|i| i == n)
            && literal(&r)
        {
            return vec![self.io_node(true, vec![n.to_string()])];
        }
        vec![stmt(format!("{}:={}", self.text(&l), self.text(&r)))]
    }

    fn parse_if(&mut self, pos: usize, limit: usize) -> Res<(Vec<Node>, usize)> {
        let s = self.s;
        // the conditions that can still be true, and what runs when none of them is
        let mut branches: Vec<(String, Vec<Node>)> = Vec::new();
        let mut tail: Option<Vec<Node>> = None;
        let mut p = pos;
        loop {
            let (cond, np) = self.paren(p + 2, limit, "if")?;
            let (body, np) = self.body(np, limit)?;
            p = np;
            if tail.is_none() {
                match self.cond(&cond) {
                    // the branch that runs, with the input and the output redirected: nothing
                    // after it can
                    Cond::Const(true) => tail = Some(body),
                    Cond::Const(false) => {}
                    Cond::Text(t) => branches.push((t, body)),
                }
            }
            let q = skip_ws(s, p, limit);
            if !match_word(s, q, "else") {
                break;
            }
            let r = skip_ws(s, q + 4, limit);
            if match_word(s, r, "if") {
                p = r;
                continue;
            }
            let (b, np) = self.body(r, limit)?;
            p = np;
            if tail.is_none() {
                tail = Some(b);
            }
            break;
        }
        self.compound = true;
        Ok((self.decision(branches, tail.unwrap_or_default()), p))
    }

    /// The structogram of `if … else if … else …`: a decision, or a `case` box for a chain.
    fn decision(&self, branches: Vec<(String, Vec<Node>)>, tail: Vec<Node>) -> Vec<Node> {
        if branches.is_empty() {
            return tail;
        }
        if all_noop(&tail) && branches.iter().all(|b| all_noop(&b.1)) {
            return vec![];
        }
        let has_else = !all_noop(&tail);
        // three ways to go (or more): the cases of one box
        if branches.len() + usize::from(has_else) >= 3 {
            let mut cases: Vec<Case> = branches
                .into_iter()
                .map(|(t, body)| Case {
                    id: super::model::fresh_id(),
                    cond: Some(Rich::plain(&t)),
                    body: seq(body),
                })
                .collect();
            if has_else {
                cases.push(Case {
                    id: super::model::fresh_id(),
                    cond: None,
                    body: seq(tail),
                });
            }
            return vec![node(Kind::Switch { cases })];
        }
        let mut rest = tail;
        for (t, body) in branches.into_iter().rev() {
            rest = vec![node(Kind::If {
                cond: Rich::plain(&t),
                yes: seq(body),
                no: seq(rest),
            })];
        }
        rest
    }

    /// `for (int i = lo; i <= hi; i++)`.
    fn count_header(&self, parts: &[String]) -> Option<Count> {
        let init: Vec<char> = parts[0].chars().collect();
        let (typ, rest) = split_type(&init)?;
        let E::Assign("=", var, lo) = expr::parse(&rest)? else {
            return None;
        };
        let E::Id(var) = *var else {
            return None;
        };
        let E::Bin(op @ ("<" | "<="), v2, hi) = expr::fold(expr::parse(&parts[1])?) else {
            return None;
        };
        if !matches!(&*v2, E::Id(n) if *n == var) {
            return None;
        }
        match expr::parse(&parts[2])? {
            E::Step(x, 1) if matches!(&*x, E::Id(n) if *n == var) => {}
            E::Assign("+=", x, one)
                if matches!(&*x, E::Id(n) if *n == var)
                    && matches!(&*one, E::Num(n) if n == "1") => {}
            _ => return None,
        }
        let mut bounds = Vec::new();
        for b in [&*lo, &*hi] {
            expr::walk(b, &mut |x| {
                if let E::Id(n) = x {
                    bounds.push(n.clone());
                }
            });
        }
        let hi_text = if op == "<=" {
            self.text(&hi)
        } else {
            self.minus_one(&hi)
        };
        let typ = if typ == "var" { "int".to_string() } else { typ };
        Some(Count {
            lo: self.text(&lo),
            lo_raw: rest
                .split_once('=')
                .map_or(String::new(), |x| x.1.trim().to_string()),
            var,
            typ,
            hi: hi_text,
            bounds,
        })
    }

    /// `hi - 1`: the last value of `i < hi`.
    fn minus_one(&self, hi: &E) -> String {
        if let E::Num(n) = hi
            && let Ok(v) = n.parse::<i64>()
        {
            return (v - 1).to_string();
        }
        let t = self.text(hi);
        let flat = matches!(
            hi,
            E::Id(_) | E::Index(..) | E::Member(..) | E::Call(..) | E::Paren(_)
        ) || matches!(hi, E::Bin(o, ..) if matches!(*o, "+" | "-" | "*" | "/" | "%"));
        if flat {
            format!("{t}-1")
        } else {
            format!("({t})-1")
        }
    }

    /// A count loop that only reads or only shows values is one `In:` / `Out:` statement.
    fn collapse(&self, n: Node, var: &str) -> Node {
        let Kind::While { body, .. } = &n.kind else {
            return n;
        };
        let [one] = body.as_slice() else {
            return n;
        };
        let Some(input) = io_kind(one) else {
            return n;
        };
        if input {
            return self.io_node(true, io_items(one));
        }
        let mut items = Vec::new();
        for it in io_items(one) {
            match without_index(&it, var) {
                Some(x) => items.push(x),
                None => return n,
            }
        }
        self.io_node(false, items)
    }

    fn parse_for(&mut self, pos: usize, limit: usize) -> Res<(Vec<Node>, usize)> {
        let (header, p) = self.paren(pos + 3, limit, "for")?;
        let mut parts: Vec<String> = split_top(&header, ';', false)
            .iter()
            .map(|p| p.trim().to_string())
            .collect();
        while parts.len() < 3 {
            parts.push(String::new());
        }
        let mut out = Vec::new();
        let count = self.count_header(&parts);
        match &count {
            Some(c) => self.add_var(&c.var, &c.typ),
            // the loop variable is declared before the variables of the body
            None if !parts[0].is_empty() => match self.declaration(&parts[0]) {
                Some(items) => out.extend(items),
                None => out.extend(self.simple(&parts[0])),
            },
            None => {}
        }
        let (mut body, p) = self.body(p, limit)?;
        self.compound = true;
        if let Some(c) = count {
            let mut changed = HashSet::new();
            assigned(&body, &mut changed);
            if !changed.contains(&c.var) && c.bounds.iter().all(|n| !changed.contains(n)) {
                if !all_noop(&body) {
                    let cond = format!("{}={}..{}", c.var, c.lo, c.hi);
                    let lp = node(Kind::While {
                        cond: Rich::plain(&cond),
                        body: seq(body),
                    });
                    out.push(self.collapse(lp, &c.var));
                }
                return Ok((out, p));
            }
            out.extend(self.simple(&format!("{} = {}", c.var, c.lo_raw)));
        }
        if !parts[2].is_empty() {
            body.extend(self.simple(&parts[2]));
        }
        let c = if parts[1].is_empty() {
            Cond::Const(true)
        } else {
            self.cond(&parts[1])
        };
        if !matches!(c, Cond::Const(false)) && !all_noop(&body) {
            out.push(node(Kind::While {
                cond: Rich::plain(&self.cond_text(c)),
                body: seq(body),
            }));
        }
        Ok((out, p))
    }

    fn parse_foreach(&mut self, pos: usize, limit: usize) -> Res<(Vec<Node>, usize)> {
        let (header, p) = self.paren(pos + 7, limit, "foreach")?;
        let h: Vec<char> = header.trim().chars().collect();
        let (cond, var, coll) = match split_foreach(&h) {
            Some((typ, name, coll)) => {
                self.add_var(&name, &typ);
                let coll = self.expr_text(&coll);
                (format!("{name} in {coll}"), Some(name), coll)
            }
            None => (self.expr_text(&text(&h)), None, String::new()),
        };
        let (body, p) = self.body(p, limit)?;
        self.compound = true;
        // every element shown: the whole collection is
        if let (Some(v), [one]) = (&var, body.as_slice())
            && io_kind(one) == Some(false)
            && io_items(one).iter().all(|i| i == v)
        {
            return Ok((vec![self.io_node(false, vec![coll])], p));
        }
        if all_noop(&body) {
            return Ok((vec![], p));
        }
        let kind = Kind::While {
            cond: Rich::plain(&cond),
            body: seq(body),
        };
        Ok((vec![node(kind)], p))
    }

    fn parse_switch(&mut self, pos: usize, limit: usize) -> Res<(Vec<Node>, usize)> {
        let s = self.s;
        let (expr_raw, p) = self.paren(pos + 6, limit, "switch")?;
        let expr_raw = expr_raw.trim().to_string();
        let p = skip_ws(s, p, limit);
        if s.get(p) != Some(&'{') {
            return Err("expected '{' after switch(...)".into());
        }
        let close = find_matching(s, p)?;
        let or = format!(" {} ", self.w().or);
        let mut cases: Vec<Case> = Vec::new();
        // the conditions of the labels waiting for their body (None: `default`)
        let mut pending: Vec<Option<String>> = Vec::new();
        let mut items: Vec<Node> = Vec::new();
        let mut flush = |pending: &mut Vec<Option<String>>, items: &mut Vec<Node>| {
            if pending.is_empty() {
                return;
            }
            let mut body = std::mem::take(items);
            // the `break` that ends a case is the diagram's own end of the branch
            if matches!(body.last().map(|n| &n.kind), Some(Kind::Statement(t)) if t.text.trim() == "break")
            {
                body.pop();
            }
            let cond = if pending.iter().any(Option::is_none) {
                None
            } else {
                let labels: Vec<String> = pending.iter().flatten().cloned().collect();
                Some(Rich::plain(&labels.join(&or)))
            };
            pending.clear();
            cases.push(Case {
                id: super::model::fresh_id(),
                cond,
                body: seq(body),
            });
        };
        let mut q = p + 1;
        loop {
            q = skip_ws(s, q, close);
            if q >= close {
                break;
            }
            if match_word(s, q, "case") {
                if !items.is_empty() {
                    flush(&mut pending, &mut items);
                }
                let start = skip_ws(s, q + 4, close);
                let mut colon = start;
                let mut depth = 0;
                while colon < close {
                    if let Some(j) = skip_literal(s, colon) {
                        colon = j;
                        continue;
                    }
                    match s[colon] {
                        '(' | '[' | '{' => depth += 1,
                        ')' | ']' | '}' => depth -= 1,
                        ':' if depth == 0 => break,
                        _ => {}
                    }
                    colon += 1;
                }
                let label = text(&s[start..colon.min(close)]).trim().to_string();
                pending.push(Some(self.expr_text(&format!("({expr_raw}) == ({label})"))));
                q = colon + 1;
                continue;
            }
            if match_word(s, q, "default") && s.get(skip_ws(s, q + 7, close)) == Some(&':') {
                if !items.is_empty() {
                    flush(&mut pending, &mut items);
                }
                pending.push(None);
                q = skip_ws(s, q + 7, close) + 1;
                continue;
            }
            let (more, np) = self.statement(q, close, false)?;
            items.extend(more);
            q = np;
        }
        flush(&mut pending, &mut items);
        self.compound = true;
        // the default case is always the last one
        if let Some(i) = cases.iter().position(|c| c.cond.is_none()) {
            let d = cases.remove(i);
            cases.push(d);
        }
        // a switch without a single case does nothing (and the file format has no such node)
        if cases.is_empty() {
            return Ok((vec![], close + 1));
        }
        Ok((vec![node(Kind::Switch { cases })], close + 1))
    }
}

/// `Type name rest` at the start of a statement: (the type, the text after the type).
fn split_type(c: &[char]) -> Option<(String, String)> {
    let n = c.len();
    let w = peek_word(c, 0)?;
    // the keyword types may be followed by `[]`-less names directly
    let mut j = w.chars().count();
    // qualified names: System.Collections.Generic.List
    while c.get(j) == Some(&'.') {
        let part = peek_word(c, j + 1)?;
        j += 1 + part.chars().count();
    }
    if c.get(j) == Some(&'<') {
        let k = find_close_angle(c, j)?;
        j = k + 1;
    }
    if c.get(j) == Some(&'?') {
        j += 1;
    }
    while c.get(j) == Some(&'[') {
        let mut k = j + 1;
        while k < n && (c[k] == ',' || c[k].is_whitespace()) {
            k += 1;
        }
        if c.get(k) != Some(&']') {
            return None;
        }
        j = k + 1;
    }
    let typ = text(&c[..j]);
    if NOT_TYPES.contains(&typ.as_str()) {
        return None;
    }
    let k = skip_ws(c, j, n);
    if k == j || k >= n {
        return None;
    }
    // `x = y`, `a < b` and `f(x)` are not declarations: a name must follow the type
    let name = peek_word(c, k)?;
    let after = skip_ws(c, k + name.chars().count(), n);
    if after < n && c[after] != '=' && c[after] != ',' {
        return None;
    }
    Some((typ, text(&c[k..])))
}

/// The `>` that closes the `<` at `j` (only type characters allowed in between).
fn find_close_angle(c: &[char], j: usize) -> Option<usize> {
    let mut depth = 0;
    for (k, ch) in c.iter().enumerate().skip(j) {
        match ch {
            '<' => depth += 1,
            '>' => {
                depth -= 1;
                if depth == 0 {
                    return Some(k);
                }
            }
            ch if is_word(*ch) || " ,.?[]".contains(*ch) => {}
            _ => return None,
        }
    }
    None
}

/// `Type name in collection` → (type, name, collection).
fn split_foreach(h: &[char]) -> Option<(String, String, String)> {
    let n = h.len();
    for k in 1..n {
        if !h[k].is_whitespace() {
            continue;
        }
        let a = skip_ws(h, k, n);
        let Some(name) = peek_word(h, a) else {
            continue;
        };
        let b = a + name.chars().count();
        let c = skip_ws(h, b, n);
        if c == b || !match_word(h, c, "in") {
            continue;
        }
        let d = skip_ws(h, c + 2, n);
        if d == c + 2 || d >= n {
            continue;
        }
        let typ = text(&h[..k]).trim().to_string();
        if typ.is_empty() {
            continue;
        }
        return Some((typ, name, text(&h[d..]).trim().to_string()));
    }
    None
}

// ------------------------------------------------------------------ finding the methods

struct Method {
    name: String,
    params: String,
    /// The return type as written (`void`, `int`, `int[]`).
    ret: String,
    /// Between the braces.
    body: (usize, usize),
}

const NOT_METHODS: [&str; 32] = [
    "if",
    "while",
    "for",
    "foreach",
    "switch",
    "catch",
    "using",
    "lock",
    "fixed",
    "return",
    "sizeof",
    "typeof",
    "nameof",
    "checked",
    "unchecked",
    "default",
    "new",
    "throw",
    "static",
    "public",
    "private",
    "protected",
    "internal",
    "async",
    "override",
    "virtual",
    "abstract",
    "sealed",
    "extern",
    "readonly",
    "const",
    "partial",
];

/// The type that ends at `w`: `int`, `List<int>`, `int[]`.
fn type_before(s: &[char], w: usize, lo: usize) -> String {
    let (mut k, mut depth) = (w, 0i32);
    while k > lo {
        let c = s[k - 1];
        match c {
            '>' | ')' => depth += 1,
            '<' | '(' => depth -= 1,
            _ => {}
        }
        if depth < 0
            || (depth == 0 && (c.is_whitespace() || !(is_word(c) || ".[]?<>(),".contains(c))))
        {
            break;
        }
        k -= 1;
    }
    text(&s[k..w])
}

/// Is the `(` at `q` the end of `modifiers Type Name(`? The name and where its type ends, if so.
fn signature_at(s: &[char], q: usize, lo: usize) -> Option<(String, usize)> {
    let mut e = q;
    while e > lo && s[e - 1].is_whitespace() {
        e -= 1;
    }
    if e > lo && s[e - 1] == '>' {
        // a generic method: Max<T>(…)
        let mut depth = 0;
        let mut k = e;
        while k > lo {
            k -= 1;
            match s[k] {
                '>' => depth += 1,
                '<' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
        }
        if depth != 0 {
            return None;
        }
        e = k;
    }
    let mut b = e;
    while b > lo && is_word(s[b - 1]) {
        b -= 1;
    }
    if b == e {
        return None;
    }
    let mut w = b;
    while w > lo && s[w - 1].is_whitespace() {
        w -= 1;
    }
    let ws = b - w;
    let type_char = |c: char| is_word(c) || c.is_whitespace() || ".<>[](),?".contains(c);
    if !(ws >= 2 || (ws == 1 && w > lo && type_char(s[w - 1]))) {
        return None;
    }
    let name = text(&s[b..e]);
    (!NOT_METHODS.contains(&name.as_str())).then_some((name, w))
}

fn find_methods(s: &[char]) -> Res<Vec<Method>> {
    let n = s.len();
    let (mut out, mut pos) = (Vec::new(), 0);
    while pos < n {
        let Some((q, (name, type_end))) = (pos..n)
            .find_map(|q| (s[q] == '(').then(|| signature_at(s, q, pos).map(|nm| (q, nm)))?)
        else {
            break;
        };
        let Ok(close) = find_matching(s, q) else {
            pos = q + 1;
            continue;
        };
        let mut after = skip_ws(s, close + 1, n);
        if at(s, after, "where") {
            // a generic constraint: `where T : struct {`
            let brace = (after..n).find(|&i| s[i] == '{');
            let semi = (after..n).find(|&i| s[i] == ';');
            after = match (brace, semi) {
                (Some(b), Some(m)) if m > b => b,
                (Some(b), None) => b,
                _ => n,
            };
        }
        if after < n && s[after] == '{' {
            let end = find_matching(s, after)?;
            out.push(Method {
                name,
                params: text(&s[q + 1..close]),
                ret: type_before(s, type_end, 0),
                body: (after + 1, end),
            });
            pos = end + 1;
        } else {
            // an abstract signature, a property, a delegate, …
            pos = q + 1;
        }
    }
    Ok(out)
}
