//! Running work per job, so it can be cancelled, plus a helper that runs an
//! external program and hands each output line to a callback.

use std::collections::{HashMap, VecDeque};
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
    /// The last helper that failed: its command line, exit status and last
    /// output lines, for debug mode. Cleared when the next helper starts.
    failure: Mutex<Option<String>>,
}

impl Task {
    /// What the last failed helper said (see `failure`), once.
    pub fn take_failure(&self) -> Option<String> {
        self.failure.lock().unwrap().take()
    }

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

/// Heavy steps (transcribing, the local AI model, encoding video) run side
/// by side only while memory allows. Two at once on an 8 GB machine
/// (whisper ~2 GB + the AI model ~4 GB, plus other apps) ran out of memory
/// and restarted the computer. Downloads don't take part.
static RUNNING: Mutex<Vec<(u64, f64)>> = Mutex::new(Vec::new());
static NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Room left for the system and the user's own apps.
const KEEP_FREE_GB: f64 = 3.0;
/// Extra free memory a step must see before it starts beside others.
const MARGIN_GB: f64 = 1.0;

/// A heavy step's place; frees it when dropped.
pub struct HeavySlot(u64);

impl Drop for HeavySlot {
    fn drop(&mut self) {
        RUNNING.lock().unwrap_or_else(|e| e.into_inner()).retain(|(id, _)| *id != self.0);
    }
}

/// Whether a step needing `need_gb` can start now.
fn admit(running: &[(u64, f64)], need_gb: f64, total_gb: f64, available_gb: f64) -> bool {
    // Alone, a step always runs: waiting could never help it.
    if running.is_empty() {
        return true;
    }
    // "Keep my computer fast": one heavy step at a time.
    if crate::tools::light() {
        return false;
    }
    let reserved: f64 = running.iter().map(|(_, gb)| gb).sum();
    reserved + need_gb <= total_gb - KEEP_FREE_GB && available_gb >= need_gb + MARGIN_GB
}

/// Wait until a step needing about `need_gb` of memory can run. `on_wait`
/// is called once if it has to wait. Cancelling while waiting works.
pub fn heavy(task: &Task, need_gb: f64, on_wait: impl FnOnce()) -> Result<HeavySlot, StepError> {
    let mut on_wait = Some(on_wait);
    loop {
        task.check()?;
        {
            let mut running = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
            let (total, available) = crate::system::memory_gb();
            if admit(&running, need_gb, total, available) {
                let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
                running.push((id, need_gb));
                return Ok(HeavySlot(id));
            }
        }
        if let Some(f) = on_wait.take() {
            f();
        }
        std::thread::sleep(Duration::from_millis(1000));
    }
}

#[cfg(test)]
mod heavy_tests {
    use super::admit;

    #[test]
    fn runs_side_by_side_only_while_memory_allows() {
        // Alone: always.
        assert!(admit(&[], 4.0, 8.0, 0.5));
        // 8 GB Mac: two transcriptions fit, transcription + local AI doesn't.
        assert!(admit(&[(1, 2.0)], 2.0, 8.0, 4.0));
        assert!(!admit(&[(1, 2.0)], 4.0, 8.0, 6.0));
        // Fits the budget, but other apps already took the memory.
        assert!(!admit(&[(1, 2.0)], 2.0, 8.0, 2.5));
        // Light mode: one at a time, however much memory there is.
        crate::tools::set_performance("light");
        assert!(!admit(&[(1, 2.0)], 1.0, 64.0, 60.0));
        assert!(admit(&[], 1.0, 64.0, 60.0));
        crate::tools::set_performance("balanced");
        // 32 GB: plenty of room for all three.
        assert!(admit(&[(1, 2.0), (2, 4.0)], 1.0, 32.0, 20.0));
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
    let command_line = describe(&cmd);
    log::info!("{name}: {command_line}");
    *task.failure.lock().unwrap() = None;
    let started = std::time::Instant::now();
    let mut child = cmd.spawn().map_err(|e| {
        log::error!("{name}: could not start: {e}");
        *task.failure.lock().unwrap() = Some(format!("{name}: could not start: {e}\n$ {command_line}"));
        StepError::Failed(tr!("Could not start {name}: {e}", "No se pudo iniciar {name}: {e}"))
    })?;
    crate::tools::contain(&child);
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    *task.child.lock().unwrap() = Some(child);
    // Cancelled between check() and storing the child: kill it now.
    if task.is_cancelled() {
        task.cancel();
    }

    // The last lines it wrote, for the log when it fails.
    let tail = Mutex::new(VecDeque::with_capacity(TAIL_LINES));
    let mut on_line = on_line;
    let tail_ref = &tail;
    let on_line = Mutex::new(move |line: &str| {
        let mut t = tail_ref.lock().unwrap();
        if t.len() == TAIL_LINES {
            t.pop_front();
        }
        t.push_back(line.to_string());
        drop(t);
        on_line(line)
    });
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
            return Err(StepError::Failed(tr!("{name} disappeared", "{name} desapareció")));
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

    let secs = started.elapsed().as_secs_f64();
    if task.is_cancelled() {
        log::info!("{name}: cancelled after {secs:.1} s");
        return Err(StepError::Cancelled);
    }
    let failed = |what: String| {
        let lines: Vec<String> = tail.lock().unwrap().drain(..).collect();
        log::warn!("{name}: {what} after {secs:.1} s; its last output:\n    {}", lines.join("\n    "));
        *task.failure.lock().unwrap() = Some(format!("{name}: {what} after {secs:.1} s\n$ {command_line}\n{}", lines.join("\n")));
    };
    match status {
        Ok(s) if s.success() => {
            log::info!("{name}: done in {secs:.1} s");
            Ok(())
        }
        Ok(s) => {
            failed(format!("failed ({s})"));
            Err(StepError::Failed(tr!("{name} failed ({s})", "{name} falló ({s})")))
        }
        Err(e) => {
            failed(format!("stopped unexpectedly: {e}"));
            Err(StepError::Failed(tr!("{name} stopped unexpectedly: {e}", "{name} se detuvo inesperadamente: {e}")))
        }
    }
}

/// Lines of a helper's output kept for the log when it fails.
const TAIL_LINES: usize = 30;

/// A command as one line for the log: the program and its arguments, quoted
/// when they hold spaces. Not its environment, which could hold anything.
pub fn describe(cmd: &Command) -> String {
    std::iter::once(cmd.get_program())
        .chain(cmd.get_args())
        .map(|a| {
            let a = a.to_string_lossy();
            if a.is_empty() || a.contains(char::is_whitespace) {
                format!("\"{a}\"")
            } else {
                a.into_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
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

#[cfg(all(test, unix))]
mod failure_tests {
    use super::*;

    #[test]
    fn keeps_what_a_failed_helper_said() {
        let task = Task::default();
        let mut cmd = Command::new("sh");
        cmd.args(["-c", "echo working; echo 'boom: bad input' >&2; exit 3"]);
        assert!(run(&task, cmd, "helper", |_| {}).is_err());
        let detail = task.take_failure().unwrap();
        assert!(detail.starts_with("helper: failed (") && detail.contains("$ sh -c") && detail.contains("boom: bad input"), "{detail}");
        assert!(task.take_failure().is_none());
        // A helper that works clears it.
        let mut ok = Command::new("sh");
        ok.args(["-c", "exit 0"]);
        let mut bad = Command::new("sh");
        bad.args(["-c", "exit 1"]);
        let _ = run(&task, bad, "first", |_| {});
        run(&task, ok, "second", |_| {}).unwrap();
        assert!(task.take_failure().is_none());
    }
}
