//! Evaluating the document on a worker thread.

use super::App;
use crate::evaluate::{Evaluation, evaluate_doc, known_outcomes};
use crate::file::Doc;
use crate::task::{Poll, Task};

/// An evaluation running on a worker thread.
pub(super) struct Job {
    doc: Doc,
    task: Task<Evaluation>,
    pub(super) started: f64,
}

impl App {
    /// Start evaluating the current document in the background (replacing any running evaluation).
    pub(super) fn evaluate(&mut self, now: f64) {
        let doc = self.doc.clone();
        let known = known_outcomes(
            self.evaluated.as_ref(),
            &doc.spec,
            self.spec_diags.is_empty(),
            &self.results,
        );
        let test = self.current;
        self.traced_test = test;
        self.submitted = doc.content_hash();
        let d = doc.clone();
        match Task::spawn(move |cancel| evaluate_doc(&d, &known, test, cancel)) {
            Ok(task) => {
                self.job = Some(Job {
                    doc,
                    task,
                    started: now,
                });
            }
            Err(e) => self.status = format!("Could not start the evaluation: {e}"),
        }
    }

    /// Pick up a finished background evaluation.
    pub(super) fn poll_job(&mut self) {
        let Some(job) = &self.job else { return };
        let r = match job.task.poll() {
            Poll::Pending => return,
            Poll::Crashed => {
                self.status = "The evaluation crashed (this is a bug in speci-local)".into();
                self.job = None;
                return;
            }
            Poll::Ready(r) => r,
        };
        let Some(job) = self.job.take() else { return };
        let settled = r.settle(job.doc.tests.len());
        self.trace = settled.trace;
        self.spec_diags = settled.diags;
        self.results = settled.results;
        self.status = settled.status;
        self.evaluated = Some(job.doc);
    }
}
