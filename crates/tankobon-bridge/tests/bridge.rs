//! The bridge against a fake sidecar (a Python script speaking the same wire).

use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::Duration;
use tankobon_bridge::{Bridge, BridgeConfig, BridgeError};

fn fake(idle_ms: u64, timeout_ms: u64) -> Option<std::sync::Arc<Bridge>> {
    let python = which("python3")?;
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fake_sidecar.py");
    Some(Bridge::new(Some(BridgeConfig {
        program: python,
        args: vec!["-I".into(), script.display().to_string()],
        idle: Duration::from_millis(idle_ms),
        call_timeout: Duration::from_millis(timeout_ms),
        env: Vec::new(),
        aot: None,
    })))
}

fn which(name: &str) -> Option<PathBuf> {
    std::env::var_os("PATH")?.to_str()?.split(':').map(|d| PathBuf::from(d).join(name)).find(|p| p.is_file())
}

#[tokio::test]
async fn calls_errors_noise_and_out_of_order_replies() {
    let Some(b) = fake(60_000, 5_000) else { return };
    let v: Value = b.call("echo", json!({ "a": 1 })).await.expect("echo");
    assert_eq!(v, json!({ "a": 1 }));
    // A slow call does not hold up a quick one behind it.
    let (slow, quick) = tokio::join!(b.call_value("slow", json!({ "s": 0.4 })), async {
        tokio::time::sleep(Duration::from_millis(50)).await;
        let t = std::time::Instant::now();
        let r = b.call_value("echo", json!("hi")).await;
        (r, t.elapsed())
    });
    assert_eq!(slow.expect("slow"), json!(0.4));
    assert_eq!(quick.0.expect("quick"), json!("hi"));
    assert!(quick.1 < Duration::from_millis(300));
    let e = b.call_value("fail", json!({})).await.expect_err("remote error");
    assert_eq!(e.kind(), "network");
    assert_eq!(e.to_string(), "HTTP 503");
    assert_eq!(b.call_value("noise", json!({})).await.expect("noise skipped"), json!("ok"));
    assert_eq!(b.starts(), 1);
}

#[tokio::test]
async fn a_crash_fails_the_call_and_the_next_call_restarts() {
    let Some(b) = fake(60_000, 5_000) else { return };
    let first = b.pid().await;
    assert!(first.is_none(), "not started before the first call");
    let _: Value = b.call("echo", 1).await.expect("start");
    let e = b.call_value("crash", json!({})).await.expect_err("crash");
    assert!(matches!(e, BridgeError::Exited), "{e:?}");
    let v: Value = b.call("echo", 2).await.expect("restarted");
    assert_eq!(v, json!(2));
    assert_eq!(b.starts(), 2);
}

#[tokio::test]
async fn it_stops_when_idle_but_not_mid_call() {
    let Some(b) = fake(300, 5_000) else { return };
    // A call longer than the idle time keeps it alive.
    assert_eq!(b.call_value("slow", json!({ "s": 0.6 })).await.expect("slow"), json!(0.6));
    assert!(b.pid().await.is_some());
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert!(b.pid().await.is_none(), "stopped after idling");
    let _: Value = b.call("echo", 3).await.expect("started again");
    assert_eq!(b.starts(), 2);
}

#[tokio::test]
async fn timeouts_and_no_sidecar() {
    let Some(b) = fake(60_000, 200) else { return };
    let e = b.call_value("slow", json!({ "s": 1 })).await.expect_err("timeout");
    assert!(matches!(e, BridgeError::Timeout));
    // The process is still good for the next call.
    assert_eq!(b.call_value("echo", json!(4)).await.expect("after timeout"), json!(4));
    let none = Bridge::new(None);
    assert!(!none.available());
    assert!(matches!(none.call_value("echo", json!(1)).await, Err(BridgeError::NotConfigured)));
}

#[tokio::test]
async fn the_sidecar_can_ask_the_server_to_run_javascript() {
    let Some(b) = fake(60_000, 5_000) else { return };
    let v = b.call_value("js", json!({ "script": "[1, 2].map(x => x * 21)" })).await.expect("js");
    assert_eq!(v["result"]["value"], json!([21, 42]));
    let e = b.call_value("js", json!({ "script": "nope(" })).await.expect("syntax error comes back as an answer");
    assert_eq!(e["error"]["kind"], json!("script"));
}
