//! End-to-end tests for `herdr-tilish` CLI and action subcommands.

use std::process::Command;

#[test]
fn cli_usage_errors_return_nonzero() {
    let bin = env!("CARGO_BIN_EXE_herdr-tilish");

    let no_args = Command::new(bin).output().expect("run binary");
    assert!(!no_args.status.success());
    assert!(String::from_utf8_lossy(&no_args.stderr).contains("Usage:"));

    let missing_action = Command::new(bin)
        .arg("action")
        .output()
        .expect("run binary");
    assert!(!missing_action.status.success());
    assert!(String::from_utf8_lossy(&missing_action.stderr).contains("Usage:"));

    let unknown_cmd = Command::new(bin).arg("bogus").output().expect("run binary");
    assert!(!unknown_cmd.status.success());
    assert!(String::from_utf8_lossy(&unknown_cmd.stderr).contains("Usage:"));
}

#[cfg(unix)]
mod unix_e2e {
    use herdr_tilish::state::load_state;
    use serde_json::{json, Value};
    use std::fs;
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;
    use std::path::{Path, PathBuf};
    use std::process::{self, Command, Output};
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::Duration;

    static SEQ: AtomicU64 = AtomicU64::new(1);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(prefix: &str) -> Self {
            let seq = SEQ.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("herdr-tilish-e2e-{prefix}-{}-{seq}", process::id()));
            fs::create_dir_all(&path).expect("create temp dir");
            Self { path }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[derive(Default)]
    struct RecordedCalls {
        methods: Vec<(String, Value)>,
    }

    struct MockServer {
        sock_path: PathBuf,
        stop: Arc<AtomicBool>,
        calls: Arc<Mutex<RecordedCalls>>,
        handle: Option<thread::JoinHandle<()>>,
    }

