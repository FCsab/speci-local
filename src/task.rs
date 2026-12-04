//! Work on a background thread that the UI polls once per frame. Dropping the handle tells the
//! worker to stop early (a newer edit superseded the run).

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

pub struct Task<T> {
    cancel: Arc<AtomicBool>,
    rx: mpsc::Receiver<T>,
}

pub enum Poll<T> {
    Pending,
    Ready(T),
    /// The worker died without a result (a panic).
    Crashed,
}

impl<T: Send + 'static> Task<T> {
    /// Run `work` on a thread with the evaluator's big stack. It gets the cancel flag; a result
    /// that arrives after the cancel is dropped.
    pub fn spawn(work: impl FnOnce(&AtomicBool) -> T + Send + 'static) -> io::Result<Self> {
        Self::spawn_then(work, || {})
    }

    /// Like [`Task::spawn`], and `wake` runs after the result is sent (to ask the UI to redraw).
    pub fn spawn_then(
        work: impl FnOnce(&AtomicBool) -> T + Send + 'static,
        wake: impl FnOnce() + Send + 'static,
    ) -> io::Result<Self> {
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        let flag = Arc::clone(&cancel);
        std::thread::Builder::new()
            .stack_size(crate::eval::EVAL_STACK)
            .spawn(move || {
                let result = work(&flag);
                if !flag.load(Ordering::Relaxed) && tx.send(result).is_ok() {
                    wake();
                }
            })?;
        Ok(Self { cancel, rx })
    }

    pub fn poll(&self) -> Poll<T> {
        match self.rx.try_recv() {
            Ok(r) => Poll::Ready(r),
            Err(mpsc::TryRecvError::Empty) => Poll::Pending,
            Err(mpsc::TryRecvError::Disconnected) => Poll::Crashed,
        }
    }
}

impl<T> Drop for Task<T> {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
