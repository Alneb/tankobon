//! The extension sidecar, seen from the server.
//!
//! Online sources are Tachiyomi-family extensions (Android APKs), which only a JVM can run. That JVM is a separate
//! process, the *sidecar*, so its memory is paid only while it is wanted:
//!
//! - it is **started by the first call** that needs it (browse, search, a download or an update on an extension
//!   source); the library, the reader and local series never start it;
//! - it is **stopped after `idle`** with no call in flight (its stdin is closed; it exits; a kill follows if not);
//! - **a crash costs one call**: the calls in flight fail with [`BridgeError::Exited`], the next call starts a fresh
//!   one.
//!
//! The wire is JSON lines over the sidecar's stdin and stdout, described in `docs/BRIDGE.md`. Requests carry an id;
//! replies may come back in any order, so many calls share one process. Anything else the sidecar prints on stdout
//! (an extension's stray `println`) is skipped; its logs go to stderr, which is passed through.

pub mod js;
pub mod repo;
mod types;

pub use types::*;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{Mutex, oneshot};

#[derive(Debug, thiserror::Error)]
pub enum BridgeError {
    #[error("the extension helper is not set up (no Java or no helper jar)")]
    NotConfigured,
    #[error("could not start the extension helper: {0}")]
    Spawn(std::io::Error),
    #[error("the extension helper stopped")]
    Exited,
    #[error("the extension helper took too long")]
    Timeout,
    #[error("{message}")]
    Remote { kind: String, message: String },
    #[error("bad reply from the extension helper: {0}")]
    Protocol(String),
}

impl BridgeError {
    /// The sidecar's own error kind (`"network"`, `"cloudflare"`, `"not_found"`, `"extension"`, …), when it sent one.
    pub fn kind(&self) -> &str {
        match self {
            BridgeError::Remote { kind, .. } => kind,
            BridgeError::Timeout => "timeout",
            _ => "bridge",
        }
    }
}

pub type Result<T> = std::result::Result<T, BridgeError>;

/// How to start the sidecar.
#[derive(Clone, Debug)]
pub struct BridgeConfig {
    /// `java`, or a full path to it.
    pub program: PathBuf,
    /// Everything after the program: JVM flags, `-jar`, the jar, the sidecar's own flags.
    pub args: Vec<String>,
    /// Stop after this long with nothing in flight.
    pub idle: Duration,
    /// The longest one call may take.
    pub call_timeout: Duration,
    /// Extra environment for the process.
    pub env: Vec<(String, String)>,
    /// A Java 25 AOT cache file (classes already parsed and linked: the sidecar starts in about half the time).
    /// When it does not exist yet, that start records one (`-XX:AOTCacheOutput`), written as the sidecar exits.
    pub aot: Option<PathBuf>,
}

