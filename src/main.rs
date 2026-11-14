#![forbid(unsafe_code)]

use herdr_tilish::client::HerdrClient;
use herdr_tilish::config::{load_config, should_skip_pane};
use herdr_tilish::layout::{build_layout_tree, extract_pane_ids, plan_splits, LayoutKind};
use herdr_tilish::state::{load_state, save_state, state_dir, StateLock};
use serde_json::{json, Value};
use std::env;
use std::process::ExitCode;

fn apply_layout_to_tab(
    client: &HerdrClient,
    tab_id: &str,
    layout_kind: LayoutKind,
    main_ratio: f64,
    skip_commands: &[String],
) -> Result<bool, String> {
    let exported_resp = client.call("layout.export", json!({ "tab_id": tab_id }))?;
    let exported = exported_resp.get("layout").unwrap_or(&exported_resp);
    if exported.get("zoomed").and_then(Value::as_bool) == Some(true) {
        return Ok(false);
    }

    let workspace_id = exported
        .get("workspace_id")
        .and_then(Value::as_str)
        .ok_or("missing workspace_id")?;
    let focused_pane_id = exported
        .get("focused_pane_id")
        .and_then(Value::as_str)
        .map(str::to_string);
    let root = exported.get("root").ok_or("missing layout root")?;
    let pane_ids = extract_pane_ids(root);
    if pane_ids.len() <= 1 {
        return Ok(false);
    }

    if !skip_commands.is_empty() {
        for pid in &pane_ids {
            if let Ok(pinfo_resp) = client.call("pane.process_info", json!({ "pane_id": pid })) {
                let pinfo = pinfo_resp.get("process_info").unwrap_or(&pinfo_resp);
                if should_skip_pane(pinfo, skip_commands) {
                    return Ok(false);
                }
            }
        }
    }

    let desired = build_layout_tree(layout_kind, &pane_ids, main_ratio).map_err(str::to_string)?;
    let ops = plan_splits(&desired);
    let root_pane = &pane_ids[0];
    let mut staging_tab_id: Option<String> = None;

    for pid in pane_ids.iter().filter(|p| *p != root_pane) {
        if let Some(ref st_id) = staging_tab_id {
            client.call(
                "pane.move",
                json!({
                    "pane_id": pid,
                    "destination": {
                        "type": "tab",
                        "tab_id": st_id,
                        "split": "right",
                        "ratio": 0.5,
                    },
                    "focus": false,
                }),
            )?;
        } else {
            let res = client.call(
                "pane.move",
                json!({
                    "pane_id": pid,
                    "destination": {
                        "type": "new_tab",
                        "workspace_id": workspace_id,
                        "label": "_tilish_staging",
                    },
                    "focus": false,
                }),
            )?;
            staging_tab_id = res
                .get("move_result")
                .and_then(|mr| mr.get("pane"))
                .or_else(|| res.get("pane"))
                .and_then(|p| p.get("tab_id"))
                .and_then(Value::as_str)
                .map(str::to_string);
        }
    }

    for op in ops {
        client.call(
            "pane.move",
            json!({
                "pane_id": op.incoming,
                "destination": {
                    "type": "tab",
                    "tab_id": tab_id,
                    "target_pane_id": op.anchor,
                    "split": op.direction,
                    "ratio": op.ratio,
                },
                "focus": false,
            }),
        )?;
    }

    if let Some(fpid) = focused_pane_id {
        let _ = client.call("pane.focus", json!({ "pane_id": fpid }));
    }
    Ok(true)
}

fn resolve_context() -> (Option<String>, Option<String>) {
    let mut tab_id = env::var("HERDR_TAB_ID").ok().filter(|s| !s.is_empty());
    let mut pane_id = env::var("HERDR_PANE_ID").ok().filter(|s| !s.is_empty());
    if let Ok(raw) = env::var("HERDR_PLUGIN_CONTEXT_JSON") {
        if let Ok(ctx) = serde_json::from_str::<Value>(&raw) {
            if tab_id.is_none() {
                tab_id = ctx
                    .get("tab_id")
                    .and_then(Value::as_str)
                    .map(str::to_string);
            }
            if pane_id.is_none() {
                pane_id = ctx
                    .get("pane_id")
                    .or_else(|| ctx.get("focused_pane_id"))
                    .and_then(Value::as_str)
                    .map(str::to_string);
            }
        }
    }
    (tab_id, pane_id)
}

