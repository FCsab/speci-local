//! Tests of the C# → Stuki conversion.

use super::*;
use crate::parser::parse;
use crate::stuki::outline::outline;

const COUNT: &str =
    "Be:\nn∈N,\nszamok∈N[1..n]\nKi:\ndb∈N\nEf:\n-\nUf:\ndb=DARAB(i=1..n, szamok[i] mod 2 = 1)\n";

fn ctx(spec: &str) -> Context {
    Context::from_spec(&parse(spec).unwrap_or_else(|e| panic!("{}", e[0].title)))
}

fn conv(cs: &str) -> String {
    let c = from_csharp(cs).unwrap_or_else(|e| panic!("{e}"));
    outline(&c.program)
}

fn main_of(body: &str) -> String {
    conv(&format!("class P {{ static void Main() {{ {body} }} }}"))
}

#[test]
fn assignments_and_operators_are_the_specifications() {
    let out = main_of(
        "int a = 5; int b; double r; bool k; b = a * 2 + 1; a++; a += 3; b -= a; \
         k = a >= 3 && !(b != 2) || a == 1; r = a / 2.0; b = a / 2; b = a % 3;",
    );
    assert_eq!(
        out,
        "== Main\nvars a, b:Integer, r:Real, k:Boolean\n\
         a:=5\nb:=a*2+1\na:=a+1\na:=a+3\nb:=b-a\n\
         k:=a≥3 and not (b≠2) or a=1\nr:=a/2.0\nb:=a div 2\nb:=a mod 3\n"
    );
}

#[test]
fn hungarian_words_with_a_hungarian_specification() {
    let c = Context {
        hungarian: true,
        ..Context::default()
    };
    let r = from_csharp_with(
        "class P { static void Main() { int a = 1; bool k = a > 0 && a < 5 || !(a == 2); } }",
        &c,
    )
    .unwrap();
    let o = outline(&r.program);
    assert!(o.contains("k:=a>0 és a<5 vagy nem (a=2)"), "{o}");
    assert!(
        o.contains("a, k:") || o.contains("Egész") && o.contains("Logikai"),
        "{o}"
    );
}

#[test]
fn for_loops_are_count_loops_when_they_can_be() {
    let out = main_of(
        "int s = 0; for (int i = 1; i <= 10; i++) { s += i; } for (int j = 0; j < 5; j++) s = s + j;",
    );
    assert!(out.contains("[while i=1..10]\n  s:=s+i\n"), "{out}");
    assert!(out.contains("[while j=0..4]\n  s:=s+j\n"), "{out}");
    // the loop variable is changed in the body: the long way round
    let out = main_of("int s = 0; for (int i = 0; i < 10; i++) { if (s > 3) { i++; } s += i; }");
    assert!(out.contains("i:=0\n[while i<10]"), "{out}");
    assert!(out.contains("i:=i+1\n"), "{out}");
    // the bound is changed in the body
    let out = main_of("int n = 9; int s = 0; for (int i = 0; i < n; i++) { n--; s += i; }");
    assert!(out.contains("[while i<n]"), "{out}");
    // counting down
    let out = main_of("int s = 0; for (int i = 5; i >= 1; i--) { s += i; }");
    assert!(out.contains("i:=5\n[while i≥1]"), "{out}");
    assert!(out.contains("i:=i-1"), "{out}");
}

#[test]
fn input_and_output_are_one_statement_each() {
    let out = main_of(
        "Console.WriteLine(\"How many?\"); int n = int.Parse(Console.ReadLine()); \
         string[] sor = Console.ReadLine().Split(' '); int[] a = new int[n + 1]; \
         for (int j = 1; j <= n; j++) { a[j] = int.Parse(sor[j - 1]); } \
         int s = 0; for (int i = 1; i <= n; i++) s += a[i]; \
         Console.WriteLine(\"sum: \" + s); \
         for (int i = 1; i <= n; i++) Console.Write(a[i] + \" \"); Console.WriteLine();",
    );
    assert_eq!(
        out,
        "== Main\nvars n, s, i:Integer, a:Array[1..:Integer]\n\
         In: n, a\ns:=0\n[while i=1..n]\n  s:=s+a[i]\nOut: s, a\n"
    );
}