impl BridgeConfig {
    /// The usual command line, tuned for memory (numbers in `docs/PERF.md`):
    ///
    /// - a fixed heap cap (not a share of the host's RAM) that starts at 8 MB and gives memory back after a
    ///   collection (`Min/MaxHeapFreeRatio`): this alone took the idle sidecar from about 130 MB to 90 MB;
    /// - the serial collector, the quick JIT tier only on one compiler thread, a small code cache, compact object
    ///   headers, small thread stacks, two malloc arenas, native heap trimmed every 2 s;
    /// - JVM logging on stderr (stdout is the wire).
    ///
    /// `data` is the sidecar's own folder (extensions, their settings); the AOT cache lives in it, keyed by the
    /// jar and Java, so a new build or a new Java records a fresh one.
    pub fn java(java: PathBuf, jar: PathBuf, data: PathBuf, heap_mb: u32) -> Self {
        let args = vec![
            // Flags an older Java (21 to 24) lacks are skipped, not fatal: it runs, only bigger and slower to start.
            "-XX:+IgnoreUnrecognizedVMOptions".into(),
            format!("-Xmx{heap_mb}m"),
            "-Xms8m".into(),
            "-XX:MinHeapFreeRatio=10".into(),
            "-XX:MaxHeapFreeRatio=30".into(),
            "-XX:+UseSerialGC".into(),
            "-XX:TieredStopAtLevel=1".into(),
            "-XX:CICompilerCount=1".into(),
            "-XX:ReservedCodeCacheSize=24m".into(),
            "-XX:+UseCompactObjectHeaders".into(),
            "-XX:TrimNativeHeapInterval=2000".into(),
            "-Xss512k".into(),
            "-XX:+ExitOnOutOfMemoryError".into(),
            "-Xlog:disable".into(),
            // Warnings to stderr, except the AOT cache's notes on what it leaves out (signed jars).
            "-Xlog:all=warning,aot=error:stderr".into(),
            "-Djava.awt.headless=true".into(),
            "-jar".into(),
            jar.display().to_string(),
            "--data".into(),
            data.display().to_string(),
        ];
        let aot = aot_key(&java, &jar).map(|k| data.join("aot").join(format!("bridge-{k:016x}.aot")));
        BridgeConfig {
            program: java,
            args,
            idle: Duration::from_secs(300),
            call_timeout: Duration::from_secs(90),
            env: vec![("MALLOC_ARENA_MAX".into(), "2".into())],
            aot,
        }
    }
}

/// Which jar on which Java: the AOT cache is only good for that pair.
fn aot_key(java: &std::path::Path, jar: &std::path::Path) -> Option<u64> {
    let m = std::fs::metadata(jar).ok()?;
    let modified = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in format!("{}\0{}\0{}\0{modified}", java.display(), jar.display(), m.len()).bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
    Some(h)
}

/// The flag for this start: use the cache, or record it (clearing caches of older builds first).
fn aot_flag(path: &std::path::Path) -> Option<(String, bool)> {
    if path.is_file() {
        return Some((format!("-XX:AOTCache={}", path.display()), false));
    }
    let dir = path.parent()?;
    std::fs::create_dir_all(dir).ok()?;
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            if e.file_name().to_string_lossy().starts_with("bridge-") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    Some((format!("-XX:AOTCacheOutput={}", path.display()), true))
}

type Reply = oneshot::Sender<Result<Value>>;

/// One started sidecar.
struct Running {
    stdin: Mutex<Option<ChildStdin>>,
    pending: StdMutex<HashMap<u64, Reply>>,
    dead: AtomicBool,
    busy: AtomicUsize,
    last: StdMutex<Instant>,
    child: StdMutex<Option<Child>>,
    pid: Option<u32>,
    /// How long it may take to exit once asked: longer while it writes its AOT cache.
    grace: Duration,
}

impl Running {
    fn fail_all(&self) {
        self.dead.store(true, Ordering::SeqCst);
        let pending: Vec<Reply> = lock(&self.pending).drain().map(|(_, r)| r).collect();
        for r in pending {
            let _ = r.send(Err(BridgeError::Exited));
        }
    }

    fn touch(&self) {
        *lock(&self.last) = Instant::now();
    }
}

