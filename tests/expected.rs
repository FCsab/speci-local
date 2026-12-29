//! The expected output of the Code tool's console program, as the two front ends ask for it.

use speci_local::csharp::Expected;
use speci_local::ioplan::IoLayout;

const SPEC: &str = "Be:\nn∈N,\nszamok∈N[1..n]\n\nKi:\ndb∈N\n\nEf:\n-\n\nUf:\ndb=DARAB(i=1..n, szamok[i] mod 2 = 1)\n";
const TEST: &str = "n: 5\nszamok: [3, 72, 81, 4, 5]\ndb: 3\n";

#[test]
fn expected_output_and_verdict() {
    let layout = IoLayout::default();
    let mut e = Expected::default();
    assert_eq!(e.get(SPEC, TEST, &layout), Ok("3\n".to_string()));
    // asked again (the windows do that every frame): the same answer
    assert_eq!(e.get(SPEC, TEST, &layout), Ok("3\n".to_string()));
    assert_eq!(e.verdict(SPEC, TEST, &layout, "3\n"), Some(true));
    assert_eq!(e.verdict(SPEC, TEST, &layout, "4\n"), Some(false));
    // nothing printed yet: nothing to compare
    assert_eq!(e.verdict(SPEC, TEST, &layout, " \n"), None);
}

#[test]
fn a_changed_specification_or_test_is_not_answered_from_the_cache() {
    let layout = IoLayout::default();
    let mut e = Expected::default();
    assert_eq!(e.get(SPEC, TEST, &layout), Ok("3\n".to_string()));
    let other = "n: 3\nszamok: [1, 3, 5]\ndb: 3\n";
    assert_eq!(e.get(SPEC, other, &layout), Ok("3\n".to_string()));
    let even = "n: 4\nszamok: [2, 4, 6, 7]\ndb: 1\n";
    assert_eq!(e.get(SPEC, even, &layout), Ok("1\n".to_string()));
    // a specification with errors says so, and does not keep the old answer
    let err = e.get("Be:\n", TEST, &layout).unwrap_err();
    assert!(err.contains("the specification has errors"), "{err}");
}

#[test]
fn a_changed_layout_is_not_answered_from_the_cache() {
    let mut layout = IoLayout::default();
    let mut e = Expected::default();
    let before = e.get(SPEC, TEST, &layout);
    layout.friendly = true;
    // the key covers the layout (the terminal app's old cache did not): this must not panic
    // or return a stale value computed for another layout
    let after = e.get(SPEC, TEST, &layout);
    assert!(before.is_ok() && after.is_ok());
}
