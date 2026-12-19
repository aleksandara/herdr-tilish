#![forbid(unsafe_code)]

use herdr_tilish::client::HerdrClient;
use herdr_tilish::config::{load_config, should_skip_pane};
use herdr_tilish::layout::{
    build_layout_tree, extract_pane_ids, layout_matches, plan_splits, LayoutKind, SplitOp,
};
use herdr_tilish::state::{load_state, now_unix_ms, save_state, state_dir, PluginState, StateLock};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::env;
use std::path::Path;
use std::process::ExitCode;

const FOCUS_SUPPRESS_MS: u64 = 150;
const STAGING_TAB_LABEL: &str = "_tilish_staging";

fn focus_if_needed(client: &HerdrClient, target_focus: Option<&str>, current_focus: Option<&str>) {
    if let Some(target) = target_focus {
        if current_focus != Some(target) {
            let _ = client.call("pane.focus", json!({ "pane_id": target }));
        }
    }
}

fn move_pane_to_tab(client: &HerdrClient, pane_id: &str, tab_id: &str) -> Result<Value, String> {
    client.call(
        "pane.move",
        json!({
            "pane_id": pane_id,
            "destination": {
                "type": "tab",
                "tab_id": tab_id,
                "split": "right",
                "ratio": 0.5,
            },
            "focus": false,
        }),
    )
}

