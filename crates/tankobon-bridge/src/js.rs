//! JavaScript for extensions, run in the server instead of the sidecar.
//!
//! A few extensions unpack obfuscated page lists with `app.cash.quickjs.QuickJs` (the QuickJS engine Mihon ships
//! on Android). Bundling a JavaScript engine for the JVM (GraalJS: about 80 MB of jars) only for them is not worth
//! it, so the sidecar's `QuickJs` class is a thin stub that asks the server, over the same wire, to run the script
//! here, in real QuickJS. See `docs/BRIDGE.md` ("Calls from the sidecar").
//!
//! One thread owns one QuickJS runtime. Each `QuickJs` object on the Java side is one context here (its globals
//! persist between `evaluate` calls, as they do on Android), until `close`. The runtime has a memory cap and every
//! script a time limit, and contexts left open by a crashed sidecar are dropped with it ([`JsHost::reset`]).

use rquickjs::context::EvalOptions;
use rquickjs::{Context, Runtime, Value as JsValue};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::oneshot;

/// The most memory all scripts together may hold.
const MEMORY: usize = 64 << 20;
/// The longest one script may run.
const TIME: Duration = Duration::from_secs(10);
/// The most contexts open at once (a leak in an extension must not grow without end).
const CONTEXTS: usize = 64;

enum Job {
    Call { method: String, params: Value, reply: oneshot::Sender<Result<Value, String>> },
    Reset,
}

/// The handle; the engine thread starts on the first call and stays (it holds a few hundred KB when idle).
pub struct JsHost {
    tx: Mutex<Option<mpsc::Sender<Job>>>,
    time: Duration,
}

impl Default for JsHost {
    fn default() -> Self {
        JsHost { tx: Mutex::new(None), time: TIME }
    }
}

impl JsHost {
    /// With another time limit per script (tests).
    pub fn with_time_limit(time: Duration) -> Self {
        JsHost { tx: Mutex::new(None), time }
    }

    /// Runs one `js.*` call from the sidecar.
    pub async fn call(&self, method: &str, params: Value) -> Result<Value, String> {
        let (reply, rx) = oneshot::channel();
        self.send(Job::Call { method: method.to_owned(), params, reply })?;
        rx.await.map_err(|_| "the script engine stopped".to_owned())?
    }

    /// Drops every context (the sidecar that owned them is gone).
    pub fn reset(&self) {
        let _ = self.send(Job::Reset);
    }

    fn send(&self, job: Job) -> Result<(), String> {
        let mut tx = self.tx.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if tx.is_none() {
            *tx = Some(spawn(self.time)?);
        }
        let Some(sender) = tx.as_ref() else { return Err("the script engine did not start".into()) };
        if let Err(mpsc::SendError(job)) = sender.send(job) {
            // The thread died (a panic in the engine): start a fresh one and try once more.
            let fresh = spawn(self.time)?;
            fresh.send(job).map_err(|_| "the script engine stopped".to_owned())?;
            *tx = Some(fresh);
        }
        Ok(())
    }
}

fn spawn(time: Duration) -> Result<mpsc::Sender<Job>, String> {
    let (tx, rx) = mpsc::channel::<Job>();
    std::thread::Builder::new()
        .name("tankobon-js".into())
        .stack_size(4 << 20)
        .spawn(move || engine(rx, time))
        .map_err(|e| format!("could not start the script engine: {e}"))?;
    Ok(tx)
}

fn engine(rx: mpsc::Receiver<Job>, time: Duration) {
    let Ok(rt) = Runtime::new() else { return };
    rt.set_memory_limit(MEMORY);
    rt.set_max_stack_size(1 << 20);
    let deadline: Arc<Mutex<Option<Instant>>> = Arc::default();
    let d = deadline.clone();
    rt.set_interrupt_handler(Some(Box::new(move || d.lock().ok().and_then(|g| *g).is_some_and(|t| Instant::now() > t))));
    let mut contexts: HashMap<u64, Context> = HashMap::new();
    let mut next = 1u64;
    while let Ok(job) = rx.recv() {
        match job {
            Job::Reset => contexts.clear(),
            Job::Call { method, params, reply } => {
                let out = match method.as_str() {
                    "js.create" => {
                        if contexts.len() >= CONTEXTS {
                            Err(format!("more than {CONTEXTS} scripts are open; close some first"))
                        } else {
                            match Context::full(&rt) {
                                Ok(c) => {
                                    let id = next;
                                    next += 1;
                                    contexts.insert(id, c);
                                    Ok(json!({ "context": id }))
                                }
                                Err(e) => Err(format!("could not make a script context: {e}")),
                            }
                        }
                    }
                    "js.close" => {
                        if let Some(id) = params.get("context").and_then(Value::as_u64) {
                            contexts.remove(&id);
                        }
                        Ok(Value::Null)
                    }
                    "js.eval" => {
                        let id = params.get("context").and_then(Value::as_u64).unwrap_or(0);
                        let script = params.get("script").and_then(Value::as_str).unwrap_or("");
                        match contexts.get(&id) {
                            None => Err("this script context is closed".to_owned()),
                            Some(c) => {
                                set(&deadline, Some(Instant::now() + time));
                                let out = eval(c, script, time);
                                set(&deadline, None);
                                rt.run_gc();
                                out
                            }
                        }
                    }
                    other => Err(format!("unknown call {other}")),
                };
                let _ = reply.send(out);
            }
        }
    }
}

