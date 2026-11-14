use herdr_tilish::client::HerdrClient;
use herdr_tilish::state::{load_state, save_state, PluginState, StateLock};
use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::process;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

static TEST_DIR_SEQ: AtomicU64 = AtomicU64::new(1);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        let seq = TEST_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "herdr-tilish-test-{prefix}-{}-{seq}",
            process::id()
        ));
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[test]
fn state_load_missing_and_corrupt_returns_default() {
    let dir = TempDir::new("state-default");
    assert_eq!(load_state(&dir.path), PluginState::default());

    fs::write(dir.path.join("state.json"), "{not valid json").unwrap();
    assert_eq!(load_state(&dir.path), PluginState::default());
}

#[test]
fn state_save_and_load_roundtrip() {
    let dir = TempDir::new("state-roundtrip");
    let mut state = PluginState {
        auto_tile: Some(false),
        ..Default::default()
    };
    state
        .tabs
        .insert("tab-1".to_string(), "main-horizontal".to_string());
    state.tabs.insert("tab-2".to_string(), "tiled".to_string());

    save_state(&dir.path, &state).expect("save state");
    let loaded = load_state(&dir.path);
    assert_eq!(loaded, state);
}

#[test]
fn state_lock_serializes_concurrent_access() {
    let dir = TempDir::new("state-lock");
    let dir_path = Arc::new(dir.path.clone());

    let lock = StateLock::acquire(&dir_path).expect("acquire initial lock");
    let (tx, rx) = std::sync::mpsc::channel();
    let bg_dir = Arc::clone(&dir_path);

    let handle = thread::spawn(move || {
        let start = Instant::now();
        let _guard = StateLock::acquire(&bg_dir).expect("acquire second lock");
        tx.send(start.elapsed()).unwrap();
    });

    thread::sleep(Duration::from_millis(60));
    drop(lock);

    let waited = rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(
        waited >= Duration::from_millis(40),
        "expected second lock to block while first was held, waited {waited:?}"
    );
    handle.join().unwrap();
}

#[test]
fn client_from_env_errors_when_unset() {
    // Only run if HERDR_SOCKET_PATH isn't set in the test runner's environment.
    if std::env::var_os("HERDR_SOCKET_PATH").is_none() {
        let err = HerdrClient::from_env().err().expect("expected error");
        assert!(err.contains("HERDR_SOCKET_PATH"));
    }
}

#[test]
fn client_call_success_and_error_responses() {
    let dir = TempDir::new("client-ipc");
    let sock_path = dir.path.join("herdr.sock");
    let listener = UnixListener::bind(&sock_path).expect("bind unix socket");

    let server = thread::spawn(move || {
        for stream in listener.incoming().take(2) {
            let mut stream = stream.expect("accept");
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let req: Value = serde_json::from_str(&line).unwrap();
            let method = req["method"].as_str().unwrap();
            let resp = if method == "pane.current" {
                json!({
                    "id": req["id"],
                    "ok": true,
                    "result": { "pane": { "pane_id": "p1", "tab_id": "t1" } }
                })
            } else {
                json!({
                    "id": req["id"],
                    "ok": false,
                    "error": "unknown method"
                })
            };
            let mut out = serde_json::to_string(&resp).unwrap();
            out.push('\n');
            stream.write_all(out.as_bytes()).unwrap();
        }
    });

    std::env::set_var("HERDR_SOCKET_PATH", &sock_path);
    let client = HerdrClient::from_env().expect("client from env");

    let ok_res = client.call("pane.current", json!({})).expect("ok call");
    assert_eq!(ok_res["pane"]["pane_id"], "p1");
    assert_eq!(ok_res["pane"]["tab_id"], "t1");

    let err = client
        .call("bad.method", json!({}))
        .expect_err("expected error");
    assert!(err.contains("bad.method"));
    assert!(err.contains("unknown method"));

    server.join().unwrap();
}