fn cleanup_staging_tab(
    client: &HerdrClient,
    dir: &Path,
    state: &mut PluginState,
    original_tab_id: &str,
    staging_tab_id: &str,
    fallback_panes: &[String],
    already_moved_back: &HashSet<String>,
) {
    let mut to_restore: Vec<String> = Vec::new();
    let mut staging_exists = false;
    if let Ok(resp) = client.call("layout.export", json!({ "tab_id": staging_tab_id })) {
        staging_exists = true;
        let exported = resp.get("layout").unwrap_or(&resp);
        if let Some(root) = exported.get("root") {
            for pid in extract_pane_ids(root) {
                if !already_moved_back.contains(&pid) && !to_restore.contains(&pid) {
                    to_restore.push(pid);
                }
            }
        }
    }
    for pid in fallback_panes {
        if !already_moved_back.contains(pid) && !to_restore.contains(pid) {
            to_restore.push(pid.clone());
        }
    }
    let mut all_restored = true;
    for pid in to_restore {
        if move_pane_to_tab(client, &pid, original_tab_id).is_err() {
            all_restored = false;
        }
    }
    // Only close the staging tab if every pane was moved back (or it is already gone).
    let safe_to_close = if all_restored {
        true
    } else if staging_exists {
        matches!(
            client.call("layout.export", json!({ "tab_id": staging_tab_id })),
            Ok(resp) if resp
                .get("layout")
                .unwrap_or(&resp)
                .get("root")
                .is_none_or(|r| extract_pane_ids(r).is_empty())
        )
    } else {
        true
    };
    if safe_to_close {
        let _ = client.call("tab.close", json!({ "tab_id": staging_tab_id }));
        if state.staging_tabs.remove(staging_tab_id).is_some() {
            let _ = save_state(dir, state);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn execute_reshape_moves(
    client: &HerdrClient,
    dir: &Path,
    state: &mut PluginState,
    tab_id: &str,
    workspace_id: &str,
    pane_ids: &[String],
    ops: &[SplitOp],
    staging_tab_id: &mut Option<String>,
    staged_panes: &mut Vec<String>,
    moved_back: &mut HashSet<String>,
) -> Result<(), String> {
    let root_pane = &pane_ids[0];
    for pid in pane_ids.iter().filter(|p| *p != root_pane) {
        if let Some(ref st_id) = staging_tab_id {
            move_pane_to_tab(client, pid, st_id)?;
            staged_panes.push(pid.clone());
        } else {
            let res = client.call(
                "pane.move",
                json!({
                    "pane_id": pid,
                    "destination": {
                        "type": "new_tab",
                        "workspace_id": workspace_id,
                        "label": STAGING_TAB_LABEL,
                    },
                    "focus": false,
                }),
            )?;
            *staging_tab_id = res
                .get("move_result")
                .and_then(|mr| mr.get("pane"))
                .or_else(|| res.get("pane"))
                .and_then(|p| p.get("tab_id"))
                .and_then(Value::as_str)
                .map(str::to_string);
            staged_panes.push(pid.clone());
            if let Some(ref st_id) = staging_tab_id {
                state.staging_tabs.insert(st_id.clone(), tab_id.to_string());
                let _ = save_state(dir, state);
            } else {
                return Err("missing staging tab_id in pane.move response".to_string());
            }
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
        moved_back.insert(op.incoming.clone());
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn apply_layout_to_tab(
    client: &HerdrClient,
    dir: &Path,
    state: &mut PluginState,
    tab_id: &str,
    layout_kind: LayoutKind,
    main_ratio: f64,
    skip_commands: &[String],
    restore_focus_from: Option<&[String]>,
) -> Result<bool, String> {
    let mut reshaped_any = false;
    let mut initial_target_focus: Option<String> = None;
    for attempt in 0..2 {
        let exported_resp = client.call("layout.export", json!({ "tab_id": tab_id }))?;
        let exported = exported_resp.get("layout").unwrap_or(&exported_resp);
        if exported.get("label").and_then(Value::as_str) == Some(STAGING_TAB_LABEL) {
            return Ok(reshaped_any);
        }
        let root = exported.get("root").ok_or("missing layout root")?;
        let pane_ids = extract_pane_ids(root);
        let exported_focused_pane_id = exported
            .get("focused_pane_id")
            .and_then(Value::as_str)
            .map(str::to_string);
        let target_focus = initial_target_focus
            .clone()
            .filter(|id| pane_ids.iter().any(|p| p == id))
            .or_else(|| {
                restore_focus_from
                    .and_then(|hist| {
                        hist.iter()
                            .rev()
                            .find(|id| pane_ids.iter().any(|p| p == *id))
                            .cloned()
                    })
                    .or_else(|| exported_focused_pane_id.clone())
            });
        if initial_target_focus.is_none() {
            initial_target_focus = target_focus.clone();
        }

        if exported.get("zoomed").and_then(Value::as_bool) == Some(true) || pane_ids.len() <= 1 {
            focus_if_needed(
                client,
                target_focus.as_deref(),
                exported_focused_pane_id.as_deref(),
            );
            return Ok(reshaped_any);
        }

        let workspace_id = exported
            .get("workspace_id")
            .and_then(Value::as_str)
            .ok_or("missing workspace_id")?;

        if !skip_commands.is_empty() {
            for pid in &pane_ids {
                if let Ok(pinfo_resp) = client.call("pane.process_info", json!({ "pane_id": pid }))
                {
                    let pinfo = pinfo_resp.get("process_info").unwrap_or(&pinfo_resp);
                    if should_skip_pane(pinfo, skip_commands) {
                        focus_if_needed(
                            client,
                            target_focus.as_deref(),
                            exported_focused_pane_id.as_deref(),
                        );
                        return Ok(reshaped_any);
                    }
                }
            }
        }

        let desired =
            build_layout_tree(layout_kind, &pane_ids, main_ratio).map_err(str::to_string)?;
        if layout_matches(root, &desired) {
            focus_if_needed(
                client,
                target_focus.as_deref(),
                exported_focused_pane_id.as_deref(),
            );
            return Ok(reshaped_any);
        }

        let ops = plan_splits(&desired);
        let mut staging_tab_id: Option<String> = None;
        let mut staged_panes: Vec<String> = Vec::new();
        let mut moved_back: HashSet<String> = HashSet::new();

        // Only suppress pane.focused events once we know we are actually moving panes.
        state.suppress_focus_for(FOCUS_SUPPRESS_MS);
        let _ = save_state(dir, state);

        if let Err(err) = execute_reshape_moves(
            client,
            dir,
            state,
            tab_id,
            workspace_id,
            &pane_ids,
            &ops,
            &mut staging_tab_id,
            &mut staged_panes,
            &mut moved_back,
        ) {
            if let Some(ref st_id) = staging_tab_id {
                cleanup_staging_tab(
                    client,
                    dir,
                    state,
                    tab_id,
                    st_id,
                    &staged_panes,
                    &moved_back,
                );
            }
            return Err(err);
        }

        reshaped_any = true;
        let mut has_new_leftovers = false;
        let mut all_rescued = true;
        if let Some(ref st_id) = staging_tab_id {
            if let Ok(resp) = client.call("layout.export", json!({ "tab_id": st_id })) {
                let st_exported = resp.get("layout").unwrap_or(&resp);
                if let Some(st_root) = st_exported.get("root") {
                    let known: HashSet<&str> = pane_ids.iter().map(String::as_str).collect();
                    for pid in extract_pane_ids(st_root) {
                        if move_pane_to_tab(client, &pid, tab_id).is_err() {
                            all_rescued = false;
                        } else if !known.contains(pid.as_str()) {
                            has_new_leftovers = true;
                        }
                    }
                }
            }
            if all_rescued {
                let _ = client.call("tab.close", json!({ "tab_id": st_id }));
                if state.staging_tabs.remove(st_id).is_some() {
                    let _ = save_state(dir, state);
                }
            }
        }

        if has_new_leftovers && attempt == 0 {
            continue;
        }

        if let Some(fpid) = target_focus {
            let _ = client.call("pane.focus", json!({ "pane_id": fpid }));
        }
        return Ok(true);
    }

    Ok(reshaped_any)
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
    let reshaped = apply_layout_to_tab(
        client,
        dir,
        state,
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
        if state.is_focus_suppressed(now_unix_ms()) || state.staging_tabs.contains_key(&tab_id) {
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
    let target_tab_id = if let Some(original_tab_id) = state.staging_tabs.get(&tab_id).cloned() {
        if is_close_event {
            return Ok(());
        }
        let empty = HashSet::new();
        cleanup_staging_tab(
            &client,
            &dir,
            &mut state,
            &original_tab_id,
            &tab_id,
            &[],
            &empty,
        );
        original_tab_id
    } else {
        tab_id.clone()
    };
    let restore_from = restore_focus
        .then(|| state.focus_history.get(&target_tab_id).cloned())
        .flatten();

    if !state.auto_tile.unwrap_or(cfg.auto_tile) {
        if let Some(hist) = restore_from {
            if let Ok(exported_resp) =
                client.call("layout.export", json!({ "tab_id": target_tab_id }))
            {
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
        .get(&target_tab_id)
        .and_then(|s| s.parse::<LayoutKind>().ok())
        .unwrap_or(cfg.default_layout);
    // Ignore errors when the tab closed with its last pane.
    let _ = reshape_tab_suppressed(
        &client,
        &dir,
        &mut state,
        &target_tab_id,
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
