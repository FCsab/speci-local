use super::*;

fn cs(s: &str) -> Vec<char> {
    s.chars().collect()
}

fn st(t: &[char]) -> String {
    t.iter().collect()
}

#[test]
fn reindents_braces_in_csharp() {
    let mut t = cs("class A {\nstatic void M() {\nif (x) {\nf();\n}\n    }\n}\n");
    format_all(&mut t, (0, 0), Syntax::Csharp);
    assert_eq!(
        st(&t),
        "class A {\n    static void M() {\n        if (x) {\n            f();\n        }\n    }\n}\n"
    );
}

#[test]
fn reindent_ignores_brackets_in_strings_and_comments() {
    let mut t = cs("void M() {\nvar s = \"{\"; // {\nchar c = '{';\n/* {\n   still */\nx();\n}\n");
    format_all(&mut t, (0, 0), Syntax::Csharp);
    assert_eq!(
        st(&t),
        "void M() {\n    var s = \"{\"; // {\n    char c = '{';\n    /* {\n   still */\n    x();\n}\n"
    );
}

#[test]
fn reindent_trims_blank_lines_and_trailing_blanks() {
    let mut t = cs("{\n    \n  a;   \n}");
    format_all(&mut t, (0, 0), Syntax::Csharp);
    assert_eq!(st(&t), "{\n\n    a;\n}");
}

#[test]
fn reindent_only_touches_the_asked_lines() {
    let mut t = cs("{\n        a;\n        b;\n}");
    reindent_lines(&mut t, 1, 1, Syntax::Csharp, (0, 0));
    assert_eq!(st(&t), "{\n    a;\n        b;\n}");
}

#[test]
fn data_lists_indent_but_top_level_is_left_alone() {
    let mut t = cs("  n: 3\nxs: [\n1,\n2\n]\n");
    format_all(&mut t, (0, 0), Syntax::Data);
    assert_eq!(st(&t), "  n: 3\nxs: [\n  1,\n  2\n]\n");
}

#[test]
fn spec_headers_reset_the_depth() {
    let mut t = cs("Uf: x=(1+\n2\nEf: y\n");
    format_all(&mut t, (0, 0), Syntax::Spec);
    assert_eq!(st(&t), "Uf: x=(1+\n  2\nEf: y\n");
}

#[test]
fn indent_and_outdent_whole_selection() {
    let mut t = cs("a\nb\n\nc");
    let sel = indent_lines(&mut t, (0, 4), Syntax::Csharp, false);
    assert_eq!(st(&t), "    a\n    b\n\nc");
    assert_eq!(sel, (0, 12));
    let sel = indent_lines(&mut t, sel, Syntax::Csharp, true);
    assert_eq!(st(&t), "a\nb\n\nc");
    assert_eq!(sel, (0, 4));
}

#[test]
fn selection_ending_at_a_line_start_skips_that_line() {
    let mut t = cs("a\nb\nc");
    indent_lines(&mut t, (0, 4), Syntax::Spec, false);
    assert_eq!(st(&t), "  a\n  b\nc");
}

#[test]
fn outdent_removes_at_most_one_level_or_a_tab() {
    let mut t = cs("      a\n\tb\n c");
    indent_lines(&mut t, (0, 12), Syntax::Csharp, true);
    assert_eq!(st(&t), "  a\nb\nc");
}

#[test]
fn single_line_tab_indents_the_line() {
    let mut t = cs("ab");
    let sel = indent_lines(&mut t, (1, 1), Syntax::Spec, false);
    assert_eq!(st(&t), "  ab");
    assert_eq!(sel, (3, 3));
    assert!(!spans_lines(&t, (0, 1)));
    assert!(spans_lines(&cs("a\nb"), (0, 3)));
}

#[test]
fn comments_toggle_and_keep_the_indentation() {
    let mut t = cs("  a\n\n    b");
    toggle_comment(&mut t, (0, 10), Syntax::Csharp);
    assert_eq!(st(&t), "  // a\n\n  //   b");
    toggle_comment(&mut t, (0, 10), Syntax::Csharp);
    assert_eq!(st(&t), "  a\n\n    b");
    let mut d = cs("a: 1");
    toggle_comment(&mut d, (0, 0), Syntax::Data);
    assert_eq!(st(&d), "# a: 1");
    let mut p = cs("a");
    toggle_comment(&mut p, (0, 0), Syntax::Plain);
    assert_eq!(st(&p), "a");
}