#[test]
fn what_works_only_at_a_console_is_ignored() {
    let out = main_of(
        "Console.Clear(); Console.ForegroundColor = ConsoleColor.Red; Console.Title = \"x\"; \
         int a = 1; Console.Error.WriteLine(\"oops\"); Console.ReadKey(); Console.Beep(); \
         Console.SetCursorPosition(0, 0); Thread.Sleep(100); a = 2;",
    );
    assert_eq!(out, "== Main\nvars a:Integer\na:=1\na:=2\n");
}

#[test]
fn redirected_is_true() {
    let out = main_of(
        "int n; \
         if (Console.IsInputRedirected) { n = int.Parse(Console.ReadLine()); } \
         else { Console.Write(\"n: \"); n = int.Parse(Console.ReadLine()); n = n * 100; } \
         if (!Console.IsOutputRedirected) { Console.WriteLine(\"nice\"); n = 0; } \
         if (Console.IsOutputRedirected && n > 0) { n = n + 1; } \
         while (!Console.IsInputRedirected) { n = 7; } \
         if (!Console.IsInputRedirected || Console.IsErrorRedirected) { n = n + 2; } else { n = 99; }",
    );
    assert_eq!(
        out,
        "== Main\nvars n:Integer\nIn: n\n[if n>0]\n  n:=n+1\nn:=n+2\n"
    );
}

#[test]
fn a_decision_that_only_shows_texts_is_gone() {
    let out = main_of(
        "int n = 3; if (n < 0) { Console.WriteLine(\"negative\"); } else { Console.WriteLine(\"ok\"); } n = 4;",
    );
    assert_eq!(out, "== Main\nvars n:Integer\nn:=3\nn:=4\n");
}

#[test]
fn methods_are_functions_with_headers() {
    let c = from_csharp(
        "class P { static int Twice(int x) { return x * 2; } \
         static void Main() { int a = 3; int b = Twice(a); Console.WriteLine(b); } }",
    )
    .unwrap();
    let o = outline(&c.program);
    assert_eq!(
        o,
        "== Twice(x:Integer):Integer\n-\nreturn x*2\n\
         == Main\nvars a, b:Integer\na:=3\nb:=Twice(a)\nOut: b\n"
    );
    assert_eq!(c.methods, ["Twice", "Main"]);
}

#[test]
fn void_helpers_are_written_into_the_caller() {
    let c = from_csharp(
        "class P { static void Fill(int n, out int s) { s = 0; for (int i = 1; i <= n; i++) s += i; } \
         static void Main() { int n = 4; int s; Fill(n, out s); Console.WriteLine(s); } }",
    )
    .unwrap();
    assert_eq!(c.methods, ["Main"]);
    assert_eq!(
        outline(&c.program),
        "== Main\nvars n, s, i:Integer\nn:=4\ns:=0\n[while i=1..n]\n  s:=s+i\nOut: s\n"
    );
}

#[test]
fn a_ternary_that_gives_a_variable_a_value_is_a_decision() {
    let out = main_of(
        "int a = 3; int m = a > 2 ? a : 2 * a; int w = Math.Max(a, m); int z = Math.Abs(a - m);",
    );
    assert!(
        out.contains("[if a>2]\n  m:=a\n[else]\n  m:=2*a\n"),
        "{out}"
    );
    assert!(out.contains("w:={a, if a>m; m otherwise}"), "{out}");
    assert!(out.contains("z:=abs(a-m)"), "{out}");
}

#[test]
fn switch_and_do_while_and_arrays() {
    let out = main_of(
        "int k = 2; int c = 0; int[,] t = new int[3, 3]; \
         switch (k) { case 1: case 2: c = 1; break; default: c = 9; break; } \
         do { c++; } while (c < 5); t[1][2] = t[0][0] + c; int n = args.Length;",
    );
    assert!(
        out.contains("[case k=1 or k=2]\n  c:=1\n[case else]\n  c:=9\n"),
        "{out}"
    );
    assert!(out.contains("[repeat c<5]\n  c:=c+1\n"), "{out}");
    assert!(out.contains("t[1,2]:=t[0,0]+c"), "{out}");
    assert!(out.contains("n:=length(args)"), "{out}");
}

