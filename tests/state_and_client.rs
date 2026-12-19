use herdr_tilish::client::HerdrClient;
use herdr_tilish::state::{load_state, save_state, PluginState, StateLock};
#[cfg(unix)]
use serde_json::{json, Value};
use std::fs;
#[cfg(unix)]
use std::io::{BufRead, BufReader, Write};
#[cfg(unix)]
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

#[cfg(unix)]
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

    let client = HerdrClient::new(sock_path.to_string_lossy().into_owned());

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

#[test]
fn state_focus_history_tracks_mru_and_prunes() {
    let mut state = PluginState::default();

    assert!(state.record_focus("t1", "p1"));
    assert!(!state.record_focus("t1", "p1")); // duplicate top is a no-op
    assert!(state.record_focus("t1", "p2"));
    assert!(state.record_focus("t1", "p3"));
    assert!(state.record_focus("t1", "p1")); // moves p1 to top

    assert_eq!(
        state.focus_history.get("t1").map(Vec::as_slice),
        Some(&["p2".to_string(), "p3".to_string(), "p1".to_string()][..])
    );

    let live = vec!["p2".to_string(), "p3".to_string()];
    assert_eq!(state.last_focused_pane("t1", &live), Some("p3".to_string()));

    assert!(state.remove_pane_from_history("t1", "p1"));
    assert!(!state.remove_pane_from_history("t1", "p1"));
    assert_eq!(
        state.focus_history.get("t1").map(Vec::as_slice),
        Some(&["p2".to_string(), "p3".to_string()][..])
    );

    assert!(state.prune_tab_history("t1", &["p2".to_string()]));
    assert_eq!(
        state.focus_history.get("t1").map(Vec::as_slice),
        Some(&["p2".to_string()][..])
    );

    assert!(state.remove_pane_from_history("t1", "p2"));
    assert!(!state.focus_history.contains_key("t1"));
}

#[cfg(unix)]
fn run_tilish_event(
    bin: &str,
    state_dir: &std::path::Path,
    sock_path: &std::path::Path,
    event: &str,
    tab_id: &str,
    pane_id: &str,
) {
    let status = process::Command::new(bin)
        .arg("event")
        .env("HERDR_PLUGIN_STATE_DIR", state_dir)
        .env("HERDR_SOCKET_PATH", sock_path)
        .env("HERDR_PLUGIN_EVENT", event)
        .env("HERDR_TAB_ID", tab_id)
        .env("HERDR_PANE_ID", pane_id)
        .env(
            "HERDR_PLUGIN_EVENT_JSON",
            json!({ "event": event, "tab_id": tab_id, "pane_id": pane_id }).to_string(),
        )
        .status()
        .expect("run herdr-tilish event");
    assert!(status.success(), "herdr-tilish event {event} failed");
}