    impl MockServer {
        fn start(dir: &Path, panes: Vec<&str>, zoomed: bool, process_name: Option<&str>) -> Self {
            let sock_path = dir.join("herdr.sock");
            let listener = UnixListener::bind(&sock_path).expect("bind unix socket");
            listener.set_nonblocking(true).unwrap();

            let stop = Arc::new(AtomicBool::new(false));
            let stop_ref = Arc::clone(&stop);
            let calls = Arc::new(Mutex::new(RecordedCalls::default()));
            let calls_ref = Arc::clone(&calls);
            let panes: Vec<String> = panes.into_iter().map(str::to_string).collect();
            let proc_name = process_name.map(str::to_string);

            let handle = thread::spawn(move || {
                let mut current_panes = panes;
                let mut staging_id: Option<String> = None;
                let mut next_pane_num = current_panes.len() + 1;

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
                            let method = req["method"].as_str().unwrap_or("").to_string();
                            let params = req["params"].clone();
                            calls_ref
                                .lock()
                                .unwrap()
                                .methods
                                .push((method.clone(), params.clone()));

                            let result = match method.as_str() {
                                "layout.export" => {
                                    let tab_id = params["tab_id"].as_str().unwrap_or("");
                                    let root = if staging_id.as_deref() == Some(tab_id) {
                                        Value::Null
                                    } else {
                                        build_right_chain(&current_panes)
                                    };
                                    json!({
                                        "layout": {
                                            "workspace_id": "w1",
                                            "focused_pane_id": current_panes[0],
                                            "zoomed": zoomed,
                                            "root": root,
                                        }
                                    })
                                }
                                "pane.process_info" => {
                                    let procs = match proc_name.as_deref() {
                                        Some(name) => json!([{ "name": name, "argv": [name] }]),
                                        None => json!([{ "name": "zsh", "argv": ["zsh"] }]),
                                    };
                                    json!({ "process_info": { "foreground_processes": procs } })
                                }
                                "pane.split" => {
                                    let new_id = format!("p{next_pane_num}");
                                    next_pane_num += 1;
                                    current_panes.push(new_id.clone());
                                    json!({ "pane": { "pane_id": new_id, "tab_id": "t1" } })
                                }
                                "pane.move" => {
                                    let dest = &params["destination"];
                                    if dest["type"].as_str() == Some("new_tab") {
                                        staging_id = Some("t_staging".to_string());
                                        json!({
                                            "move_result": {
                                                "pane": {
                                                    "pane_id": params["pane_id"],
                                                    "tab_id": "t_staging"
                                                }
                                            }
                                        })
                                    } else {
                                        json!({
                                            "move_result": {
                                                "pane": {
                                                    "pane_id": params["pane_id"],
                                                    "tab_id": dest["tab_id"]
                                                }
                                            }
                                        })
                                    }
                                }
                                _ => json!({}),
                            };

                            let resp = json!({ "id": req["id"], "ok": true, "result": result });
                            let mut out = serde_json::to_string(&resp).unwrap();
                            out.push('\n');
                            let _ = stream.write_all(out.as_bytes());
                        }
                        Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(5));
                        }
                        Err(e) => panic!("accept failed: {e}"),
                    }
                }
            });

            Self {
                sock_path,
                stop,
                calls,
                handle: Some(handle),
            }
        }

        fn call_names(&self) -> Vec<String> {
            self.calls
                .lock()
                .unwrap()
                .methods
                .iter()
                .map(|(m, _)| m.clone())
                .collect()
        }

        fn calls(&self) -> Vec<(String, Value)> {
            self.calls.lock().unwrap().methods.clone()
        }
    }

    impl Drop for MockServer {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(h) = self.handle.take() {
                let _ = h.join();
            }
        }
    }

    fn build_right_chain(panes: &[String]) -> Value {
        if panes.len() == 1 {
            return json!({ "type": "pane", "pane_id": panes[0] });
        }
        json!({
            "type": "split",
            "direction": "right",
            "ratio": 0.5,
            "first": { "type": "pane", "pane_id": panes[0] },
            "second": build_right_chain(&panes[1..]),
        })
    }

    fn run_action(
        dir: &Path,
        sock_path: &Path,
        action: &str,
        tab_id: &str,
        pane_id: &str,
        cfg_dir: Option<&Path>,
    ) -> Output {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_herdr-tilish"));
        cmd.args(["action", action])
            .env("HERDR_SOCKET_PATH", sock_path)
            .env("HERDR_PLUGIN_STATE_DIR", dir)
            .env("HERDR_TAB_ID", tab_id)
            .env("HERDR_PANE_ID", pane_id)
            .env_remove("HERDR_PLUGIN_CONTEXT_JSON");
        if let Some(c) = cfg_dir {
            cmd.env("HERDR_PLUGIN_CONFIG_DIR", c);
        } else {
            cmd.env_remove("HERDR_PLUGIN_CONFIG_DIR");
        }
        cmd.output().expect("run action")
    }

    #[test]
    fn toggle_auto_flips_state_and_notifies() {
        let dir = TempDir::new("toggle");
        let server = MockServer::start(&dir.path, vec!["p1", "p2"], false, None);

        let out1 = run_action(
            &dir.path,
            &server.sock_path,
            "toggle-auto",
            "t1",
            "p1",
            None,
        );
        assert!(out1.status.success());
        assert_eq!(load_state(&dir.path).auto_tile, Some(false));

        let out2 = run_action(
            &dir.path,
            &server.sock_path,
            "toggle-auto",
            "t1",
            "p1",
            None,
        );
        assert!(out2.status.success());
        assert_eq!(load_state(&dir.path).auto_tile, Some(true));

        let names = server.call_names();
        assert_eq!(
            names.iter().filter(|m| *m == "notification.show").count(),
            2
        );
    }

    #[test]
    fn cycle_and_explicit_layout_persist_and_reshape() {
        let dir = TempDir::new("cycle");
        let server = MockServer::start(&dir.path, vec!["p1", "p2", "p3"], false, None);

        // Default is main-vertical; cycling moves to main-horizontal.
        let out = run_action(&dir.path, &server.sock_path, "cycle", "t1", "p1", None);
        assert!(out.status.success());
        assert_eq!(
            load_state(&dir.path).tabs.get("t1").map(String::as_str),
            Some("main-horizontal")
        );

        let out2 = run_action(&dir.path, &server.sock_path, "tiled", "t1", "p1", None);
        assert!(out2.status.success());
        assert_eq!(
            load_state(&dir.path).tabs.get("t1").map(String::as_str),
            Some("tiled")
        );

        assert!(server.call_names().iter().any(|m| m == "pane.move"));
    }

    #[test]
    fn new_pane_splits_reshapes_and_focuses_new_pane() {
        let dir = TempDir::new("newpane");
        let server = MockServer::start(&dir.path, vec!["p1", "p2"], false, None);

        let out = run_action(&dir.path, &server.sock_path, "new-pane", "t1", "p1", None);
        assert!(out.status.success());

        let calls = server.calls();
        assert!(calls.iter().any(|(m, _)| m == "pane.split"));
        assert!(calls
            .iter()
            .any(|(m, p)| m == "pane.focus" && p["pane_id"] == "p3"));
    }

    #[test]
    fn swap_next_swaps_pane_positions() {
        let dir = TempDir::new("swap");
        let server = MockServer::start(&dir.path, vec!["p1", "p2", "p3"], false, None);

        let out = run_action(&dir.path, &server.sock_path, "swap-next", "t1", "p1", None);
        assert!(out.status.success());

        let calls = server.calls();
        assert!(calls.iter().any(|(m, p)| {
            m == "pane.swap" && p["source_pane_id"] == "p1" && p["target_pane_id"] == "p2"
        }));
    }

    #[test]
    fn zoomed_tab_skips_reshape() {
        let dir = TempDir::new("zoomed");
        let server = MockServer::start(&dir.path, vec!["p1", "p2", "p3"], true, None);

        let out = run_action(&dir.path, &server.sock_path, "refresh", "t1", "p1", None);
        assert!(out.status.success());
        assert!(!server.call_names().iter().any(|m| m == "pane.move"));
    }

    #[test]
    fn skip_commands_leaves_tab_untouched() {
        let dir = TempDir::new("skip");
        let cfg_dir = TempDir::new("skip-cfg");
        fs::write(
            cfg_dir.path.join("config.toml"),
            "skip_commands = [\"lazygit\"]\n",
        )
        .unwrap();
        let server = MockServer::start(&dir.path, vec!["p1", "p2", "p3"], false, Some("lazygit"));

        let out = run_action(
            &dir.path,
            &server.sock_path,
            "refresh",
            "t1",
            "p1",
            Some(&cfg_dir.path),
        );
        assert!(out.status.success());
        assert!(!server.call_names().iter().any(|m| m == "pane.move"));
    }

    #[test]
    fn unknown_action_returns_error() {
        let dir = TempDir::new("unknown");
        let server = MockServer::start(&dir.path, vec!["p1"], false, None);

        let out = run_action(
            &dir.path,
            &server.sock_path,
            "not-a-real-action",
            "t1",
            "p1",
            None,
        );
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stderr).contains("unknown action:"));
    }
}
