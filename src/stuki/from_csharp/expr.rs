//! C# expressions → the specification language's: what a Stuki statement or condition says.
//!
//! [`parse`] reads the expression (the usual operators, calls, indexing, casts, `new`, `?:`,
//! interpolated strings), [`fold`] decides what `Console.Is…Redirected` is and [`Scope::print`]
//! writes the specification's text: `:=` is the caller's, here `==` becomes `=`, `&&` becomes
//! `and` / `és`, `%` becomes `mod`, a division of two integers becomes `div`, `Math.Abs` becomes
//! `abs` and `a.Length` becomes `length(a)`.

/// What an expression is, as far as the translation needs to know (`div` or `/`).
#[derive(Clone, PartialEq, Debug)]
pub enum Ty {
    Int,
    Real,
    Bool,
    Str,
    Char,
    Arr(Box<Ty>),
    /// A tuple, the parts with their names, if they have any: `(bool found, int ind)`.
    Tup(Vec<(Option<String>, Ty)>),
    Other,
}

impl Ty {
    /// The type written in C#: `int`, `double[]`, `List<int>`, `int[,]`.
    pub fn from_cs(t: &str) -> Ty {
        let t = t.trim().trim_end_matches('?').trim();
        if let Some(inner) = t.strip_prefix('(').and_then(|r| r.strip_suffix(')')) {
            return Ty::Tup(
                split_commas(inner)
                    .iter()
                    .map(|part| match part.trim().rsplit_once(char::is_whitespace) {
                        // `int ind`: a named part (a name has no brackets or angle brackets)
                        Some((ty, name))
                            if name.chars().all(|c| c.is_alphanumeric() || c == '_') =>
                        {
                            (Some(name.to_string()), Ty::from_cs(ty))
                        }
                        _ => (None, Ty::from_cs(part)),
                    })
                    .collect(),
            );
        }
        if let Some(inner) = t.strip_suffix(']') {
            let open = inner.rfind('[').unwrap_or(0);
            return Ty::Arr(Box::new(Ty::from_cs(&t[..open])));
        }
        if let Some(inner) = t.strip_prefix("List<").and_then(|r| r.strip_suffix('>')) {
            return Ty::Arr(Box::new(Ty::from_cs(inner)));
        }
        match t {
            "int" | "uint" | "long" | "ulong" | "short" | "ushort" | "byte" | "sbyte" => Ty::Int,
            "double" | "float" | "decimal" => Ty::Real,
            "bool" => Ty::Bool,
            "string" => Ty::Str,
            "char" => Ty::Char,
            _ => Ty::Other,
        }
    }
}