#[cfg(unix)]
#[test]
fn close_pane_restores_last_focused_pane() {
    let dir = TempDir::new("f1");
    let sock_path = dir.path.join("herdr.sock");
    let listener = UnixListener::bind(&sock_path).expect("bind unix socket");
    let bin = env!("CARGO_BIN_EXE_herdr-tilish");

    let recorded_calls = Arc::new(std::sync::Mutex::new(Vec::<(String, Value)>::new()));
    let calls_ref = Arc::clone(&recorded_calls);

    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop_ref = Arc::clone(&stop);

    listener
        .set_nonblocking(true)
        .expect("set nonblocking listener");

    let server = thread::spawn(move || {
        while !stop_ref.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    stream.set_nonblocking(false).unwrap();
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 {
                        continue;
                    }
                    let req: Value = serde_json::from_str(&line).unwrap();
                    let method = req["method"].as_str().unwrap().to_string();
                    let params = req["params"].clone();
                    calls_ref.lock().unwrap().push((method.clone(), params));

                    let result = match method.as_str() {
                        "layout.export" => json!({
                            "layout": {
                                "workspace_id": "w1",
                                "focused_pane_id": "p2",
                                "zoomed": false,
                                "root": {
                                    "type": "split",
                                    "direction": "right",
                                    "ratio": 0.5,
                                    "first": { "type": "pane", "pane_id": "p1" },
                                    "second": { "type": "pane", "pane_id": "p2" }
                                }
                            }
                        }),
                        "pane.move" => json!({
                            "move_result": { "pane": { "pane_id": "p2", "tab_id": "t_staging" } }
                        }),
                        _ => json!({}),
                    };

                    let resp = json!({
                        "id": req["id"],
                        "ok": true,
                        "result": result,
                    });
                    let mut out = serde_json::to_string(&resp).unwrap();
                    out.push('\n');
                    stream.write_all(out.as_bytes()).unwrap();
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(e) => panic!("accept failed: {e}"),
            }
        }
    });

    // Focus p2 -> p1 -> p3, then close p3.
    // Even though mock layout.export reports focused_pane_id = "p2" (e.g. sibling),
    // herdr-tilish should focus "p1" (the last focused pane before p3).
    run_tilish_event(bin, &dir.path, &sock_path, "pane.focused", "t1", "p2");
    run_tilish_event(bin, &dir.path, &sock_path, "pane.focused", "t1", "p1");
    run_tilish_event(bin, &dir.path, &sock_path, "pane.focused", "t1", "p3");
    run_tilish_event(bin, &dir.path, &sock_path, "pane.closed", "t1", "p3");

    stop.store(true, Ordering::Relaxed);
    server.join().unwrap();

    let calls = recorded_calls.lock().unwrap();
    let focus_calls: Vec<&str> = calls
        .iter()
        .filter(|(m, _)| m == "pane.focus")
        .filter_map(|(_, p)| p.get("pane_id").and_then(Value::as_str))
        .collect();
    assert_eq!(focus_calls, vec!["p1"]);
}

#[cfg(unix)]
#[test]
fn close_pane_restores_focus_when_auto_tile_disabled() {
    let dir = TempDir::new("f2");
    let sock_path = dir.path.join("herdr.sock");
    let listener = UnixListener::bind(&sock_path).expect("bind unix socket");
    let bin = env!("CARGO_BIN_EXE_herdr-tilish");

    let mut state = PluginState {
        auto_tile: Some(false),
        ..Default::default()
    };
    state.record_focus("t1", "p2");
    state.record_focus("t1", "p1");
    state.record_focus("t1", "p3");
    save_state(&dir.path, &state).expect("save initial state");

    let server = thread::spawn(move || {
        let mut focus_targets = Vec::new();
        for stream in listener.incoming().take(2) {
            let mut stream = stream.expect("accept");
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let req: Value = serde_json::from_str(&line).unwrap();
            let method = req["method"].as_str().unwrap();
            let result = if method == "layout.export" {
                json!({
                    "layout": {
                        "workspace_id": "w1",
                        "focused_pane_id": "p2",
                        "zoomed": false,
                        "root": {
                            "type": "split",
                            "direction": "right",
                            "ratio": 0.5,
                            "first": { "type": "pane", "pane_id": "p1" },
                            "second": { "type": "pane", "pane_id": "p2" }
                        }
                    }
                })
            } else {
                if method == "pane.focus" {
                    if let Some(pid) = req["params"].get("pane_id").and_then(Value::as_str) {
                        focus_targets.push(pid.to_string());
                    }
                }
                json!({})
            };
            let resp = json!({ "id": req["id"], "ok": true, "result": result });
            let mut out = serde_json::to_string(&resp).unwrap();
            out.push('\n');
            stream.write_all(out.as_bytes()).unwrap();
        }
        focus_targets
    });

    run_tilish_event(bin, &dir.path, &sock_path, "pane.exited", "t1", "p3");
    let focus_targets = server.join().unwrap();
    assert_eq!(focus_targets, vec!["p1"]);
}