#[test]
fn what_cannot_run_is_listed() {
    let c = from_csharp("class P { static void Main() { int a = 0; while (true) { a++; if (a > 3) break; } foo(a); } }").unwrap();
    assert!(
        c.unrunnable.iter().any(|u| u == "break"),
        "{:?}",
        c.unrunnable
    );
    assert!(
        c.unrunnable.iter().any(|u| u.starts_with("foo")),
        "{:?}",
        c.unrunnable
    );
    let ok = from_csharp("class P { static void Main() { int a = 0; a++; } }").unwrap();
    assert!(ok.unrunnable.is_empty(), "{:?}", ok.unrunnable);
}

#[test]
fn in_and_out_come_from_the_specification_when_the_program_has_none() {
    let c = ctx(COUNT);
    let r = from_csharp_with("class P { static void Main() { int db = 0; db++; } }", &c).unwrap();
    assert_eq!(
        outline(&r.program),
        "== Main\nBe: n, szamok\ndb:=0\ndb:=db+1\nKi: db\n"
    );
}

#[test]
fn the_demo_converts_and_every_statement_can_be_run() {
    let c = from_csharp(DEMO_SOURCE).unwrap();
    assert!(c.unrunnable.is_empty(), "{:?}", c.unrunnable);
    let o = outline(&c.program);
    assert!(o.contains("== Fibonacci(n:Integer):Integer"), "{o}");
    assert!(o.contains("In: n"), "{o}");
    assert!(o.contains("Out: Fibonacci(n)"), "{o}");
    assert!(o.contains("[while i=0..n-1]"), "{o}");
}

#[test]
fn tuple_parts_are_positions_both_ways() {
    // `.Item1` is `.1` (the way the C# is written from a specification), and a named part is
    // its position, because the structograms only know positions
    let c = from_csharp(
        "class P { static (bool found, int ind) Look(int i) { return (i > 0, i); } \
         static void Main() { int a = 0; if (Look(2).Item1) { a = Look(2).Item2; } \
         if (Look(3).found) { a = Look(3).ind + Look(1).Item2; } } }",
    )
    .unwrap();
    let o = outline(&c.program);
    assert!(o.contains("== Look(i:Integer):Boolean x Integer"), "{o}");
    assert!(o.contains("[if Look(2).1]\n  a:=Look(2).2\n"), "{o}");
    assert!(
        o.contains("[if Look(3).1]\n  a:=Look(3).2+Look(1).2\n"),
        "{o}"
    );
    assert!(o.contains("return (i>0, i)"), "{o}");
    assert!(c.unrunnable.is_empty(), "{:?}", c.unrunnable);
}

#[test]
fn a_tuple_of_an_unknown_kind_still_has_positions() {
    let o = main_of("var t = Foo(); int a = t.Item2; int b = Foo().Item1;");
    assert!(o.contains("a:=t.2"), "{o}");
    assert!(o.contains("b:=Foo().1"), "{o}");
}

#[test]
fn a_chain_of_decisions_is_one_case_box() {
    let o = main_of(
        "int a = 1; int b = 0; if (a > 5) { b = 1; } else if (a > 3) { b = 2; } else if (a > 0) { b = 3; } else { b = 4; }",
    );
    assert!(
        o.contains(
            "[case a>5]\n  b:=1\n[case a>3]\n  b:=2\n[case a>0]\n  b:=3\n[case else]\n  b:=4\n"
        ),
        "{o}"
    );
    // two ways are a decision
    let o = main_of("int a = 1; int b = 0; if (a > 5) { b = 1; } else { b = 2; }");
    assert!(o.contains("[if a>5]\n  b:=1\n[else]\n  b:=2\n"), "{o}");
    // `if` / `else if` without an `else` is two nested decisions
    let o = main_of("int a = 1; int b = 0; if (a > 5) { b = 1; } else if (a > 3) { b = 2; }");
    assert!(
        o.contains("[if a>5]\n  b:=1\n[else]\n  [if a>3]\n    b:=2\n"),
        "{o}"
    );
}

#[test]
fn modifiers_are_not_method_names() {
    // a tuple type in front of the name used to make `static (…)` look like a method `static`
    let c = from_csharp("class P { public static (int a, int b) Pair(int x) { return (x, x); } static void Main() { } }").unwrap();
    assert_eq!(c.methods, ["Pair", "Main"]);
}
