#![forbid(unsafe_code)]

use herdr_tilish::client::HerdrClient;
use herdr_tilish::config::{load_config, should_skip_pane};
use herdr_tilish::layout::{build_layout_tree, extract_pane_ids, plan_splits, LayoutKind};
use herdr_tilish::state::{
    load_state, now_unix_ms, save_state, state_dir, PluginState, StateLock,
};
use serde_json::{json, Value};
use std::env;
use std::path::Path;
use std::process::ExitCode;

const FOCUS_SUPPRESS_MS: u64 = 150;

fn focus_if_needed(
    client: &HerdrClient,
    target_focus: Option<&str>,
    current_focus: Option<&str>,
) {
    if let Some(target) = target_focus {
        if current_focus != Some(target) {
            let _ = client.call("pane.focus", json!({ "pane_id": target }));
        }
    }
}

fn apply_layout_to_tab(
    client: &HerdrClient,
    tab_id: &str,
    layout_kind: LayoutKind,
    main_ratio: f64,
    skip_commands: &[String],
    restore_focus_from: Option<&[String]>,
) -> Result<bool, String> {
    let exported_resp = client.call("layout.export", json!({ "tab_id": tab_id }))?;
    let exported = exported_resp.get("layout").unwrap_or(&exported_resp);
    let root = exported.get("root").ok_or("missing layout root")?;
    let pane_ids = extract_pane_ids(root);
    let exported_focused_pane_id = exported
        .get("focused_pane_id")
        .and_then(Value::as_str)
        .map(str::to_string);
    let target_focus = restore_focus_from
        .and_then(|hist| {
            hist.iter()
                .rev()
                .find(|id| pane_ids.iter().any(|p| p == *id))
                .cloned()
        })
        .or_else(|| exported_focused_pane_id.clone());

    if exported.get("zoomed").and_then(Value::as_bool) == Some(true) || pane_ids.len() <= 1 {
        focus_if_needed(
            client,
            target_focus.as_deref(),
            exported_focused_pane_id.as_deref(),
        );
        return Ok(false);
    }

    let workspace_id = exported
        .get("workspace_id")
        .and_then(Value::as_str)
        .ok_or("missing workspace_id")?;

    if !skip_commands.is_empty() {
        for pid in &pane_ids {
            if let Ok(pinfo_resp) = client.call("pane.process_info", json!({ "pane_id": pid })) {
                let pinfo = pinfo_resp.get("process_info").unwrap_or(&pinfo_resp);
                if should_skip_pane(pinfo, skip_commands) {
                    focus_if_needed(
                        client,
                        target_focus.as_deref(),
                        exported_focused_pane_id.as_deref(),
                    );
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

    if let Some(fpid) = target_focus {
        let _ = client.call("pane.focus", json!({ "pane_id": fpid }));
    }
    Ok(true)
}

#[allow(clippy::too_many_arguments)]
fn reshape_tab_suppressed(
    client: &HerdrClient,
    dir: &Path,
    state: &mut PluginState,
    tab_id: &str,
    layout_kind: LayoutKind,
    main_ratio: f64,
    skip_commands: &[String],
    restore_focus_from: Option<Vec<String>>,
) -> Result<bool, String> {
    state.suppress_focus_for(FOCUS_SUPPRESS_MS);
    save_state(dir, state)?;
    let reshaped = apply_layout_to_tab(
        client,
        tab_id,
        layout_kind,
        main_ratio,
        skip_commands,
        restore_focus_from.as_deref(),
    )?;
    if reshaped {
        state.suppress_focus_for(FOCUS_SUPPRESS_MS);
        save_state(dir, state)?;
    }
    Ok(reshaped)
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
        if let Some(ref pid) = pane_id {
            state.record_focus(&tab_id, pid);
        }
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
        if let Some(ref npid) = new_pane_id {
            state.record_focus(&tab_id, npid);
        }
        reshape_tab_suppressed(
            &client,
            &dir,
            &mut state,
            &tab_id,
            current_layout,
            cfg.main_ratio,
            &cfg.skip_commands,
            None,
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
        reshape_tab_suppressed(
            &client,
            &dir,
            &mut state,
            &tab_id,
            next_layout,
            cfg.main_ratio,
            &cfg.skip_commands,
            None,
        )?;
        return Ok(());
    }

    if let Ok(kind) = action.parse::<LayoutKind>() {
        state.tabs.insert(tab_id.clone(), kind.as_str().to_string());
        reshape_tab_suppressed(
            &client,
            &dir,
            &mut state,
            &tab_id,
            kind,
            cfg.main_ratio,
            &cfg.skip_commands,
            None,
        )?;
        return Ok(());
    }

    if action == "refresh" {
        reshape_tab_suppressed(
            &client,
            &dir,
            &mut state,
            &tab_id,
            current_layout,
            cfg.main_ratio,
            &cfg.skip_commands,
            None,
        )?;
        return Ok(());
    }

    if action == "swap-prev" || action == "swap-next" {
        let exported_resp = client.call("layout.export", json!({ "tab_id": tab_id }))?;
        let exported = exported_resp.get("layout").unwrap_or(&exported_resp);
        let root = exported.get("root").ok_or("missing layout root")?;
        let pane_ids = extract_pane_ids(root);
        if pane_ids.len() <= 1 {
            return Ok(());
        }
        let active = pane_id
            .or_else(|| {
                exported
                    .get("focused_pane_id")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_else(|| pane_ids[0].clone());
        let idx = pane_ids.iter().position(|p| p == &active).unwrap_or(0);
        let target_idx = if action == "swap-prev" {
            (idx + pane_ids.len() - 1) % pane_ids.len()
        } else {
            (idx + 1) % pane_ids.len()
        };
        client.call(
            "pane.swap",
            json!({
                "source_pane_id": pane_ids[idx],
                "target_pane_id": pane_ids[target_idx],
            }),
        )?;
        return Ok(());
    }

    Err(format!("unknown action: {action}"))
}

fn resolve_event_context() -> (Option<String>, Option<String>, Option<String>) {
    let mut event_name = env::var("HERDR_PLUGIN_EVENT")
        .ok()
        .filter(|s| !s.is_empty());
    let mut tab_id = env::var("HERDR_TAB_ID").ok().filter(|s| !s.is_empty());
    let mut pane_id = env::var("HERDR_PANE_ID").ok().filter(|s| !s.is_empty());
    if let Ok(raw) = env::var("HERDR_PLUGIN_EVENT_JSON") {
        if let Ok(ev) = serde_json::from_str::<Value>(&raw) {
            if event_name.is_none() {
                event_name = ev
                    .get("event")
                    .or_else(|| ev.get("type"))
                    .and_then(Value::as_str)
                    .map(str::to_string);
            }
            if tab_id.is_none() {
                tab_id = ev
                    .get("tab_id")
                    .or_else(|| ev.get("pane").and_then(|p| p.get("tab_id")))
                    .and_then(Value::as_str)
                    .map(str::to_string);
            }
            if pane_id.is_none() {
                pane_id = ev
                    .get("pane_id")
                    .or_else(|| ev.get("pane").and_then(|p| p.get("pane_id")))
                    .and_then(Value::as_str)
                    .map(str::to_string);
            }
        }
    }
    (event_name, tab_id, pane_id)
}

fn handle_event() -> Result<(), String> {
    let cfg = load_config();
    let dir = state_dir();
    let (event_name, tab_id, pane_id) = resolve_event_context();
    let Some(tab_id) = tab_id else {
        return Ok(());
    };

    let _lock = StateLock::acquire(&dir)?;
    let mut state = load_state(&dir);

    if event_name.as_deref() == Some("pane.focused") {
        if state.is_focus_suppressed(now_unix_ms()) {
            return Ok(());
        }
        if let Some(pid) = pane_id {
            if state.record_focus(&tab_id, &pid) {
                save_state(&dir, &state)?;
            }
        }
        return Ok(());
    }

    let is_close_event = matches!(event_name.as_deref(), Some("pane.closed" | "pane.exited"));
    let mut restore_focus = false;
    if is_close_event {
        restore_focus = pane_id.as_deref().is_some_and(|pid| {
            state
                .focus_history
                .get(&tab_id)
                .and_then(|h| h.last())
                .map(String::as_str)
                == Some(pid)
        });
        if let Some(ref pid) = pane_id {
            if state.remove_pane_from_history(&tab_id, pid) {
                save_state(&dir, &state)?;
            }
        }
    }

    let client = HerdrClient::from_env()?;
    let restore_from = restore_focus
        .then(|| state.focus_history.get(&tab_id).cloned())
        .flatten();

    if !state.auto_tile.unwrap_or(cfg.auto_tile) {
        if let Some(hist) = restore_from {
            if let Ok(exported_resp) = client.call("layout.export", json!({ "tab_id": tab_id })) {
                let exported = exported_resp.get("layout").unwrap_or(&exported_resp);
                if let Some(root) = exported.get("root") {
                    let pane_ids = extract_pane_ids(root);
                    let current_focus = exported.get("focused_pane_id").and_then(Value::as_str);
                    let target = hist
                        .iter()
                        .rev()
                        .find(|id| pane_ids.iter().any(|p| p == *id))
                        .map(String::as_str);
                    focus_if_needed(&client, target, current_focus);
                }
            }
        }
        return Ok(());
    }

    let layout_kind = state
        .tabs
        .get(&tab_id)
        .and_then(|s| s.parse::<LayoutKind>().ok())
        .unwrap_or(cfg.default_layout);
    // Ignore errors when the tab closed with its last pane.
    let _ = reshape_tab_suppressed(
        &client,
        &dir,
        &mut state,
        &tab_id,
        layout_kind,
        cfg.main_ratio,
        &cfg.skip_commands,
        restore_from,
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