fn lock<T>(m: &StdMutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The handle the server keeps: cheap to share, starts and stops the sidecar by itself.
pub struct Bridge {
    cfg: Option<BridgeConfig>,
    /// Runs the scripts extensions hand to `QuickJs` (see [`js`]).
    js: Arc<js::JsHost>,
    running: Mutex<Option<Arc<Running>>>,
    next_id: AtomicU64,
    starts: AtomicU64,
}

impl Bridge {
    pub fn new(cfg: Option<BridgeConfig>) -> Arc<Self> {
        Arc::new(Bridge {
            cfg,
            js: Arc::new(js::JsHost::default()),
            running: Mutex::new(None),
            next_id: AtomicU64::new(1),
            starts: AtomicU64::new(0),
        })
    }

    /// False when there is no sidecar to start: extension sources are then hidden, everything else works.
    pub fn available(&self) -> bool {
        self.cfg.is_some()
    }

    /// The sidecar's pid while it runs (for the memory check and the About page).
    pub async fn pid(&self) -> Option<u32> {
        let r = self.running.lock().await;
        r.as_ref().filter(|r| !r.dead.load(Ordering::SeqCst)).and_then(|r| r.pid)
    }

    /// How many times it has been started.
    pub fn starts(&self) -> u64 {
        self.starts.load(Ordering::Relaxed)
    }

    /// A typed call.
    pub async fn call<P: Serialize, T: DeserializeOwned>(&self, method: &str, params: P) -> Result<T> {
        let params = serde_json::to_value(params).map_err(|e| BridgeError::Protocol(e.to_string()))?;
        let v = self.call_value(method, params).await?;
        serde_json::from_value(v).map_err(|e| BridgeError::Protocol(format!("{method}: {e}")))
    }

    /// One request, one reply.
    pub async fn call_value(&self, method: &str, params: Value) -> Result<Value> {
        let cfg = self.cfg.as_ref().ok_or(BridgeError::NotConfigured)?;
        let run = self.ensure(cfg).await?;
        run.busy.fetch_add(1, Ordering::SeqCst);
        run.touch();
        let out = self.send(&run, method, params, cfg.call_timeout).await;
        run.touch();
        run.busy.fetch_sub(1, Ordering::SeqCst);
        out
    }

    async fn send(&self, run: &Arc<Running>, method: &str, params: Value, timeout: Duration) -> Result<Value> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        lock(&run.pending).insert(id, tx);
        let mut line = serde_json::to_vec(&json!({ "id": id, "method": method, "params": params }))
            .map_err(|e| BridgeError::Protocol(e.to_string()))?;
        line.push(b'\n');
        {
            let mut stdin = run.stdin.lock().await;
            let Some(w) = stdin.as_mut() else {
                lock(&run.pending).remove(&id);
                return Err(BridgeError::Exited);
            };
            if w.write_all(&line).await.is_err() || w.flush().await.is_err() {
                lock(&run.pending).remove(&id);
                run.fail_all();
                return Err(BridgeError::Exited);
            }
        }
        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(r)) => r,
            Ok(Err(_)) => Err(BridgeError::Exited),
            Err(_) => {
                lock(&run.pending).remove(&id);
                // Tell the sidecar to drop it (best effort; it may already be done).
                let cancel = format!("{{\"id\":0,\"method\":\"cancel\",\"params\":{{\"id\":{id}}}}}\n");
                if let Some(w) = run.stdin.lock().await.as_mut() {
                    let _ = w.write_all(cancel.as_bytes()).await;
                    let _ = w.flush().await;
                }
                Err(BridgeError::Timeout)
            }
        }
    }

    async fn ensure(&self, cfg: &BridgeConfig) -> Result<Arc<Running>> {
        let mut slot = self.running.lock().await;
        if let Some(r) = slot.as_ref()
            && !r.dead.load(Ordering::SeqCst)
        {
            return Ok(r.clone());
        }
        let aot = cfg.aot.as_deref().and_then(aot_flag);
        let mut child = Command::new(&cfg.program)
            .args(aot.as_ref().map(|(f, _)| f.clone()))
            .args(&cfg.args)
            .envs(cfg.env.iter().map(|(k, v)| (k, v)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .kill_on_drop(true)
            .spawn()
            .map_err(BridgeError::Spawn)?;
        self.starts.fetch_add(1, Ordering::Relaxed);
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().ok_or(BridgeError::Exited)?;
        let run = Arc::new(Running {
            stdin: Mutex::new(stdin),
            pending: StdMutex::new(HashMap::new()),
            dead: AtomicBool::new(false),
            busy: AtomicUsize::new(0),
            last: StdMutex::new(Instant::now()),
            pid: child.id(),
            child: StdMutex::new(Some(child)),
            grace: if aot.is_some_and(|(_, recording)| recording) { Duration::from_secs(120) } else { Duration::from_secs(5) },
        });
        tokio::spawn(read_replies(run.clone(), stdout, self.js.clone()));
        tokio::spawn(stop_when_idle(run.clone(), cfg.idle));
        *slot = Some(run.clone());
        Ok(run)
    }

    /// Stops the sidecar now (server shutdown). The next call starts it again.
    pub async fn stop(&self) {
        if let Some(r) = self.running.lock().await.take() {
            shut(&r).await;
        }
    }
}

/// Routes each reply line to its caller and runs the sidecar's own calls (`{"call": n, …}`); at end of output,
/// fails whatever is still waiting.
async fn read_replies(run: Arc<Running>, stdout: tokio::process::ChildStdout, js: Arc<js::JsHost>) {
    let mut lines = BufReader::new(stdout).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        if let Some(n) = v.get("call").and_then(Value::as_u64) {
            tokio::spawn(answer(run.clone(), js.clone(), n, v));
            continue;
        }
        let Some(id) = v.get("id").and_then(Value::as_u64) else { continue };
        let Some(tx) = lock(&run.pending).remove(&id) else { continue };
        let out = match v.get("error") {
            Some(e) if !e.is_null() => Err(BridgeError::Remote {
                kind: e.get("kind").and_then(Value::as_str).unwrap_or("error").to_owned(),
                message: e.get("message").and_then(Value::as_str).unwrap_or("the extension failed").to_owned(),
            }),
            _ => Ok(v.get("result").cloned().unwrap_or(Value::Null)),
        };
        let _ = tx.send(out);
    }
    run.fail_all();
    js.reset();
    // Reap it so no zombie is left.
    let child = lock(&run.child).take();
    if let Some(mut c) = child {
        let _ = c.wait().await;
    }
}