fn handle_action(action: &str) -> Result<(), String> {
    let cfg = load_config();
    let dir = state_dir();
    let client = HerdrClient::from_env()?;
    let (mut tab_id, mut pane_id) = resolve_context();

    if tab_id.is_none() {
        let params = match pane_id {
            Some(ref pid) => json!({ "caller_pane_id": pid }),
            None => json!({}),
        };
        let cur_resp = client.call("pane.current", params)?;
        let cur = cur_resp.get("pane").unwrap_or(&cur_resp);
        tab_id = cur
            .get("tab_id")
            .and_then(Value::as_str)
            .map(str::to_string);
        if pane_id.is_none() {
            pane_id = cur
                .get("pane_id")
                .and_then(Value::as_str)
                .map(str::to_string);
        }
    }
    let Some(tab_id) = tab_id else {
        return Ok(());
    };

    let _lock = StateLock::acquire(&dir)?;
    let mut state = load_state(&dir);

    if action == "toggle-auto" {
        let cur = state.auto_tile.unwrap_or(cfg.auto_tile);
        let next = !cur;
        state.auto_tile = Some(next);
        save_state(&dir, &state)?;
        let status = if next { "enabled" } else { "disabled" };
        let _ = client.call(
            "notification.show",
            json!({ "title": "herdr-tilish", "body": format!("Auto-tiling {status}") }),
        );
        return Ok(());
    }

    let current_layout = state
        .tabs
        .get(&tab_id)
        .and_then(|s| s.parse::<LayoutKind>().ok())
        .unwrap_or(cfg.default_layout);

    if action == "new-pane" {
        let mut params = serde_json::Map::new();
        params.insert("direction".to_string(), json!("right"));
        params.insert("ratio".to_string(), json!(0.5));
        if let Some(pid) = pane_id {
            params.insert("pane_id".to_string(), json!(pid));
        }
        let res = client.call("pane.split", Value::Object(params))?;
        let new_pane_id = res
            .get("pane")
            .and_then(|p| p.get("pane_id"))
            .and_then(Value::as_str)
            .map(str::to_string);
        apply_layout_to_tab(
            &client,
            &tab_id,
            current_layout,
            cfg.main_ratio,
            &cfg.skip_commands,
        )?;
        if let Some(npid) = new_pane_id {
            let _ = client.call("pane.focus", json!({ "pane_id": npid }));
        }
        return Ok(());
    }

    if action == "cycle" {
        let next_layout = current_layout.next();
        state
            .tabs
            .insert(tab_id.clone(), next_layout.as_str().to_string());
        save_state(&dir, &state)?;
        apply_layout_to_tab(
            &client,
            &tab_id,
            next_layout,
            cfg.main_ratio,
            &cfg.skip_commands,
        )?;
        return Ok(());
    }

    if let Ok(kind) = action.parse::<LayoutKind>() {
        state.tabs.insert(tab_id.clone(), kind.as_str().to_string());
        save_state(&dir, &state)?;
        apply_layout_to_tab(&client, &tab_id, kind, cfg.main_ratio, &cfg.skip_commands)?;
        return Ok(());
    }

    if action == "refresh" {
        apply_layout_to_tab(
            &client,
            &tab_id,
            current_layout,
            cfg.main_ratio,
            &cfg.skip_commands,
        )?;
        return Ok(());
    }

    Err(format!("unknown action: {action}"))
}

fn handle_event() -> Result<(), String> {
    let cfg = load_config();
    let dir = state_dir();
    let mut tab_id = env::var("HERDR_TAB_ID").ok().filter(|s| !s.is_empty());
    if let Ok(raw) = env::var("HERDR_PLUGIN_EVENT_JSON") {
        if let Ok(ev) = serde_json::from_str::<Value>(&raw) {
            if tab_id.is_none() {
                tab_id = ev
                    .get("tab_id")
                    .or_else(|| ev.get("pane").and_then(|p| p.get("tab_id")))
                    .and_then(Value::as_str)
                    .map(str::to_string);
            }
        }
    }
    let Some(tab_id) = tab_id else {
        return Ok(());
    };

    let _lock = StateLock::acquire(&dir)?;
    let state = load_state(&dir);
    if !state.auto_tile.unwrap_or(cfg.auto_tile) {
        return Ok(());
    }
    let layout_kind = state
        .tabs
        .get(&tab_id)
        .and_then(|s| s.parse::<LayoutKind>().ok())
        .unwrap_or(cfg.default_layout);
    let client = HerdrClient::from_env()?;
    // Ignore errors when the tab closed with its last pane.
    let _ = apply_layout_to_tab(
        &client,
        &tab_id,
        layout_kind,
        cfg.main_ratio,
        &cfg.skip_commands,
    );
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    let res = match args.get(1).map(String::as_str) {
        Some("event") => handle_event(),
        Some("action") => match args.get(2).map(String::as_str) {
            Some(act) => handle_action(act),
            None => Err("Usage: herdr-tilish action <name>".to_string()),
        },
        _ => Err("Usage: herdr-tilish <action <name>|event>".to_string()),
    };
    if let Err(err) = res {
        eprintln!("herdr-tilish: {err}");
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}