#[cfg(unix)]
#[test]
fn reshape_suppresses_spurious_pane_focused_events() {
    let dir = TempDir::new("f3");
    let sock_path = dir.path.join("herdr.sock");
    let listener = UnixListener::bind(&sock_path).expect("bind unix socket");
    let bin = env!("CARGO_BIN_EXE_herdr-tilish");

    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop_ref = Arc::clone(&stop);
    listener.set_nonblocking(true).unwrap();

    let server = thread::spawn(move || {
        while !stop_ref.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    stream.set_nonblocking(false).unwrap();
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 {
                        continue;
                    }
                    let req: Value = serde_json::from_str(&line).unwrap();
                    let method = req["method"].as_str().unwrap();
                    let result = match method {
                        "layout.export" => json!({
                            "layout": {
                                "workspace_id": "w1",
                                "focused_pane_id": "p3",
                                "zoomed": false,
                                "root": {
                                    "type": "split",
                                    "direction": "right",
                                    "ratio": 0.5,
                                    "first": { "type": "pane", "pane_id": "p1" },
                                    "second": {
                                        "type": "split",
                                        "direction": "right",
                                        "ratio": 0.5,
                                        "first": { "type": "pane", "pane_id": "p2" },
                                        "second": { "type": "pane", "pane_id": "p3" }
                                    }
                                }
                            }
                        }),
                        "pane.move" => json!({
                            "move_result": { "pane": { "pane_id": "p2", "tab_id": "t_staging" } }
                        }),
                        _ => json!({}),
                    };
                    let resp = json!({ "id": req["id"], "ok": true, "result": result });
                    let mut out = serde_json::to_string(&resp).unwrap();
                    out.push('\n');
                    stream.write_all(out.as_bytes()).unwrap();
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(e) => panic!("accept failed: {e}"),
            }
        }
    });

    // Focus p2 -> p1 -> p3, then pane.created triggers reshape.
    run_tilish_event(bin, &dir.path, &sock_path, "pane.focused", "t1", "p2");
    run_tilish_event(bin, &dir.path, &sock_path, "pane.focused", "t1", "p1");
    run_tilish_event(bin, &dir.path, &sock_path, "pane.focused", "t1", "p3");
    run_tilish_event(bin, &dir.path, &sock_path, "pane.created", "t1", "p3");

    // Spurious pane.focused events emitted during pane.move should be ignored.
    run_tilish_event(
        bin,
        &dir.path,
        &sock_path,
        "pane.focused",
        "t_staging",
        "p2",
    );
    run_tilish_event(bin, &dir.path, &sock_path, "pane.focused", "t1", "p2");

    stop.store(true, Ordering::Relaxed);
    server.join().unwrap();

    let state = load_state(&dir.path);
    assert!(!state.focus_history.contains_key("t_staging"));
    assert_eq!(
        state.focus_history.get("t1").map(Vec::as_slice),
        Some(&["p2".to_string(), "p1".to_string(), "p3".to_string()][..])
    );
}

#[cfg(unix)]
#[derive(Default)]
struct MockTab {
    label: String,
    panes: Vec<String>,
}

#[cfg(unix)]
struct MockHerdr {
    tabs: std::collections::HashMap<String, MockTab>,
    next_staging_seq: u64,
    fail_move_back_for: Option<String>,
    closed_tabs: Vec<String>,
}

#[cfg(unix)]
impl MockHerdr {
    fn new(initial_panes: Vec<&str>) -> Self {
        let mut tabs = std::collections::HashMap::new();
        tabs.insert(
            "t1".to_string(),
            MockTab {
                label: "main".to_string(),
                panes: initial_panes.into_iter().map(str::to_string).collect(),
            },
        );
        Self {
            tabs,
            next_staging_seq: 1,
            fail_move_back_for: None,
            closed_tabs: Vec::new(),
        }
    }