/// Answers one call from the sidecar. Only `js.*` exists: the sidecar has no other reason to ask.
async fn answer(run: Arc<Running>, js: Arc<js::JsHost>, n: u64, v: Value) {
    let method = v.get("method").and_then(Value::as_str).unwrap_or("");
    let params = v.get("params").cloned().unwrap_or(Value::Null);
    let out = if method.starts_with("js.") { js.call(method, params).await } else { Err(format!("the server has no call {method}")) };
    let reply = match out {
        Ok(result) => json!({ "answer": n, "result": result }),
        Err(message) => json!({ "answer": n, "error": { "kind": "script", "message": message } }),
    };
    let Ok(mut line) = serde_json::to_vec(&reply) else { return };
    line.push(b'\n');
    if let Some(w) = run.stdin.lock().await.as_mut() {
        let _ = w.write_all(&line).await;
        let _ = w.flush().await;
    }
}

async fn stop_when_idle(run: Arc<Running>, idle: Duration) {
    let step = (idle / 4).clamp(Duration::from_millis(50), Duration::from_secs(15));
    loop {
        tokio::time::sleep(step).await;
        if run.dead.load(Ordering::SeqCst) {
            return;
        }
        let quiet = lock(&run.last).elapsed();
        if run.busy.load(Ordering::SeqCst) == 0 && quiet >= idle {
            shut(&run).await;
            return;
        }
    }
}

/// Closes stdin (the sidecar exits on end of input), then kills it if it has not gone within its grace time.
async fn shut(run: &Arc<Running>) {
    run.dead.store(true, Ordering::SeqCst);
    run.stdin.lock().await.take();
    let run = run.clone();
    tokio::spawn(async move {
        tokio::time::sleep(run.grace).await;
        let child = lock(&run.child).take();
        if let Some(mut c) = child {
            let _ = c.start_kill();
            let _ = c.wait().await;
        }
        run.fail_all();
    });
}