/// The parts of a list at its top level (`int a, Dictionary<int, int> b` has two).
fn split_commas(s: &str) -> Vec<&str> {
    let (mut depth, mut start, mut out) = (0i32, 0, Vec::new());
    for (i, c) in s.char_indices() {
        match c {
            '<' | '(' | '[' => depth += 1,
            '>' | ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                out.push(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(&s[start..]);
    out
}

/// Which part of a tuple `.name` is: `Item2` and `2` are the second, `found` is its name.
fn tuple_part(parts: &[(Option<String>, Ty)], name: &str) -> Option<usize> {
    let digits = name.strip_prefix("Item").unwrap_or(name);
    match digits.parse::<usize>() {
        Ok(i) => i.checked_sub(1).filter(|i| *i < parts.len()),
        Err(_) => parts.iter().position(|(n, _)| n.as_deref() == Some(name)),
    }
}

#[derive(Clone, Debug)]
pub enum E {
    Num(String),
    Str(String),
    Chr(String),
    Bool(bool),
    Null,
    Id(String),
    Index(Box<E>, Vec<E>),
    Member(Box<E>, String),
    Call(Box<E>, Vec<E>),
    Un(&'static str, Box<E>),
    Bin(&'static str, Box<E>, Box<E>),
    Cond(Box<E>, Box<E>, Box<E>),
    Assign(&'static str, Box<E>, Box<E>),
    /// `x++`, `--x`: +1 or -1.
    Step(Box<E>, i32),
    Cast(String, Box<E>),
    Paren(Box<E>),
    New {
        ty: String,
        dims: Vec<E>,
        init: Option<Vec<E>>,
        array: bool,
    },
    /// An interpolated string: the expressions between its braces.
    Interp(Vec<E>),
    Tuple(Vec<E>),
    /// `out x`, `ref x`, `out int x`.
    Out(Box<E>),
}

// ------------------------------------------------------------------------- lexing

#[derive(Clone, PartialEq, Debug)]
enum T {
    Id(String),
    Num(String),
    Str(String),
    Chr(String),
    Interp(String),
    Op(&'static str),
}

const OPS: [&str; 51] = [
    "<<=", ">>=", "??=", "=>", "++", "--", "==", "!=", "<=", ">=", "&&", "||", "+=", "-=", "*=",
    "/=", "%=", "&=", "|=", "^=", "<<", ">>", "??", "?.", "+", "-", "*", "/", "%", "<", ">", "=",
    "!", "&", "|", "^", "~", "?", ":", ".", ",", "(", ")", "[", "]", "{", "}", ";", "@", "#", "$",
];

fn lex(src: &str) -> Option<Vec<T>> {
    let s: Vec<char> = src.chars().collect();
    let mut out = vec![];
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        if c.is_whitespace() {
            i += 1;
        } else if c.is_ascii_digit() || (c == '.' && s.get(i + 1).is_some_and(char::is_ascii_digit))
        {
            let start = i;
            let hex = c == '0' && matches!(s.get(i + 1), Some('x' | 'X'));
            i += 1;
            while i < s.len() {
                let d = s[i];
                let exp = !hex && matches!(d, 'e' | 'E') && matches!(s.get(i + 1), Some('+' | '-'));
                if d.is_ascii_alphanumeric()
                    || d == '_'
                    || (d == '.' && s.get(i + 1).is_some_and(char::is_ascii_digit))
                {
                    i += 1;
                } else if exp {
                    i += 2;
                } else {
                    break;
                }
            }
            out.push(T::Num(s[start..i].iter().collect()));
        } else if c.is_alphabetic()
            || c == '_'
            || (c == '@' && s.get(i + 1).is_some_and(|d| d.is_alphabetic() || *d == '_'))
        {
            let start = i + usize::from(c == '@');
            i = start;
            while i < s.len() && (s[i].is_alphanumeric() || s[i] == '_') {
                i += 1;
            }
            out.push(T::Id(s[start..i].iter().collect()));
        } else if c == '"' || c == '\'' {
            let end = literal_end(&s, i, false)?;
            let text: String = s[i..end].iter().collect();
            out.push(if c == '"' { T::Str(text) } else { T::Chr(text) });
            i = end;
        } else if (c == '$' || c == '@')
            && s[i + 1..]
                .iter()
                .take(2)
                .position(|d| *d == '"')
                .is_some_and(|k| s[i + 1..i + 1 + k].iter().all(|d| matches!(d, '$' | '@')))
        {
            let q = s[i..].iter().position(|d| *d == '"')? + i;
            let interp = s[i..q].contains(&'$');
            let verbatim = s[i..q].contains(&'@');
            let end = literal_end(&s, q, interp)?;
            let _ = verbatim;
            let text: String = s[q..end].iter().collect();
            out.push(if interp {
                T::Interp(text)
            } else {
                T::Str(text)
            });
            i = end;
        } else {
            let op = OPS
                .iter()
                .find(|op| op.chars().zip(i..).all(|(a, j)| s.get(j) == Some(&a)))?;
            out.push(T::Op(op));
            i += op.chars().count();
        }
    }
    Some(out)
}

/// The index after the literal that starts with the quote at `i`.
fn literal_end(s: &[char], i: usize, interp: bool) -> Option<usize> {
    let q = s[i];
    let verbatim = i > 0 && (s[i - 1] == '@' || (i > 1 && s[i - 2] == '@'));
    let mut j = i + 1;
    let mut depth = 0;
    while j < s.len() {
        let c = s[j];
        if interp && c == '{' {
            if depth == 0 && s.get(j + 1) == Some(&'{') {
                j += 2;
                continue;
            }
            depth += 1;
        } else if interp && c == '}' && depth > 0 {
            depth -= 1;
        } else if c == '\\' && !verbatim && depth == 0 {
            j += 2;
            continue;
        } else if c == q && depth == 0 {
            if verbatim && s.get(j + 1) == Some(&q) {
                j += 2;
                continue;
            }
            return Some(j + 1);
        }
        j += 1;
    }
    None
}

/// The expressions of the braces of an interpolated string (`{n,5:D2}` → `n`).
fn interpolated(lit: &str) -> Option<Vec<E>> {
    let s: Vec<char> = lit.chars().collect();
    let mut out = vec![];
    let mut i = 1;
    while i < s.len() {
        match s[i] {
            '{' if s.get(i + 1) == Some(&'{') => i += 2,
            '{' => {
                let (mut depth, mut j) = (0, i);
                let mut cut = None;
                while j < s.len() {
                    match s[j] {
                        '(' | '[' | '{' => depth += 1,
                        ')' | ']' | '}' => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        ':' | ',' if depth == 1 && cut.is_none() => cut = Some(j),
                        _ => {}
                    }
                    j += 1;
                }
                let end = cut.unwrap_or(j);
                let inner: String = s[i + 1..end.min(s.len())].iter().collect();
                out.push(parse(&inner)?);
                i = j + 1;
            }
            _ => i += 1,
        }
    }
    Some(out)
}

// ------------------------------------------------------------------------ parsing

struct P {
    t: Vec<T>,
    i: usize,
}

const LEVELS: [&[&str]; 11] = [
    &["??"],
    &["||"],
    &["&&"],
    &["|"],
    &["^"],
    &["&"],
    &["==", "!="],
    &["<", ">", "<=", ">="],
    &["<<", ">>"],
    &["+", "-"],
    &["*", "/", "%"],
];

const ASSIGN: [&str; 11] = [
    "=", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "<<=", ">>=",
];

/// Parses a whole C# expression; `None` when it is something the translation does not know.
pub fn parse(src: &str) -> Option<E> {
    let mut p = P { t: lex(src)?, i: 0 };
    let e = p.assign()?;
    (p.i == p.t.len()).then_some(e)
}

impl P {
    fn peek(&self) -> Option<&T> {
        self.t.get(self.i)
    }

    fn op(&self) -> Option<&'static str> {
        match self.peek() {
            Some(T::Op(o)) => Some(o),
            _ => None,
        }
    }

    fn eat(&mut self, o: &str) -> bool {
        if self.op() == Some(o) {
            self.i += 1;
            true
        } else {
            false
        }
    }

    fn assign(&mut self) -> Option<E> {
        let l = self.ternary()?;
        if let Some(o) = self.op()
            && let Some(a) = ASSIGN.iter().find(|a| **a == o)
        {
            self.i += 1;
            let r = self.assign()?;
            return Some(E::Assign(a, Box::new(l), Box::new(r)));
        }
        Some(l)
    }

    fn ternary(&mut self) -> Option<E> {
        let c = self.binary(0)?;
        if self.op() == Some("?") {
            self.i += 1;
            let a = self.assign()?;
            if !self.eat(":") {
                return None;
            }
            let b = self.assign()?;
            return Some(E::Cond(Box::new(c), Box::new(a), Box::new(b)));
        }
        Some(c)
    }

    fn binary(&mut self, level: usize) -> Option<E> {
        if level == LEVELS.len() {
            return self.unary();
        }
        let mut l = self.binary(level + 1)?;
        while let Some(o) = self.op()
            && let Some(found) = LEVELS[level].iter().find(|x| **x == o)
        {
            self.i += 1;
            let r = self.binary(level + 1)?;
            l = E::Bin(found, Box::new(l), Box::new(r));
        }
        Some(l)
    }

    fn unary(&mut self) -> Option<E> {
        match self.op() {
            Some("!") => {
                self.i += 1;
                Some(E::Un("!", Box::new(self.unary()?)))
            }
            Some("-") => {
                self.i += 1;
                Some(E::Un("-", Box::new(self.unary()?)))
            }
            Some("+") => {
                self.i += 1;
                self.unary()
            }
            Some("~") => {
                self.i += 1;
                Some(E::Un("~", Box::new(self.unary()?)))
            }
            Some("++" | "--") => {
                let d = if self.op() == Some("++") { 1 } else { -1 };
                self.i += 1;
                Some(E::Step(Box::new(self.unary()?), d))
            }
            Some("(") => {
                // a cast: `(int)x`, `(double)(a + b)`, `(int[])o`
                if let Some(T::Id(ty)) = self.t.get(self.i + 1)
                    && is_builtin_type(ty)
                {
                    let mut j = self.i + 2;
                    while self.t.get(j) == Some(&T::Op("["))
                        && self.t.get(j + 1) == Some(&T::Op("]"))
                    {
                        j += 2;
                    }
                    if self.t.get(j) == Some(&T::Op(")")) {
                        let text = self.t[self.i + 1..j]
                            .iter()
                            .map(|t| match t {
                                T::Id(s) => s.clone(),
                                T::Op(o) => (*o).to_string(),
                                _ => String::new(),
                            })
                            .collect::<String>();
                        self.i = j + 1;
                        return Some(E::Cast(text, Box::new(self.unary()?)));
                    }
                }
                self.postfix()
            }
            _ => self.postfix(),
        }
    }

    fn args(&mut self, close: &str) -> Option<Vec<E>> {
        let mut v = vec![];
        if self.eat(close) {
            return Some(v);
        }
        loop {
            v.push(self.assign()?);
            if self.eat(",") {
                continue;
            }
            return self.eat(close).then_some(v);
        }
    }

    fn postfix(&mut self) -> Option<E> {
        let mut e = self.primary()?;
        loop {
            match self.op() {
                Some("." | "?.") => {
                    self.i += 1;
                    let Some(T::Id(name)) = self.peek().cloned() else {
                        return None;
                    };
                    self.i += 1;
                    e = E::Member(Box::new(e), name);
                }
                Some("[") => {
                    self.i += 1;
                    let idx = self.args("]")?;
                    e = E::Index(Box::new(e), idx);
                }
                Some("(") => {
                    self.i += 1;
                    let a = self.args(")")?;
                    e = E::Call(Box::new(e), a);
                }
                Some("++") => {
                    self.i += 1;
                    e = E::Step(Box::new(e), 1);
                }
                Some("--") => {
                    self.i += 1;
                    e = E::Step(Box::new(e), -1);
                }
                _ => return Some(e),
            }
        }
    }

    fn primary(&mut self) -> Option<E> {
        let t = self.peek()?.clone();
        self.i += 1;
        match t {
            T::Num(n) => Some(E::Num(n)),
            T::Str(s) => Some(E::Str(s)),
            T::Chr(s) => Some(E::Chr(s)),
            T::Interp(s) => Some(E::Interp(interpolated(&s)?)),
            T::Op("(") => {
                let first = self.assign()?;
                if self.eat(",") {
                    let mut v = vec![first];
                    loop {
                        v.push(self.assign()?);
                        if !self.eat(",") {
                            break;
                        }
                    }
                    return self.eat(")").then_some(E::Tuple(v));
                }
                self.eat(")").then(|| E::Paren(Box::new(first)))
            }
            T::Id(w) => match w.as_str() {
                "true" => Some(E::Bool(true)),
                "false" => Some(E::Bool(false)),
                "null" => Some(E::Null),
                "new" => self.new_expr(),
                "out" | "ref" | "in" => {
                    // `out int x`: the type is skipped
                    if matches!(self.t.get(self.i), Some(T::Id(_)))
                        && matches!(self.t.get(self.i + 1), Some(T::Id(_)))
                    {
                        self.i += 1;
                    }
                    Some(E::Out(Box::new(self.postfix()?)))
                }
                _ => Some(E::Id(w)),
            },
            T::Op(_) => None,
        }
    }

    /// The items of `{ 1, 2, { 3, 4 } }`, after the opening brace.
    fn init_list(&mut self) -> Option<Vec<E>> {
        let mut v = vec![];
        if self.eat("}") {
            return Some(v);
        }
        loop {
            if self.eat("{") {
                let inner = self.init_list()?;
                v.push(E::New {
                    ty: String::new(),
                    dims: vec![],
                    init: Some(inner),
                    array: true,
                });
            } else {
                v.push(self.assign()?);
            }
            if self.eat(",") {
                if self.eat("}") {
                    return Some(v);
                }
                continue;
            }
            return self.eat("}").then_some(v);
        }
    }

    fn new_expr(&mut self) -> Option<E> {
        let mut ty = String::new();
        let mut depth = 0;
        while let Some(t) = self.peek() {
            match t {
                T::Id(w) => ty.push_str(w),
                T::Op(".") => ty.push('.'),
                T::Op("<") => {
                    depth += 1;
                    ty.push('<');
                }
                T::Op(">") if depth > 0 => {
                    depth -= 1;
                    ty.push('>');
                }
                T::Op(",") if depth > 0 => ty.push(','),
                T::Op("?") if depth == 0 => ty.push('?'),
                T::Op("(" | "[" | "{") if depth == 0 => break,
                _ => return None,
            }
            self.i += 1;
        }
        let mut dims = vec![];
        let mut array = false;
        if self.op() == Some("[") {
            array = true;
            self.i += 1;
            // `new int[,]`: no sizes, only the commas
            let mut commas = false;
            while self.eat(",") {
                commas = true;
            }
            if !self.eat("]") {
                if commas {
                    return None;
                }
                dims = self.args("]")?;
            }
            // `new int[n][]`: more brackets
            while self.op() == Some("[") {
                self.i += 1;
                self.args("]")?;
            }
        } else if self.op() == Some("(") {
            self.i += 1;
            self.args(")")?;
        }
        let mut init = None;
        if self.op() == Some("{") {
            self.i += 1;
            init = Some(self.init_list()?);
        }
        Some(E::New {
            ty,
            dims,
            init,
            array,
        })
    }
}

fn is_builtin_type(w: &str) -> bool {
    matches!(
        w,
        "int"
            | "uint"
            | "long"
            | "ulong"
            | "short"
            | "ushort"
            | "byte"
            | "sbyte"
            | "double"
            | "float"
            | "decimal"
            | "bool"
            | "char"
            | "string"
            | "object"
    )
}

// ------------------------------------------------------------------------ folding

fn console_flag(e: &E) -> bool {
    let E::Member(base, name) = e else {
        return false;
    };
    matches!(
        name.as_str(),
        "IsInputRedirected" | "IsOutputRedirected" | "IsErrorRedirected"
    ) && is_console(base)
}

/// `Console` or `System.Console`.
pub fn is_console(e: &E) -> bool {
    match e {
        E::Id(n) => n == "Console",
        E::Member(b, n) => n == "Console" && matches!(&**b, E::Id(s) if s == "System"),
        _ => false,
    }
}

/// The program runs with the input and the output redirected: `Console.Is…Redirected` is `true`,
/// and what follows from that is worked out.
pub fn fold(e: E) -> E {
    match e {
        e if console_flag(&e) => E::Bool(true),
        E::Paren(x) => match fold(*x) {
            b @ E::Bool(_) => b,
            x => E::Paren(Box::new(x)),
        },
        E::Un("!", x) => match fold(*x) {
            E::Bool(b) => E::Bool(!b),
            x => E::Un("!", Box::new(x)),
        },
        E::Bin(op @ ("&&" | "&"), a, b) => match (fold(*a), fold(*b)) {
            (E::Bool(true), x) | (x, E::Bool(true)) => x,
            (E::Bool(false), _) | (_, E::Bool(false)) => E::Bool(false),
            (a, b) => E::Bin(op, Box::new(a), Box::new(b)),
        },
        E::Bin(op @ ("||" | "|"), a, b) => match (fold(*a), fold(*b)) {
            (E::Bool(false), x) | (x, E::Bool(false)) => x,
            (E::Bool(true), _) | (_, E::Bool(true)) => E::Bool(true),
            (a, b) => E::Bin(op, Box::new(a), Box::new(b)),
        },
        E::Bin(op @ ("==" | "!="), a, b) => match (fold(*a), fold(*b)) {
            (E::Bool(x), E::Bool(y)) => E::Bool((x == y) == (op == "==")),
            (a, b) => E::Bin(op, Box::new(a), Box::new(b)),
        },
        E::Cond(c, a, b) => match fold(*c) {
            E::Bool(true) => fold(*a),
            E::Bool(false) => fold(*b),
            c => E::Cond(Box::new(c), Box::new(fold(*a)), Box::new(fold(*b))),
        },
        e => e,
    }
}

/// Is this a call of `Console.<name>` (or `Console.Out/In/Error.<name>`)? The stream, if any,
/// and the name.
pub fn console_call(e: &E) -> Option<(Option<&str>, &str, &[E])> {
    let E::Call(callee, args) = e else {
        return None;
    };
    let E::Member(base, name) = &**callee else {
        return None;
    };
    if is_console(base) {
        return Some((None, name, args));
    }
    if let E::Member(inner, stream) = &**base
        && is_console(inner)
        && matches!(stream.as_str(), "Out" | "In" | "Error")
    {
        return Some((Some(stream), name, args));
    }
    None
}

// ----------------------------------------------------------------------- printing

/// How the specification is written: its words and what the variables are.
pub struct Scope<'a> {
    pub hu: bool,
    /// The type of a variable; a method is asked for as `name()`.
    pub ty_of: &'a dyn Fn(&str) -> Ty,
}

fn atomic(e: &E) -> bool {
    matches!(
        e,
        E::Num(_)
            | E::Str(_)
            | E::Chr(_)
            | E::Bool(_)
            | E::Id(_)
            | E::Index(..)
            | E::Member(..)
            | E::Call(..)
            | E::Paren(_)
            | E::Tuple(_)
    )
}

impl Scope<'_> {
    pub fn ty(&self, e: &E) -> Ty {
        match e {
            E::Num(n) => {
                let hex = n.starts_with("0x") || n.starts_with("0X");
                let real = !hex
                    && (n.contains('.')
                        || n.contains(['e', 'E'])
                        || n.ends_with(['f', 'F', 'd', 'D', 'm', 'M']));
                if real { Ty::Real } else { Ty::Int }
            }
            E::Str(_) | E::Interp(_) => Ty::Str,
            E::Chr(_) => Ty::Char,
            E::Bool(_) | E::Un("!", _) => Ty::Bool,
            E::Id(n) => (self.ty_of)(n),
            E::Index(b, _) => match self.ty(b) {
                Ty::Arr(t) => *t,
                Ty::Str => Ty::Char,
                _ => Ty::Other,
            },
            E::Member(b, n) => match self.ty(b) {
                Ty::Tup(parts) => tuple_part(&parts, n).map_or(Ty::Other, |i| parts[i].1.clone()),
                _ if n == "Length" || n == "Count" => Ty::Int,
                _ => Ty::Other,
            },
            E::Call(callee, args) => match &**callee {
                E::Id(f) => (self.ty_of)(&format!("{f}()")),
                E::Member(b, m) => match (&**b, m.as_str()) {
                    (E::Id(t), "Parse") if is_builtin_type(t) => Ty::from_cs(t),
                    (E::Id(c), m) if c == "Convert" => match m {
                        "ToInt32" | "ToInt64" | "ToInt16" => Ty::Int,
                        "ToDouble" | "ToDecimal" | "ToSingle" => Ty::Real,
                        "ToBoolean" => Ty::Bool,
                        _ => Ty::Other,
                    },
                    (E::Id(c), m) if c == "Math" => match m {
                        "Abs" | "Max" | "Min" => args
                            .iter()
                            .map(|a| self.ty(a))
                            .reduce(|x, y| join(&x, &y))
                            .unwrap_or(Ty::Other),
                        _ => Ty::Real,
                    },
                    _ => Ty::Other,
                },
                _ => Ty::Other,
            },
            E::Un(_, x) | E::Paren(x) => self.ty(x),
            E::Bin(op, a, b) => match *op {
                "&&" | "||" | "==" | "!=" | "<" | ">" | "<=" | ">=" => Ty::Bool,
                "&" | "|" if self.ty(a) == Ty::Bool => Ty::Bool,
                "+" if self.ty(a) == Ty::Str || self.ty(b) == Ty::Str => Ty::Str,
                _ => join(&self.ty(a), &self.ty(b)),
            },
            E::Cond(_, a, _) => self.ty(a),
            E::Assign(_, l, _) | E::Step(l, _) => self.ty(l),
            E::Cast(t, _) => Ty::from_cs(t),
            _ => Ty::Other,
        }
    }

    fn word(&self, hu: &'static str, en: &'static str) -> &'static str {
        if self.hu { hu } else { en }
    }

    /// The text of `e` in the specification's language.
    pub fn print(&self, e: &E) -> String {
        match e {
            E::Num(n) => number(n),
            E::Str(s) | E::Chr(s) => s.clone(),
            E::Bool(b) => match (b, self.hu) {
                (true, true) => "igaz".into(),
                (false, true) => "hamis".into(),
                (true, false) => "true".into(),
                (false, false) => "false".into(),
            },
            E::Null => "null".into(),
            E::Id(n) => n.clone(),
            E::Index(b, idx) => {
                let mut all: Vec<&E> = idx.iter().collect();
                let mut base = &**b;
                // `t[i][j]` is `t[i,j]`
                while let E::Index(b2, idx2) = base {
                    let mut v: Vec<&E> = idx2.iter().collect();
                    v.extend(all);
                    all = v;
                    base = b2;
                }
                let inner: Vec<String> = all.iter().map(|i| self.print(i)).collect();
                format!("{}[{}]", self.print(base), inner.join(","))
            }
            E::Member(b, n) => {
                // the specification's tuples have positions only: `.Item1` and `.found` are `.1`
                if let Ty::Tup(parts) = self.ty(b)
                    && let Some(i) = tuple_part(&parts, n)
                {
                    return format!("{}.{}", self.print(b), i + 1);
                }
                if n == "Length" || n == "Count" {
                    return format!("length({})", self.print(b));
                }
                // a tuple of a kind that is not known: `.Item2` is still the second part
                if let Some(d) = n
                    .strip_prefix("Item")
                    .filter(|d| d.parse::<usize>().is_ok())
                {
                    return format!("{}.{d}", self.print(b));
                }
                format!("{}.{n}", self.print(b))
            }
            E::Call(callee, args) => self.call(e, callee, args),
            E::Un("!", x) => format!("{} {}", self.word("nem", "not"), self.operand(x)),
            E::Un(op, x) if *op == "-" => format!("-{}", self.operand(x)),
            E::Un(op, x) => format!("{op}{}", self.operand(x)),
            E::Bin(op, a, b) => self.bin(op, a, b),
            E::Cond(c, a, b) => format!(
                "{{{}, {} {}; {} {}}}",
                self.print(a),
                self.word("ha", "if"),
                self.print(c),
                self.print(b),
                self.word("egyébként", "otherwise")
            ),
            E::Assign(op, l, r) => self.assignment(op, l, r),
            E::Step(l, d) => {
                let l = self.print(l);
                format!("{l}:={l}{}1", if *d > 0 { '+' } else { '-' })
            }
            E::Cast(_, x) => self.print(x),
            E::Paren(x) if atomic(x) => self.print(x),
            E::Paren(x) => format!("({})", self.print(x)),
            E::New {
                init: Some(items), ..
            } => format!(
                "[{}]",
                items
                    .iter()
                    .map(|i| self.print(i))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            E::New { ty, .. } => format!("new {ty}"),
            E::Interp(parts) => parts
                .iter()
                .map(|p| self.print(p))
                .collect::<Vec<_>>()
                .join("+"),
            E::Tuple(v) => format!(
                "({})",
                v.iter()
                    .map(|i| self.print(i))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            E::Out(x) => self.print(x),
        }
    }

    /// The operand of `not` and of a minus: in parentheses unless it is one piece.
    fn operand(&self, x: &E) -> String {
        if atomic(x) {
            self.print(x)
        } else {
            format!("({})", self.print(x))
        }
    }

    fn assignment(&self, op: &str, l: &E, r: &E) -> String {
        let (lt, rt) = (self.print(l), self.print(r));
        match op {
            "=" => format!("{lt}:={rt}"),
            _ => {
                let bin = op.trim_end_matches('=');
                let sym = bin_sym(bin);
                format!("{lt}:={}", self.bin_text(sym, bin, &lt, &rt, l, r))
            }
        }
    }

    fn bin(&self, op: &str, a: &E, b: &E) -> String {
        let (at, bt) = (self.print(a), self.print(b));
        self.bin_text(bin_sym(op), op, &at, &bt, a, b)
    }

    /// `a op b`; the operands are already printed (`at`, `bt`).
    fn bin_text(&self, sym: &str, op: &str, at: &str, bt: &str, a: &E, b: &E) -> String {
        let wrap = |t: &str, e: &E, tight: bool| {
            let low = match e {
                E::Bin(o, ..) => {
                    let low = matches!(*o, "&&" | "||" | "&" | "|" | "??");
                    let cmp = matches!(*o, "==" | "!=" | "<" | ">" | "<=" | ">=");
                    let add = matches!(*o, "+" | "-");
                    low || cmp || (tight && add)
                }
                E::Cond(..) | E::Assign(..) => true,
                _ => false,
            };
            if low { format!("({t})") } else { t.to_string() }
        };
        let tight = matches!(op, "*" | "/" | "%");
        match op {
            "&&" | "||" | "&" | "|" => {
                let logic = op.len() == 2 || self.ty(a) == Ty::Bool || self.ty(b) == Ty::Bool;
                if logic {
                    let w = if op.starts_with('&') {
                        self.word("és", "and")
                    } else {
                        self.word("vagy", "or")
                    };
                    return format!("{at} {w} {bt}");
                }
                format!("{at} {op} {bt}")
            }
            "%" => format!("{} mod {}", wrap(at, a, tight), wrap(bt, b, true)),
            "/" => {
                let ints = self.ty(a) == Ty::Int && self.ty(b) == Ty::Int;
                if ints {
                    format!("{} div {}", wrap(at, a, tight), wrap(bt, b, true))
                } else {
                    format!("{}/{}", wrap(at, a, tight), wrap(bt, b, true))
                }
            }
            "*" => format!("{}*{}", wrap(at, a, tight), wrap(bt, b, true)),
            "-" => format!("{at}-{}", wrap(bt, b, true)),
            "+" => format!("{at}+{bt}"),
            "==" | "!=" | "<" | ">" | "<=" | ">=" => format!("{at}{sym}{bt}"),
            _ => format!("{at} {op} {bt}"),
        }
    }

    fn call(&self, whole: &E, callee: &E, args: &[E]) -> String {
        let list = |v: &[E]| {
            v.iter()
                .map(|a| self.print(a))
                .collect::<Vec<_>>()
                .join(", ")
        };
        match callee {
            E::Id(f) => format!("{f}({})", list(args)),
            E::Member(b, m) => match (&**b, m.as_str(), args) {
                // `int.Parse(x)`, `Convert.ToInt32(x)`, `x.ToString()`: the value itself
                (E::Id(t), "Parse", [x]) if is_builtin_type(t) => self.print(x),
                (E::Id(c), m, [x]) if c == "Convert" && m.starts_with("To") => self.print(x),
                (x, "ToString", []) => self.print(x),
                (E::Id(c), "Abs", [x]) if c == "Math" => format!("abs({})", self.print(x)),
                (E::Id(c), "Sqrt", [x]) if c == "Math" => format!("sqrt({})", self.print(x)),
                (E::Id(c), "Round", [x]) if c == "Math" => format!("round({})", self.print(x)),
                (E::Id(c), "Max" | "Min", [x, y]) if c == "Math" && atomic(x) && atomic(y) => {
                    let cmp = if m == "Max" { ">" } else { "<" };
                    let (xt, yt) = (self.print(x), self.print(y));
                    format!(
                        "{{{xt}, {} {xt}{cmp}{yt}; {yt} {}}}",
                        self.word("ha", "if"),
                        self.word("egyébként", "otherwise")
                    )
                }
                _ => format!("{}.{m}({})", self.print(b), list(args)),
            },
            _ => {
                let _ = whole;
                format!("{}({})", self.print(callee), list(args))
            }
        }
    }
}

fn bin_sym(op: &str) -> &str {
    match op {
        "==" => "=",
        "!=" => "≠",
        "<=" => "≤",
        ">=" => "≥",
        o => o,
    }
}

fn join(a: &Ty, b: &Ty) -> Ty {
    match (a, b) {
        (Ty::Int, Ty::Int) => Ty::Int,
        (Ty::Real, Ty::Real | Ty::Int) | (Ty::Int, Ty::Real) => Ty::Real,
        _ => Ty::Other,
    }
}

/// `5L` → `5`, `1_000` → `1000`, `2.5f` → `2.5`.
fn number(n: &str) -> String {
    let hex = n.starts_with("0x") || n.starts_with("0X");
    let t: String = n.chars().filter(|c| *c != '_').collect();
    if hex {
        return t;
    }
    t.trim_end_matches(['u', 'U', 'l', 'L', 'f', 'F', 'd', 'D', 'm', 'M'])
        .to_string()
}

/// The name an assignment target changes: `a` for `a`, `a[i]` and `a[i][j]`.
pub fn base_name(e: &E) -> Option<&str> {
    match e {
        E::Id(n) => Some(n),
        E::Index(b, _) | E::Member(b, _) => base_name(b),
        E::Paren(x) | E::Out(x) => base_name(x),
        _ => None,
    }
}

/// Everything under `e`, itself first.
pub fn walk<'a>(e: &'a E, f: &mut impl FnMut(&'a E)) {
    f(e);
    match e {
        E::Index(b, v) | E::Call(b, v) => {
            walk(b, f);
            v.iter().for_each(|x| walk(x, f));
        }
        E::Member(b, _) | E::Un(_, b) | E::Step(b, _) | E::Cast(_, b) | E::Paren(b) | E::Out(b) => {
            walk(b, f);
        }
        E::Bin(_, a, b) | E::Assign(_, a, b) => {
            walk(a, f);
            walk(b, f);
        }
        E::Cond(a, b, c) => {
            walk(a, f);
            walk(b, f);
            walk(c, f);
        }
        E::New { dims, init, .. } => {
            dims.iter().for_each(|x| walk(x, f));
            init.iter().flatten().for_each(|x| walk(x, f));
        }
        E::Interp(v) | E::Tuple(v) => v.iter().for_each(|x| walk(x, f)),
        _ => {}
    }
}