    fn build_chain(panes: &[String], direction: &str) -> Value {
        if panes.len() == 1 {
            return json!({ "type": "pane", "pane_id": panes[0] });
        }
        json!({
            "type": "split",
            "direction": direction,
            "ratio": 0.5,
            "first": { "type": "pane", "pane_id": panes[0] },
            "second": Self::build_chain(&panes[1..], direction),
        })
    }

    fn handle(&mut self, method: &str, params: &Value) -> Result<Value, String> {
        match method {
            "layout.export" => {
                let tab_id = params["tab_id"].as_str().unwrap_or("");
                let tab = self
                    .tabs
                    .get(tab_id)
                    .ok_or_else(|| format!("unknown tab {tab_id}"))?;
                if tab.panes.is_empty() {
                    return Err(format!("empty tab {tab_id}"));
                }
                let root = Self::build_chain(&tab.panes, "right");
                Ok(json!({
                    "layout": {
                        "workspace_id": "w1",
                        "label": tab.label,
                        "focused_pane_id": tab.panes[0],
                        "zoomed": false,
                        "root": root,
                    }
                }))
            }
            "pane.move" => {
                let pane_id = params["pane_id"].as_str().unwrap().to_string();
                let dest = &params["destination"];
                let dest_type = dest["type"].as_str().unwrap();

                if dest_type == "tab" {
                    let target_tab = dest["tab_id"].as_str().unwrap().to_string();
                    if self.fail_move_back_for.as_deref() == Some(pane_id.as_str())
                        && target_tab == "t1"
                        && dest.get("target_pane_id").is_some()
                    {
                        return Err("simulated move back failure".to_string());
                    }
                    for tab in self.tabs.values_mut() {
                        tab.panes.retain(|p| p != &pane_id);
                    }
                    self.tabs
                        .entry(target_tab.clone())
                        .or_default()
                        .panes
                        .push(pane_id.clone());
                    Ok(json!({
                        "move_result": { "pane": { "pane_id": pane_id, "tab_id": target_tab } }
                    }))
                } else {
                    let label = dest["label"]
                        .as_str()
                        .unwrap_or("_tilish_staging")
                        .to_string();
                    let st_id = format!("t_staging_{}", self.next_staging_seq);
                    self.next_staging_seq += 1;
                    for tab in self.tabs.values_mut() {
                        tab.panes.retain(|p| p != &pane_id);
                    }
                    self.tabs.insert(
                        st_id.clone(),
                        MockTab {
                            label,
                            panes: vec![pane_id.clone()],
                        },
                    );
                    Ok(json!({
                        "move_result": { "pane": { "pane_id": pane_id, "tab_id": st_id } }
                    }))
                }
            }
            "tab.close" => {
                let tab_id = params["tab_id"].as_str().unwrap_or("").to_string();
                self.closed_tabs.push(tab_id.clone());
                if let Some(tab) = self.tabs.get(&tab_id) {
                    if tab.panes.is_empty() {
                        self.tabs.remove(&tab_id);
                    }
                }
                Ok(json!({}))
            }
            _ => Ok(json!({})),
        }
    }
}

#[cfg(unix)]
fn spawn_mock_herdr(
    sock_path: &std::path::Path,
    mock: Arc<std::sync::Mutex<MockHerdr>>,
) -> (Arc<std::sync::atomic::AtomicBool>, thread::JoinHandle<()>) {
    let listener = UnixListener::bind(sock_path).expect("bind unix socket");
    listener.set_nonblocking(true).unwrap();
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop_ref = Arc::clone(&stop);

    let handle = thread::spawn(move || {
        while !stop_ref.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    stream.set_nonblocking(false).unwrap();
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 {
                        continue;
                    }
                    let req: Value = serde_json::from_str(&line).unwrap();
                    let method = req["method"].as_str().unwrap();
                    let params = &req["params"];
                    let resp = match mock.lock().unwrap().handle(method, params) {
                        Ok(result) => json!({ "id": req["id"], "ok": true, "result": result }),
                        Err(err) => json!({ "id": req["id"], "ok": false, "error": err }),
                    };
                    let mut out = serde_json::to_string(&resp).unwrap();
                    out.push('\n');
                    let _ = stream.write_all(out.as_bytes());
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(2));
                }
                Err(e) => panic!("accept failed: {e}"),
            }
        }
    });

    (stop, handle)
}

