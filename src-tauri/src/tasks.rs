//! Running work per job, so it can be cancelled, plus a helper that runs an
//! external program and hands each output line to a callback.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Why a pipeline step stopped early.
#[derive(Debug)]
pub enum StepError {
    Cancelled,
    Failed(String),
}

impl From<String> for StepError {
    fn from(s: String) -> Self {
        StepError::Failed(s)
    }
}

impl From<&str> for StepError {
    fn from(s: &str) -> Self {
        StepError::Failed(s.to_string())
    }
}

impl StepError {
    /// Replace a generic failure message with a more useful one, if we have it.
    pub fn with_detail(self, detail: Option<String>) -> Self {
        match (self, detail) {
            (StepError::Failed(_), Some(d)) => StepError::Failed(d),
            (e, _) => e,
        }
    }
}

/// One job's running work: a cancel flag and the external program it is
/// currently waiting on, if any.
#[derive(Default)]
pub struct Task {
    cancelled: AtomicBool,
    child: Mutex<Option<Child>>,
}

impl Task {
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    /// `Err(Cancelled)` once the user has cancelled. Call between steps and
    /// inside long loops.
    pub fn check(&self) -> Result<(), StepError> {
        if self.is_cancelled() { Err(StepError::Cancelled) } else { Ok(()) }
    }

    /// Keep a long-running program (like a model server) with this task, so
    /// cancelling kills it. Take it back with `release`.
    pub fn hold(&self, child: Child) {
        *self.child.lock().unwrap() = Some(child);
        if self.is_cancelled() {
            self.cancel();
        }
    }

    pub fn release(&self) -> Option<Child> {
        self.child.lock().unwrap().take()
    }

    /// Whether the held program has exited (or was killed).
    pub fn held_exited(&self) -> bool {
        match self.child.lock().unwrap().as_mut() {
            Some(c) => !matches!(c.try_wait(), Ok(None)),
            None => true,
        }
    }

    fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        if let Some(child) = self.child.lock().unwrap().as_mut() {
            let _ = child.kill();
        }
    }
}

/// Jobs with work in progress. Managed as Tauri state.
#[derive(Default)]
pub struct Tasks(Mutex<HashMap<String, Arc<Task>>>);

impl Tasks {
    /// Register a job as running. `None` if it already is.
    pub fn start(&self, job_id: &str) -> Option<Arc<Task>> {
        let mut map = self.0.lock().unwrap();
        if map.contains_key(job_id) {
            return None;
        }
        let task = Arc::new(Task::default());
        map.insert(job_id.to_string(), task.clone());
        Some(task)
    }

    pub fn finish(&self, job_id: &str) {
        self.0.lock().unwrap().remove(job_id);
    }

    pub fn is_running(&self, job_id: &str) -> bool {
        self.0.lock().unwrap().contains_key(job_id)
    }

    pub fn cancel(&self, job_id: &str) {
        if let Some(task) = self.0.lock().unwrap().get(job_id) {
            task.cancel();
        }
    }
}

/// Run `cmd` to completion, calling `on_line` for every line it writes to
/// stdout or stderr. Killed promptly if the task is cancelled.
pub fn run(
    task: &Task,
    mut cmd: Command,
    name: &str,
    on_line: impl FnMut(&str) + Send,
) -> Result<(), StepError> {
    task.check()?;
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd
        .spawn()
        .map_err(|e| StepError::Failed(format!("Could not start {name}: {e}")))?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    *task.child.lock().unwrap() = Some(child);
    // Cancelled between check() and storing the child: kill it now.
    if task.is_cancelled() {
        task.cancel();
    }

    let on_line = Mutex::new(on_line);
    std::thread::scope(|s| {
        let streams = [
            stdout.map(|o| Box::new(o) as Box<dyn Read + Send>),
            stderr.map(|e| Box::new(e) as Box<dyn Read + Send>),
        ];
        for stream in streams.into_iter().flatten() {
            let on_line = &on_line;
            s.spawn(move || read_lines(stream, |line| (on_line.lock().unwrap())(line)));
        }
    });

    // Poll instead of wait() so cancel() can still take the lock to kill.
    let status = loop {
        let mut guard = task.child.lock().unwrap();
        let Some(child) = guard.as_mut() else {
            return Err(StepError::Failed(format!("{name} disappeared")));
        };
        match child.try_wait() {
            Ok(Some(status)) => {
                guard.take();
                break Ok(status);
            }
            Ok(None) => {}
            Err(e) => {
                guard.take();
                break Err(e);
            }
        }
        drop(guard);
        std::thread::sleep(Duration::from_millis(100));
    };

    if task.is_cancelled() {
        return Err(StepError::Cancelled);
    }
    match status {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(StepError::Failed(format!("{name} failed ({s})"))),
        Err(e) => Err(StepError::Failed(format!("{name} stopped unexpectedly: {e}"))),
    }
}

/// Call `f` for each line, splitting on `\n` and `\r` (progress output often
/// rewrites one line with `\r`) and decoding lossily, since output isn't
/// always valid UTF-8 on Windows.
fn read_lines(stream: impl Read, mut f: impl FnMut(&str)) {
    let mut reader = BufReader::new(stream);
    let mut buf = Vec::new();
    while let Ok(n) = reader.read_until(b'\n', &mut buf) {
        if n == 0 {
            break;
        }
        for part in buf.split(|&b| b == b'\r' || b == b'\n') {
            let line = String::from_utf8_lossy(part);
            let line = line.trim();
            if !line.is_empty() {
                f(line);
            }
        }
        buf.clear();
    }
}