#[test]
fn duplicates_and_moves_lines() {
    let mut t = cs("a\nb\nc");
    let sel = duplicate_lines(&mut t, (2, 2));
    assert_eq!(st(&t), "a\nb\nb\nc");
    assert_eq!(sel, (4, 4));
    let sel = move_lines(&mut t, (4, 4), true).unwrap();
    assert_eq!(st(&t), "a\nb\nb\nc");
    assert_eq!(sel, (2, 2));
    let sel = move_lines(&mut t, (0, 0), false).unwrap();
    assert_eq!(st(&t), "b\na\nb\nc");
    assert_eq!(sel, (2, 2));
    assert!(move_lines(&mut t, (0, 0), true).is_none());
    let end = t.len();
    assert!(move_lines(&mut t, (end, end), false).is_none());
}

#[test]
fn brackets_close_themselves_and_are_stepped_over() {
    let mut t = cs("");
    let mut sel = (0, 0);
    for c in "f(a[1])".chars() {
        sel = type_char(&mut t, sel, c, Syntax::Csharp);
    }
    assert_eq!(st(&t), "f(a[1])");
    assert_eq!(sel, (7, 7));
}

#[test]
fn no_pair_before_a_word_and_none_in_plain_text() {
    let mut t = cs("ab");
    type_char(&mut t, (0, 0), '(', Syntax::Csharp);
    assert_eq!(st(&t), "(ab");
    let mut p = cs("");
    type_char(&mut p, (0, 0), '(', Syntax::Plain);
    assert_eq!(st(&p), "(");
}

#[test]
fn quotes_pair_but_apostrophes_in_words_do_not() {
    let mut t = cs("");
    let sel = type_char(&mut t, (0, 0), '"', Syntax::Csharp);
    assert_eq!(st(&t), "\"\"");
    assert_eq!(sel, (1, 1));
    let mut w = cs("don");
    type_char(&mut w, (3, 3), '\'', Syntax::Csharp);
    assert_eq!(st(&w), "don'");
}

#[test]
fn typing_a_bracket_wraps_the_selection() {
    let mut t = cs("a+b");
    let sel = type_char(&mut t, (0, 3), '(', Syntax::Spec);
    assert_eq!(st(&t), "(a+b)");
    assert_eq!(sel, (1, 4));
    let mut r = cs("abc");
    type_char(&mut r, (0, 3), 'x', Syntax::Spec);
    assert_eq!(st(&r), "x");
}

#[test]
fn a_closing_brace_first_on_its_line_steps_back() {
    let mut t = cs("{\n    a;\n    ");
    let n = t.len();
    let sel = type_char(&mut t, (n, n), '}', Syntax::Csharp);
    assert_eq!(st(&t), "{\n    a;\n}");
    assert_eq!(sel, (st(&t).chars().count(), st(&t).chars().count()));
}

#[test]
fn backspace_removes_pairs_and_indent_levels() {
    let mut t = cs("f()");
    assert_eq!(backspace(&mut t, (2, 2), Syntax::Csharp), Some((1, 1)));
    assert_eq!(st(&t), "f");
    let mut i = cs("      x");
    assert_eq!(backspace(&mut i, (6, 6), Syntax::Csharp), Some((4, 4)));
    assert_eq!(st(&i), "    x");
    let mut k = cs("ab");
    assert_eq!(backspace(&mut k, (1, 1), Syntax::Csharp), None);
    assert_eq!(backspace(&mut k, (0, 0), Syntax::Csharp), None);
    assert_eq!(backspace(&mut k, (1, 2), Syntax::Csharp), None);
}

#[test]
fn enter_keeps_the_indentation_and_opens_blocks() {
    let t = cs("  if (x) {");
    assert_eq!(newline_insert(&t, 10, 10, Syntax::Csharp), "\n      ");
    let t = cs("  {}");
    assert_eq!(newline_insert(&t, 3, 3, Syntax::Csharp), "\n      $\n  ");
    let t = cs("  a");
    assert_eq!(newline_insert(&t, 3, 3, Syntax::Spec), "\n  ");
    let t = cs("xs: [1,");
    assert_eq!(newline_insert(&t, 7, 7, Syntax::Data), "\n  ");
    assert_eq!(newline_insert(&cs("x"), 1, 1, Syntax::Plain), "\n");
}

#[test]
fn csharp_entries_cover_snippets_and_calls() {
    let v = csharp_entries();
    assert!(
        v.iter()
            .any(|e| e.label == "foreach" && e.class == Class::Snippet)
    );
    assert!(
        v.iter()
            .any(|e| e.label == "Console.WriteLine" && e.class == Class::Func)
    );
    assert!(v.iter().any(|e| e.label == "int" && e.class == Class::Type));
    assert!(v.iter().all(|e| e.insert.matches('$').count() <= 1));
}

#[test]
fn words_are_unique_and_skip_numbers() {
    assert_eq!(
        buffer_words("foo bar foo 12 ba_z x", 2),
        ["foo", "bar", "ba_z"]
    );
    assert_eq!(indent_continuations("a\n}", "  "), "a\n  }");
}