fn set(d: &Mutex<Option<Instant>>, v: Option<Instant>) {
    if let Ok(mut g) = d.lock() {
        *g = v;
    }
}

fn eval(c: &Context, script: &str, time: Duration) -> Result<Value, String> {
    // Sloppy (non-strict) global code, as QuickJS on Android runs it: packed scripts rely on `eval`'s `var`s.
    let mut opts = EvalOptions::default();
    opts.global = true;
    opts.strict = false;
    c.with(|ctx| match ctx.eval_with_options::<JsValue, _>(script, opts) {
        Ok(v) => Ok(json!({ "value": to_json(&v, 0) })),
        Err(rquickjs::Error::Exception) => {
            let e = ctx.catch();
            let msg = e
                .as_object()
                .and_then(|o| o.get::<_, String>("message").ok())
                .or_else(|| e.as_string().and_then(|s| s.to_string().ok()))
                .unwrap_or_else(|| "the script failed".into());
            if msg == "interrupted" { Err(format!("the script ran longer than {} ms", time.as_millis())) } else { Err(msg) }
        }
        Err(e) => Err(e.to_string()),
    })
}

/// What the Java stub can turn back into what QuickJS on Android returns: booleans, numbers (an int when it is
/// one), strings, and arrays of those. Anything else is `null`, as there.
fn to_json(v: &JsValue, depth: u8) -> Value {
    if let Some(b) = v.as_bool() {
        return json!(b);
    }
    if let Some(i) = v.as_int() {
        return json!(i);
    }
    if let Some(f) = v.as_float() {
        return if f.fract() == 0.0 && f.abs() < 9.0e15 { json!(f as i64) } else { json!(f) };
    }
    if let Some(s) = v.as_string() {
        return s.to_string().map_or(Value::Null, Value::String);
    }
    if let Some(a) = v.as_array()
        && depth < 4
    {
        return Value::Array(a.iter::<JsValue>().map(|x| x.map_or(Value::Null, |x| to_json(&x, depth + 1))).collect());
    }
    Value::Null
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn ctx(h: &JsHost) -> Value {
        h.call("js.create", Value::Null).await.expect("create")["context"].clone()
    }

    #[tokio::test]
    async fn values_globals_errors_and_time_limit() {
        let h = JsHost::with_time_limit(Duration::from_millis(300));
        let c = ctx(&h).await;
        let ev = |s: &'static str| h.call("js.eval", json!({ "context": c, "script": s }));
        assert_eq!(ev("1 + 2").await.expect("int")["value"], json!(3));
        assert_eq!(ev("0.5 * 3").await.expect("float")["value"], json!(1.5));
        assert_eq!(ev("var x = 'ab'; x + 'c'").await.expect("string")["value"], json!("abc"));
        // Globals persist in one context, as on Android.
        assert_eq!(ev("x.length").await.expect("global")["value"], json!(2));
        assert_eq!(ev("[1, 2, 3]").await.expect("array")["value"], json!([1, 2, 3]));
        assert_eq!(ev("({a: 1})").await.expect("object")["value"], Value::Null);
        // The packer most sites use.
        let packed = r#"eval(function(p,a,c,k,e,d){while(c--)if(k[c])p=p.replace(new RegExp('\\b'+c.toString(a)+'\\b','g'),k[c]);return p}('0 1="2";',3,3,'var|u|ok'.split('|'),0,{})); u"#;
        assert_eq!(ev(packed).await.expect("packer")["value"], json!("ok"));
        let err = ev("throw new Error('nope')").await.expect_err("throws");
        assert!(err.contains("nope"), "{err}");
        let slow = ev("for(;;){}").await.expect_err("loops");
        assert!(slow.contains("longer"), "{slow}");
        // Still usable after an interrupted script.
        assert_eq!(ev("x").await.expect("after")["value"], json!("ab"));
        // A second context does not see the first one's globals.
        let c2 = ctx(&h).await;
        let other = h.call("js.eval", json!({ "context": c2, "script": "typeof x" })).await.expect("typeof");
        assert_eq!(other["value"], json!("undefined"));
        h.call("js.close", json!({ "context": c })).await.expect("close");
        assert!(ev("1").await.is_err());
        h.reset();
        assert!(h.call("js.eval", json!({ "context": c2, "script": "1" })).await.is_err());
    }
}
