//! Evaluating a whole document (specification and test cases), as both frontends do on a worker
//! thread.

use crate::diag::Diagnostic;
use crate::eval::Trace;
use crate::file::Doc;
use crate::parser::{Spec, parse};
use crate::{Outcome, run_and_trace, run_test_with, trace_test};
use std::sync::atomic::AtomicBool;

pub struct Evaluation {
    pub outcomes: Result<Vec<Outcome>, Vec<Diagnostic>>,
    /// Steps of the selected test case, for the stepper.
    pub trace: Option<Trace>,
}

/// What a frontend shows after an [`Evaluation`].
pub struct Settled {
    pub diags: Vec<Diagnostic>,
    pub results: Vec<Option<Outcome>>,
    pub status: String,
    pub trace: Option<Trace>,
}

impl Evaluation {
    /// The specification's errors, a verdict per test case and a one-line summary.
    pub fn settle(self, tests: usize) -> Settled {
        let (diags, results, status) = match self.outcomes {
            Err(d) => (
                d,
                vec![None; tests],
                "The specification has errors".to_string(),
            ),
            Ok(o) => {
                let ok = o.iter().filter(|o| o.pass).count();
                let status = format!("{ok} of {} test case(s) passed", o.len());
                (vec![], o.into_iter().map(Some).collect(), status)
            }
        };
        Settled {
            diags,
            results,
            status,
            trace: self.trace,
        }
    }
}

/// Parse the specification and run its test cases. `known` are verdicts that still hold.
pub fn evaluate_doc(
    doc: &Doc,
    known: &[(String, Outcome)],
    traced: usize,
    cancel: &AtomicBool,
) -> Evaluation {
    match parse(&doc.spec) {
        Err(diags) => Evaluation {
            outcomes: Err(diags),
            trace: None,
        },
        Ok(spec) => {
            let (outcomes, trace) = run_all(&spec, &doc.tests, traced, known, cancel);
            Evaluation {
                outcomes: Ok(outcomes),
                trace,
            }
        }
    }
}

/// The verdicts of the last evaluation that still hold for `spec`, by test case text.
pub fn known_outcomes(
    evaluated: Option<&Doc>,
    spec: &str,
    spec_ok: bool,
    results: &[Option<Outcome>],
) -> Vec<(String, Outcome)> {
    match evaluated {
        Some(ev) if spec_ok && ev.spec == spec => ev
            .tests
            .iter()
            .zip(results)
            .filter_map(|(text, outcome)| Some((text.clone(), outcome.clone()?)))
            .collect(),
        _ => vec![],
    }
}

pub fn run_all(
    spec: &Spec,
    tests: &[String],
    traced: usize,
    known: &[(String, Outcome)],
    cancel: &AtomicBool,
) -> (Vec<Outcome>, Option<Trace>) {
    let mut trace = None;
    let outcomes = tests
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let known = known.iter().find(|(text, _)| text == t);
            match known {
                Some((_, outcome)) => {
                    if i == traced {
                        trace = trace_test(spec, t, cancel);
                    }
                    outcome.clone()
                }
                None if i == traced => {
                    let (outcome, steps) = run_and_trace(spec, t, cancel);
                    trace = steps;
                    outcome
                }
                None => run_test_with(spec, t, cancel),
            }
        })
        .collect();
    (outcomes, trace)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPEC: &str = "In: n∈N\nOut: d∈N\nPre: -\nPost: d=2*n";

    #[test]
    fn known_verdicts_are_not_computed_again() {
        let spec = parse(SPEC).unwrap();
        let tests: Vec<String> = ["n: 1\nd: 2", "n: 2\nd: 5", "n: 3\nd: 6"]
            .map(String::from)
            .to_vec();
        let cancel = AtomicBool::new(false);
        let (fresh, trace) = run_all(&spec, &tests, 1, &[], &cancel);
        assert_eq!(
            fresh.iter().map(|o| o.pass).collect::<Vec<_>>(),
            [true, false, true]
        );
        let steps = trace.expect("the second test case's steps").steps;
        assert!(
            steps
                .iter()
                .any(|s| s.kind == crate::eval::StepKind::Value("4".into()))
        );

        let mut marked = fresh[1].clone();
        marked.diags[0].title = "remembered".into();
        let known = vec![(tests[2].clone(), marked)];
        let (again, trace) = run_all(&spec, &tests, 2, &known, &cancel);
        assert!(again[0].pass && !again[1].pass);
        assert_eq!(again[2].diags[0].title, "remembered");
        assert!(trace.is_some_and(|t| !t.steps.is_empty()));
        let edited = vec!["n: 3\nd: 7".to_string()];
        let (o, _) = run_all(&spec, &edited, 0, &known, &cancel);
        assert_ne!(o[0].diags[0].title, "remembered");
    }

    #[test]
    fn broken_test_data_has_a_verdict_but_no_steps() {
        let spec = parse(SPEC).unwrap();
        let tests = vec!["n: [".to_string()];
        let (o, trace) = run_all(&spec, &tests, 0, &[], &AtomicBool::new(false));
        assert!(!o[0].pass && trace.is_none());
    }
}
