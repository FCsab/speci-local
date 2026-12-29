//! The words the editors complete outside the specification language: C# keywords and
//! snippets, and the words already in the text.

/// How a completion should look.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Class {
    Keyword,
    Type,
    Func,
    /// A statement skeleton.
    Snippet,
}

/// A completion: the label, the text it inserts (`$` marks the cursor) and a short note.
#[derive(Clone, Copy, Debug)]
pub struct Entry {
    pub label: &'static str,
    pub insert: &'static str,
    pub detail: &'static str,
    pub class: Class,
}

const fn e(label: &'static str, insert: &'static str, detail: &'static str, class: Class) -> Entry {
    Entry {
        label,
        insert,
        detail,
        class,
    }
}

use Class::{Func, Keyword, Snippet, Type};

const KEYWORDS: &[&str] = &[
    "abstract",
    "break",
    "case",
    "catch",
    "const",
    "continue",
    "default",
    "enum",
    "false",
    "finally",
    "interface",
    "namespace",
    "new",
    "null",
    "out",
    "override",
    "private",
    "protected",
    "public",
    "readonly",
    "ref",
    "return",
    "static",
    "struct",
    "this",
    "throw",
    "true",
    "try",
    "using",
    "virtual",
    "void",
    "in",
    "is",
    "as",
];

const TYPES: &[&str] = &[
    "int", "long", "double", "decimal", "float", "bool", "char", "string", "object", "var", "byte",
    "uint", "ulong",
];

/// C# completions: keywords, types, common library calls and statement snippets (`for`, `if`,
/// `while` … are snippets, not plain keywords).
pub fn csharp_entries() -> Vec<Entry> {
    let mut v: Vec<Entry> = KEYWORDS.iter().map(|k| e(k, k, "", Keyword)).collect();
    v.extend(TYPES.iter().map(|k| e(k, k, "type", Type)));
    v.extend([
        e(
            "for",
            "for (int i = 0; i < $; i++)\n{\n    \n}",
            "for loop",
            Snippet,
        ),
        e(
            "foreach",
            "foreach (var $ in )\n{\n    \n}",
            "foreach loop",
            Snippet,
        ),
        e("while", "while ($)\n{\n    \n}", "while loop", Snippet),
        e("if", "if ($)\n{\n    \n}", "if", Snippet),
        e("else", "else\n{\n    $\n}", "else", Snippet),
        e("do", "do\n{\n    $\n} while ();", "do-while loop", Snippet),
        e(
            "switch",
            "switch ($)\n{\n    case :\n        break;\n    default:\n        break;\n}",
            "switch",
            Snippet,
        ),
        e("class", "class $\n{\n}", "class", Snippet),
        e(
            "Main",
            "static void Main(string[] args)\n{\n    $\n}",
            "entry point",
            Snippet,
        ),
        e(
            "Console.WriteLine",
            "Console.WriteLine($);",
            "print a line",
            Func,
        ),
        e("Console.Write", "Console.Write($);", "print", Func),
        e(
            "Console.ReadLine",
            "Console.ReadLine()",
            "read a line",
            Func,
        ),
        e("Convert.ToInt32", "Convert.ToInt32($)", "to int", Func),
        e("int.Parse", "int.Parse($)", "text to int", Func),
        e("double.Parse", "double.Parse($)", "text to double", Func),
        e(
            "string.Join",
            "string.Join($, )",
            "join with a separator",
            Func,
        ),
        e(
            "string.IsNullOrEmpty",
            "string.IsNullOrEmpty($)",
            "empty text?",
            Func,
        ),
        e("Math.Abs", "Math.Abs($)", "absolute value", Func),
        e("Math.Max", "Math.Max($, )", "larger", Func),
        e("Math.Min", "Math.Min($, )", "smaller", Func),
        e("Math.Pow", "Math.Pow($, )", "power", Func),
        e("Math.Sqrt", "Math.Sqrt($)", "square root", Func),
        e("Math.Round", "Math.Round($)", "round", Func),
        e("Math.Floor", "Math.Floor($)", "round down", Func),
        e("Math.Ceiling", "Math.Ceiling($)", "round up", Func),
        e("Array.Sort", "Array.Sort($)", "sort in place", Func),
        e(
            "Array.Reverse",
            "Array.Reverse($)",
            "reverse in place",
            Func,
        ),
    ]);
    v
}

/// The words of `text` (identifiers of at least `min` chars, each once, in order).
pub fn buffer_words(text: &str, min: usize) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for w in text.split(|c: char| !(c.is_alphanumeric() || c == '_')) {
        if w.chars().count() >= min
            && !w.starts_with(|c: char| c.is_ascii_digit())
            && !out.iter().any(|o| o == w)
        {
            out.push(w.to_string());
        }
    }
    out
}

/// A multi-line snippet pasted into a line that is indented: its other lines get the same
/// indentation.
pub fn indent_continuations(insert: &str, indent: &str) -> String {
    insert.replace('\n', &format!("\n{indent}"))
}