#[cfg(unix)]
#[test]
fn burst_pane_created_events_leave_no_panes_in_staging() {
    let dir = TempDir::new("burst-created");
    let sock_path = dir.path.join("herdr.sock");
    let bin = env!("CARGO_BIN_EXE_herdr-tilish");

    let mock = Arc::new(std::sync::Mutex::new(MockHerdr::new(vec![
        "p1", "p2", "p3", "p4",
    ])));
    let (stop, server) = spawn_mock_herdr(&sock_path, Arc::clone(&mock));

    // Fire three pane.created events concurrently with no delay between them.
    let handles: Vec<_> = ["p2", "p3", "p4"]
        .into_iter()
        .map(|pid| {
            let state_dir = dir.path.clone();
            let sock = sock_path.clone();
            thread::spawn(move || {
                run_tilish_event(bin, &state_dir, &sock, "pane.created", "t1", pid);
            })
        })
        .collect();

    for h in handles {
        h.join().unwrap();
    }

    stop.store(true, Ordering::Relaxed);
    server.join().unwrap();

    let guard = mock.lock().unwrap();
    let t1_panes = &guard.tabs.get("t1").expect("t1 exists").panes;
    assert_eq!(t1_panes.len(), 4);
    for pid in ["p1", "p2", "p3", "p4"] {
        assert!(t1_panes.contains(&pid.to_string()), "missing {pid} in t1");
    }
    for (tid, tab) in &guard.tabs {
        if tid != "t1" {
            assert!(
                tab.panes.is_empty(),
                "tab {tid} ({}) still holds panes: {:?}",
                tab.label,
                tab.panes
            );
        }
    }
    let state = load_state(&dir.path);
    assert!(state.staging_tabs.is_empty());
}

#[cfg(unix)]
#[test]
fn reshape_failure_recovers_panes_from_staging_and_closes_staging_tab() {
    let dir = TempDir::new("reshape-recover");
    let sock_path = dir.path.join("herdr.sock");
    let bin = env!("CARGO_BIN_EXE_herdr-tilish");

    let mut initial = MockHerdr::new(vec!["p1", "p2", "p3", "p4"]);
    initial.fail_move_back_for = Some("p3".to_string());
    let mock = Arc::new(std::sync::Mutex::new(initial));
    let (stop, server) = spawn_mock_herdr(&sock_path, Arc::clone(&mock));

    run_tilish_event(bin, &dir.path, &sock_path, "pane.created", "t1", "p4");

    stop.store(true, Ordering::Relaxed);
    server.join().unwrap();

    let guard = mock.lock().unwrap();
    let t1_panes = &guard.tabs.get("t1").expect("t1 exists").panes;
    assert_eq!(t1_panes.len(), 4);
    for pid in ["p1", "p2", "p3", "p4"] {
        assert!(t1_panes.contains(&pid.to_string()), "missing {pid} in t1");
    }
    assert!(
        guard
            .tabs
            .iter()
            .filter(|(tid, _)| *tid != "t1")
            .all(|(_, tab)| tab.panes.is_empty()),
        "panes stranded in staging: {:?}",
        guard
            .tabs
            .iter()
            .map(|(k, v)| (k, &v.panes))
            .collect::<Vec<_>>()
    );
    assert!(
        !guard.closed_tabs.is_empty(),
        "expected tab.close on staging"
    );
    let state = load_state(&dir.path);
    assert!(state.staging_tabs.is_empty());
}
