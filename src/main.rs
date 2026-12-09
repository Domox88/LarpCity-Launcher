#![windows_subsystem = "windows"]

mod builder;
mod config;
mod github;
mod hardware;
mod installer;
mod runner;

use builder::{build_from_source, check_build_tools};
use config::{
    apply_first_run_hardware_defaults, apply_profile_by_name, auto_find_game_dir,
    delete_profile_by_name, import_retroactive_playtime, inspect_build, load_config,
    read_graphics_settings, reset_untested_graphics, save_config, save_profile_snapshot,
    write_graphics_settings, LauncherConfig, SavedProfile,
};
use github::{check_launcher_update, check_updates, LauncherUpdateInfo, ReleaseInfo};
use hardware::detect_hardware;
use installer::{
    apply_nv_profile, cleanup_old_launcher_exe, install_dlss_or_fsr, install_mfg_unlocker,
    install_optiscaler, install_or_update_larp, install_streamline, remove_optiscaler,
    self_update_launcher,
};
use runner::{read_tail_log, GameRunner};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::thread;
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    window::{Icon, WindowBuilder},
};
use wry::{WebContext, WebViewBuilder};

const INDEX_HTML: &str = include_str!("../ui/index.html");
const STYLES_CSS: &str = include_str!("../ui/styles.css");
const APP_JS: &str = include_str!("../ui/app.js");
const HERO_BG_DATA_URI: &str = include_str!("../assets/hero_bg.b64");
const ICON_RGBA: &[u8] = include_bytes!("../assets/icon64.rgba");

#[derive(Debug)]
enum UserEvent {
    EvalJs(String),
    WindowCmd(String),
}

#[derive(Debug, Deserialize)]
struct IpcMessage {
    id: Option<u64>,
    cmd: String,
    #[serde(default)]
    args: Value,
}

fn send_event(proxy: &EventLoopProxy<UserEvent>, event_name: &str, payload: Value) {
    let msg = json!({ "event": event_name, "data": payload });
    if let Ok(s) = serde_json::to_string(&msg) {
        let js = format!("window.__larpEvent && window.__larpEvent({s});");
        let _ = proxy.send_event(UserEvent::EvalJs(js));
    }
}

fn send_response(proxy: &EventLoopProxy<UserEvent>, id: Option<u64>, ok: bool, payload: Value) {
    if let Some(req_id) = id {
        let msg = json!({ "id": req_id, "ok": ok, "data": payload });
        if let Ok(s) = serde_json::to_string(&msg) {
            let js = format!("window.__larpResponse && window.__larpResponse({s});");
            let _ = proxy.send_event(UserEvent::EvalJs(js));
        }
    }
}

fn main() -> wry::Result<()> {
    cleanup_old_launcher_exe();
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let win_icon = Icon::from_rgba(ICON_RGBA.to_vec(), 64, 64).ok();

    let window = WindowBuilder::new()
        .with_title("LarpCity Launcher")
        .with_window_icon(win_icon)
        .with_decorations(false)
        .with_inner_size(LogicalSize::new(1220.0, 800.0))
        .with_min_inner_size(LogicalSize::new(980.0, 660.0))
        .build(&event_loop)
        .expect("Failed to create window");

    let state_cfg = Arc::new(Mutex::new(load_config()));
    let state_releases: Arc<Mutex<Vec<ReleaseInfo>>> = Arc::new(Mutex::new(Vec::new()));
    let state_launcher_upd: Arc<Mutex<Option<LauncherUpdateInfo>>> = Arc::new(Mutex::new(None));
    let state_detected_track: Arc<Mutex<String>> = Arc::new(Mutex::new("nvidia".into()));
    let game_runner = GameRunner::default();

    let styles_with_bg = STYLES_CSS.replace("/*__HERO_BG__*/", HERO_BG_DATA_URI);
    let full_html = INDEX_HTML
        .replace("/*__STYLES__*/", &styles_with_bg)
        .replace("/*__APP_JS__*/", APP_JS);

    let ipc_proxy = proxy.clone();
    let ipc_cfg = state_cfg.clone();
    let ipc_releases = state_releases.clone();
    let ipc_lupd = state_launcher_upd.clone();
    let ipc_track = state_detected_track.clone();
    let ipc_runner = game_runner.clone();

    let wv_data_dir = {
        let mut portable_dir = None;
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                if dir.join("portable.txt").exists() || dir.join("config.json").exists() {
                    portable_dir = Some(dir.join("WebView2"));
                }
            }
        }
        portable_dir.unwrap_or_else(|| {
            dirs::data_local_dir()
                .unwrap_or_else(std::env::temp_dir)
                .join("LarpCityLauncher")
                .join("WebView2")
        })
    };
    let _ = std::fs::create_dir_all(&wv_data_dir);
    let mut web_context = WebContext::new(Some(wv_data_dir));

    let webview = WebViewBuilder::with_web_context(&mut web_context)
        .with_background_color((14, 14, 18, 255))
        .with_html(full_html)
        .with_ipc_handler(move |req| {
            let body = req.body();
            let parsed: IpcMessage = match serde_json::from_str(body) {
                Ok(m) => m,
                Err(_) => return,
            };
            let proxy = ipc_proxy.clone();
            let cfg_arc = ipc_cfg.clone();
            let rel_arc = ipc_releases.clone();
            let lupd_arc = ipc_lupd.clone();
            let track_arc = ipc_track.clone();
            let runner = ipc_runner.clone();

            if matches!(
                parsed.cmd.as_str(),
                "win_minimize" | "win_maximize" | "win_close" | "win_drag"
            ) {
                let _ = proxy.send_event(UserEvent::WindowCmd(parsed.cmd));
                return;
            }

            thread::spawn(move || {
                handle_command(parsed, &proxy, &cfg_arc, &rel_arc, &lupd_arc, &track_arc, &runner);
            });
        })
        .build(&window)?;

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(UserEvent::EvalJs(js)) => {
                let _ = webview.evaluate_script(&js);
            }
            Event::UserEvent(UserEvent::WindowCmd(cmd)) => match cmd.as_str() {
                "win_minimize" => window.set_minimized(true),
                "win_maximize" => window.set_maximized(!window.is_maximized()),
                "win_close" => *control_flow = ControlFlow::Exit,
                "win_drag" => {
                    let _ = window.drag_window();
                }
                _ => {}
            },
            _ => {}
        }
    });
}

fn resolve_track(cfg_track: &str, detected: &str) -> String {
    match cfg_track.to_lowercase().as_str() {
        "amd" => "amd".into(),
        "arc" | "intel" => "arc".into(),
        "nvidia" => "nvidia".into(),
        _ => match detected.to_lowercase().as_str() {
            "amd" => "amd".into(),
            "arc" | "intel" => "arc".into(),
            _ => "nvidia".into(),
        },
    }
}

fn handle_command(
    msg: IpcMessage,
    proxy: &EventLoopProxy<UserEvent>,
    cfg_arc: &Arc<Mutex<LauncherConfig>>,
    rel_arc: &Arc<Mutex<Vec<ReleaseInfo>>>,
    lupd_arc: &Arc<Mutex<Option<LauncherUpdateInfo>>>,
    track_arc: &Arc<Mutex<String>>,
    runner: &GameRunner,
) {
    let id = msg.id;
    match msg.cmd.as_str() {
        "init_state" => {
            let cfg = {
                let mut guard = cfg_arc.lock().unwrap();
                import_retroactive_playtime(&mut guard);
                guard.clone()
            };
            let status = inspect_build(&cfg);
            let gfx = read_graphics_settings(&cfg.larp_dir);
            let logs = read_tail_log(&cfg.larp_dir, 200);
            let running = runner.is_running();
            send_response(
                proxy,
                id,
                true,
                json!({
                    "launcher_version": format!("v{}", env!("CARGO_PKG_VERSION")),
                    "config": cfg,
                    "status": status,
                    "graphics": gfx,
                    "logs": logs,
                    "running": running,
                }),
            );
            // Detect hardware, build tools, and launcher updates async for instant startup
            let p2 = proxy.clone();
            let cfg_clone = cfg_arc.clone();
            let lupd_clone = lupd_arc.clone();
            let track_clone = track_arc.clone();
            let ldir = cfg.larp_dir.clone();
            thread::spawn(move || {
                let hw = detect_hardware(&ldir);
                *track_clone.lock().unwrap() = hw.recommended_track.clone();
                let tuned = {
                    let mut guard = cfg_clone.lock().unwrap();
                    let changed = apply_first_run_hardware_defaults(&mut guard, &hw);
                    if changed {
                        Some(guard.clone())
                    } else {
                        None
                    }
                };
                send_event(&p2, "hardware", serde_json::to_value(&hw).unwrap_or(Value::Null));
                if let Some(new_cfg) = tuned {
                    send_event(&p2, "config_autotuned", serde_json::to_value(new_cfg).unwrap_or(Value::Null));
                }
                let tools = check_build_tools();
                send_event(&p2, "build_tools", serde_json::to_value(tools).unwrap_or(Value::Null));
                if let Ok(lu) = check_launcher_update() {
                    *lupd_clone.lock().unwrap() = Some(lu.clone());
                    send_event(&p2, "launcher_update", serde_json::to_value(lu).unwrap_or(Value::Null));
                }
            });
        }
        "refresh_status" => {
            let cfg = cfg_arc.lock().unwrap().clone();
            let status = inspect_build(&cfg);
            let gfx = read_graphics_settings(&cfg.larp_dir);
            let hw = detect_hardware(&cfg.larp_dir);
            let tools = check_build_tools();
            send_response(
                proxy,
                id,
                true,
                json!({
                    "status": status,
                    "graphics": gfx,
                    "hardware": hw,
                    "build_tools": tools,
                    "running": runner.is_running()
                }),
            );
        }
        "check_build_tools" => {
            let tools = check_build_tools();
            send_response(
                proxy,
                id,
                true,
                serde_json::to_value(tools).unwrap_or(Value::Null),
            );
        }
        "save_config" => match serde_json::from_value::<LauncherConfig>(msg.args) {
            Ok(mut new_cfg) => {
                new_cfg.auto_tuned = true;
                {
                    let prev = cfg_arc.lock().unwrap();
                    new_cfg.total_playtime_secs =
                        new_cfg.total_playtime_secs.max(prev.total_playtime_secs);
                    if prev.last_session_secs > 0 && new_cfg.last_session_secs == 0 {
                        new_cfg.last_session_secs = prev.last_session_secs;
                    }
                    new_cfg.playtime_imported = new_cfg.playtime_imported || prev.playtime_imported;
                }
                match save_config(&new_cfg) {
                    Ok(()) => {
                        let status = inspect_build(&new_cfg);
                        let gfx = read_graphics_settings(&new_cfg.larp_dir);
                        *cfg_arc.lock().unwrap() = new_cfg.clone();
                        send_response(
                            proxy,
                            id,
                            true,
                            json!({ "config": new_cfg, "status": status, "graphics": gfx }),
                        );
                    }
                    Err(e) => send_response(proxy, id, false, json!(e)),
                }
            }
            Err(e) => send_response(proxy, id, false, json!(format!("Invalid config: {e}"))),
        },
        "save_graphics" => {
            let larp_dir = cfg_arc.lock().unwrap().larp_dir.clone();
            match serde_json::from_value::<BTreeMap<String, String>>(msg.args) {
                Ok(updates) => match write_graphics_settings(&larp_dir, &updates) {
                    Ok(()) => {
                        let gfx = read_graphics_settings(&larp_dir);
                        send_response(proxy, id, true, json!({ "graphics": gfx }));
                    }
                    Err(e) => send_response(proxy, id, false, json!(e)),
                },
                Err(e) => send_response(proxy, id, false, json!(e.to_string())),
            }
        }
        "reset_untested_graphics" => {
            let larp_dir = cfg_arc.lock().unwrap().larp_dir.clone();
            match reset_untested_graphics(&larp_dir) {
                Ok(n) => {
                    let gfx = read_graphics_settings(&larp_dir);
                    send_response(proxy, id, true, json!({ "reset_count": n, "graphics": gfx }));
                }
                Err(e) => send_response(proxy, id, false, json!(e)),
            }
        }
        "pick_folder" => {
            let title = msg
                .args
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("Select Folder");
            let start = msg.args.get("start").and_then(|v| v.as_str()).unwrap_or("");
            let mut dlg = rfd::FileDialog::new().set_title(title);
            if !start.is_empty() && std::path::Path::new(start).exists() {
                dlg = dlg.set_directory(start);
            }
            let picked = dlg.pick_folder().map(|p| p.to_string_lossy().to_string());
            send_response(proxy, id, true, json!({ "path": picked }));
        }
        "auto_find_game" => {
            let found = auto_find_game_dir();
            send_response(proxy, id, true, json!({ "path": found }));
        }
        "check_launcher_update" => match check_launcher_update() {
            Ok(lu) => {
                *lupd_arc.lock().unwrap() = Some(lu.clone());
                send_response(
                    proxy,
                    id,
                    true,
                    serde_json::to_value(lu).unwrap_or(Value::Null),
                );
            }
            Err(e) => send_response(proxy, id, false, json!(e)),
        },
        "self_update_launcher" => {
            let cached = lupd_arc.lock().unwrap().clone();
            let info = match cached {
                Some(i) if i.exe_url.is_some() => i,
                _ => match check_launcher_update() {
                    Ok(i) => {
                        *lupd_arc.lock().unwrap() = Some(i.clone());
                        i
                    }
                    Err(e) => {
                        send_response(proxy, id, false, json!(e));
                        return;
                    }
                },
            };
            let exe_url = match info.exe_url.as_deref() {
                Some(u) => u.to_string(),
                None => {
                    send_response(proxy, id, false, json!("Latest GitHub release has no .exe asset yet."));
                    return;
                }
            };
            let sha_url = info.sha256_url.clone();
            let ver = info.latest_version.clone();
            let p_prog = proxy.clone();
            let cb = move |pct: u8, text: &str| {
                send_event(
                    &p_prog,
                    "progress",
                    json!({ "task": "self_update", "percent": pct, "text": text }),
                );
            };
            match self_update_launcher(&exe_url, sha_url.as_deref(), &ver, &cb) {
                Ok(_) => {
                    send_response(proxy, id, true, json!({ "restarting": true }));
                    thread::sleep(std::time::Duration::from_millis(250));
                    let _ = proxy.send_event(UserEvent::WindowCmd("win_close".into()));
                }
                Err(e) => {
                    send_event(
                        proxy,
                        "progress",
                        json!({ "task": "self_update", "percent": 0, "text": "" }),
                    );
                    send_response(proxy, id, false, json!(e));
                }
            }
        }
        "check_updates" => {
            let (channel, cfg_track) = {
                let c = cfg_arc.lock().unwrap();
                let ch = msg
                    .args
                    .get("channel")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| c.release_channel.clone());
                let tr = msg
                    .args
                    .get("gpu_track")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| c.gpu_track.clone());
                (ch, tr)
            };
            let detected = track_arc.lock().unwrap().clone();
            let resolved_track = resolve_track(&cfg_track, &detected);
            let status = inspect_build(&cfg_arc.lock().unwrap());
            match check_updates(&channel, &resolved_track, &status.installed_version) {
                Ok(res) => {
                    *rel_arc.lock().unwrap() = res.all_releases.clone();
                    send_response(
                        proxy,
                        id,
                        true,
                        serde_json::to_value(res).unwrap_or(Value::Null),
                    );
                }
                Err(e) => send_response(proxy, id, false, json!(e)),
            }
        }
        "install_update" => {
            let tag = msg
                .args
                .get("tag")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let (larp_dir, channel, cfg_track) = {
                let c = cfg_arc.lock().unwrap();
                (c.larp_dir.clone(), c.release_channel.clone(), c.gpu_track.clone())
            };
            let detected = track_arc.lock().unwrap().clone();
            let resolved_track = resolve_track(&cfg_track, &detected);
            // Fetch releases on demand if not loaded yet (supports 1-click Install immediately on startup!)
            let mut target_rel = {
                let list = rel_arc.lock().unwrap();
                if tag.is_empty() {
                    list.first().cloned()
                } else {
                    list.iter().find(|r| r.tag == tag).cloned()
                }
            };
            if target_rel.is_none() {
                if let Ok(res) = check_updates(&channel, &resolved_track, "Unknown") {
                    *rel_arc.lock().unwrap() = res.all_releases.clone();
                    target_rel = if tag.is_empty() {
                        res.latest_release
                    } else {
                        res.all_releases.into_iter().find(|r| r.tag == tag)
                    };
                }
            }
            let rel = match target_rel {
                Some(r) => r,
                None => {
                    send_response(
                        proxy,
                        id,
                        false,
                        json!("Could not fetch release metadata from GitHub. Check your internet connection."),
                    );
                    return;
                }
            };
            let p_clone = proxy.clone();
            let cb = move |pct: u8, text: &str| {
                send_event(
                    &p_clone,
                    "progress",
                    json!({ "task": "update", "percent": pct, "text": text }),
                );
            };
            match install_or_update_larp(&larp_dir, &rel, &cb) {
                Ok(summary) => {
                    let cfg = cfg_arc.lock().unwrap().clone();
                    let _ = save_config(&cfg);
                    let status = inspect_build(&cfg);
                    let hw = detect_hardware(&cfg.larp_dir);
                    send_event(proxy, "hardware", serde_json::to_value(&hw).unwrap_or(Value::Null));
                    send_event(proxy, "log", json!(format!("[Updater] {summary}")));
                    send_response(
                        proxy,
                        id,
                        true,
                        json!({ "message": summary, "status": status }),
                    );
                }
                Err(e) => {
                    send_event(
                        proxy,
                        "progress",
                        json!({ "task": "update", "percent": 0, "text": "" }),
                    );
                    send_response(proxy, id, false, json!(e));
                }
            }
        }
        "build_from_source" => {
            let mode = msg
                .args
                .get("mode")
                .and_then(|v| v.as_str())
                .unwrap_or("main")
                .to_string();
            let target_ref = msg
                .args
                .get("target_ref")
                .and_then(|v| v.as_str())
                .unwrap_or("main")
                .to_string();
            let bootstrap_runtime = msg
                .args
                .get("bootstrap_runtime")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            let larp_dir = cfg_arc.lock().unwrap().larp_dir.clone();

            let p_prog = proxy.clone();
            let cb = move |pct: u8, text: &str| {
                send_event(
                    &p_prog,
                    "progress",
                    json!({ "task": "build", "percent": pct, "text": text }),
                );
            };
            let p_log = proxy.clone();
            match build_from_source(
                &larp_dir,
                &mode,
                &target_ref,
                bootstrap_runtime,
                &cb,
                move |line| {
                    send_event(&p_log, "log", json!(line));
                },
            ) {
                Ok(summary) => {
                    let cfg = cfg_arc.lock().unwrap().clone();
                    let _ = save_config(&cfg);
                    let status = inspect_build(&cfg);
                    let tools = check_build_tools();
                    send_event(proxy, "build_tools", serde_json::to_value(tools).unwrap_or(Value::Null));
                    send_event(proxy, "log", json!(format!("[Build] {summary}")));
                    send_response(
                        proxy,
                        id,
                        true,
                        json!({ "message": summary, "status": status }),
                    );
                }
                Err(e) => {
                    send_event(
                        proxy,
                        "progress",
                        json!({ "task": "build", "percent": 0, "text": "" }),
                    );
                    send_event(proxy, "log", json!(format!("[Build] ERROR: {e}")));
                    send_response(proxy, id, false, json!(e));
                }
            }
        }
        "install_component" => {
            let kind = msg.args.get("kind").and_then(|v| v.as_str()).unwrap_or("");
            let larp_dir = cfg_arc.lock().unwrap().larp_dir.clone();
            let p_clone = proxy.clone();
            let task_name = kind.to_string();
            let cb = move |pct: u8, text: &str| {
                send_event(
                    &p_clone,
                    "progress",
                    json!({ "task": task_name, "percent": pct, "text": text }),
                );
            };
            let result = match kind {
                "dlss" => install_dlss_or_fsr(&larp_dir, "dlss", &cb),
                "fsr" => install_dlss_or_fsr(&larp_dir, "fsr", &cb),
                "dlss_fsr" => install_dlss_or_fsr(&larp_dir, "both", &cb),
                "streamline" => install_streamline(&larp_dir, &cb),
                "mfg" => install_mfg_unlocker(&larp_dir, &cb),
                "optiscaler" => install_optiscaler(&larp_dir, &cb),
                _ => Err(format!("Unknown component: {kind}")),
            };
            match result {
                Ok(summary) => {
                    // Auto-enable matching launch flags when installing MFG Unlocker or OptiScaler
                    let cfg = {
                        let mut guard = cfg_arc.lock().unwrap();
                        if kind == "mfg" {
                            guard.env_flags.insert("LARP_MFG_UNLOCKER".into(), "1".into());
                            let _ = save_config(&guard);
                        } else if kind == "optiscaler" {
                            guard.env_flags.insert("LARP_FG_BACKEND".into(), "streamline".into());
                            let _ = save_config(&guard);
                        }
                        guard.clone()
                    };
                    let status = inspect_build(&cfg);
                    send_event(proxy, "log", json!(format!("[Installer] {summary}")));
                    send_response(
                        proxy,
                        id,
                        true,
                        json!({ "message": summary, "status": status, "config": cfg }),
                    );
                }
                Err(e) => {
                    send_event(
                        proxy,
                        "progress",
                        json!({ "task": kind, "percent": 0, "text": "" }),
                    );
                    send_response(proxy, id, false, json!(e));
                }
            }
        }
        "remove_component" => {
            let kind = msg.args.get("kind").and_then(|v| v.as_str()).unwrap_or("");
            let larp_dir = cfg_arc.lock().unwrap().larp_dir.clone();
            let result = match kind {
                "optiscaler" => remove_optiscaler(&larp_dir),
                _ => Err(format!("Cannot remove component: {kind}")),
            };
            match result {
                Ok(summary) => {
                    let cfg = {
                        let mut guard = cfg_arc.lock().unwrap();
                        if kind == "optiscaler"
                            && guard
                                .env_flags
                                .get("LARP_FG_BACKEND")
                                .map(|v| v == "streamline")
                                .unwrap_or(false)
                        {
                            guard.env_flags.insert("LARP_FG_BACKEND".into(), "auto".into());
                            let _ = save_config(&guard);
                        }
                        guard.clone()
                    };
                    let status = inspect_build(&cfg);
                    send_event(proxy, "log", json!(format!("[Installer] {summary}")));
                    send_response(
                        proxy,
                        id,
                        true,
                        json!({ "message": summary, "status": status, "config": cfg }),
                    );
                }
                Err(e) => send_response(proxy, id, false, json!(e)),
            }
        }
        "apply_nv_profile" => {
            let mb = msg.args.get("mb").and_then(|v| v.as_u64()).unwrap_or(1024) as u32;
            let larp_dir = cfg_arc.lock().unwrap().larp_dir.clone();
            match apply_nv_profile(&larp_dir, mb) {
                Ok(summary) => {
                    let hw = detect_hardware(&larp_dir);
                    send_event(
                        proxy,
                        "hardware",
                        serde_json::to_value(&hw).unwrap_or(Value::Null),
                    );
                    send_event(proxy, "log", json!(format!("[NV Profile] {summary}")));
                    send_response(
                        proxy,
                        id,
                        true,
                        json!({ "message": summary, "hardware": hw }),
                    );
                }
                Err(e) => send_response(proxy, id, false, json!(e)),
            }
        }
        "launch_game" => {
            let cfg = cfg_arc.lock().unwrap().clone();
            let _ = save_config(&cfg);
            let p_log = proxy.clone();
            let p_tick = proxy.clone();
            let p_exit = proxy.clone();
            let cfg_tick = cfg_arc.clone();
            let cfg_exit = cfg_arc.clone();
            send_event(
                proxy,
                "log",
                json!(format!(
                    "[Launcher] Starting LarpCity ({}, {} FPS, stream_budget={})...",
                    cfg.console_profile, cfg.frame_rate, cfg.stream_budget
                )),
            );
            match runner.launch(
                &cfg,
                move |line| {
                    send_event(&p_log, "log", json!(line));
                },
                move |delta_secs, session_secs| {
                    let (total, last) = {
                        let mut guard = cfg_tick.lock().unwrap();
                        guard.total_playtime_secs += delta_secs;
                        guard.last_session_secs = session_secs;
                        let _ = save_config(&guard);
                        (guard.total_playtime_secs, guard.last_session_secs)
                    };
                    send_event(
                        &p_tick,
                        "playtime_tick",
                        json!({
                            "total_playtime_secs": total,
                            "last_session_secs": last,
                            "live_session_secs": session_secs
                        }),
                    );
                },
                move |code, delta_secs, session_secs| {
                    let updated_cfg = {
                        let mut guard = cfg_exit.lock().unwrap();
                        guard.total_playtime_secs += delta_secs;
                        if session_secs > 0 {
                            guard.last_session_secs = session_secs;
                        }
                        let _ = save_config(&guard);
                        guard.clone()
                    };
                    let status = inspect_build(&updated_cfg);
                    let gfx = read_graphics_settings(&updated_cfg.larp_dir);
                    send_event(
                        &p_exit,
                        "log",
                        json!(format!("[Launcher] Process exited with code {code}")),
                    );
                    send_event(
                        &p_exit,
                        "game_exited",
                        json!({ "code": code, "status": status, "graphics": gfx, "config": updated_cfg }),
                    );
                },
            ) {
                Ok(()) => send_response(proxy, id, true, json!({ "running": true })),
                Err(e) => send_response(proxy, id, false, json!(e)),
            }
        }
        "stop_game" => match runner.stop() {
            Ok(()) => {
                send_event(
                    proxy,
                    "log",
                    json!("[Launcher] Game process terminated by user."),
                );
                send_response(proxy, id, true, json!({ "running": false }));
            }
            Err(e) => send_response(proxy, id, false, json!(e)),
        },
        "open_path" => {
            let target = msg.args.get("path").and_then(|v| v.as_str()).unwrap_or("");
            if !target.is_empty() {
                let _ = open::that(target);
            }
            send_response(proxy, id, true, json!({}));
        }
        "read_graphics" => {
            let larp_dir = cfg_arc.lock().unwrap().larp_dir.clone();
            let gfx = read_graphics_settings(&larp_dir);
            send_response(proxy, id, true, json!({ "graphics": gfx }));
        }
        "read_log" => {
            let larp_dir = cfg_arc.lock().unwrap().larp_dir.clone();
            let logs = read_tail_log(&larp_dir, 400);
            send_response(proxy, id, true, json!({ "logs": logs }));
        }
        "save_profile" => {
            let name = msg.args.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let mut guard = cfg_arc.lock().unwrap();
            match save_profile_snapshot(&mut guard, name) {
                Ok(prof) => {
                    let cfg = guard.clone();
                    drop(guard);
                    let status = inspect_build(&cfg);
                    let gfx = read_graphics_settings(&cfg.larp_dir);
                    send_response(
                        proxy,
                        id,
                        true,
                        json!({
                            "message": format!("Saved profile '{}'", prof.name),
                            "config": cfg,
                            "status": status,
                            "graphics": gfx
                        }),
                    );
                }
                Err(e) => send_response(proxy, id, false, json!(e)),
            }
        }
        "apply_profile" => {
            let name = msg.args.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let mut guard = cfg_arc.lock().unwrap();
            match apply_profile_by_name(&mut guard, name) {
                Ok(()) => {
                    let cfg = guard.clone();
                    drop(guard);
                    let status = inspect_build(&cfg);
                    let gfx = read_graphics_settings(&cfg.larp_dir);
                    send_response(
                        proxy,
                        id,
                        true,
                        json!({
                            "message": format!("Switched to profile '{}'", cfg.active_profile),
                            "config": cfg,
                            "status": status,
                            "graphics": gfx
                        }),
                    );
                }
                Err(e) => send_response(proxy, id, false, json!(e)),
            }
        }
        "delete_profile" => {
            let name = msg.args.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let mut guard = cfg_arc.lock().unwrap();
            match delete_profile_by_name(&mut guard, name) {
                Ok(()) => {
                    let cfg = guard.clone();
                    drop(guard);
                    send_response(
                        proxy,
                        id,
                        true,
                        json!({
                            "message": format!("Deleted profile '{}'", name),
                            "config": cfg
                        }),
                    );
                }
                Err(e) => send_response(proxy, id, false, json!(e)),
            }
        }
        "export_profile" => {
            let name = msg.args.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let prof_opt = {
                let guard = cfg_arc.lock().unwrap();
                guard
                    .profiles
                    .iter()
                    .find(|p| p.name.eq_ignore_ascii_case(name))
                    .cloned()
            };
            let prof = match prof_opt {
                Some(p) => p,
                None => {
                    send_response(proxy, id, false, json!("Select a saved profile to export first."));
                    return;
                }
            };
            let safe_name: String = prof
                .name
                .chars()
                .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
                .collect();
            let picked = rfd::FileDialog::new()
                .set_title("Export Profile JSON")
                .add_filter("JSON Profile", &["json"])
                .set_file_name(format!("{safe_name}.json"))
                .save_file();
            match picked {
                Some(path) => match serde_json::to_string_pretty(&prof) {
                    Ok(txt) => match std::fs::write(&path, txt) {
                        Ok(()) => send_response(
                            proxy,
                            id,
                            true,
                            json!({ "message": format!("Exported '{}' to {}", prof.name, path.display()) }),
                        ),
                        Err(e) => send_response(proxy, id, false, json!(format!("Write error: {e}"))),
                    },
                    Err(e) => send_response(proxy, id, false, json!(e.to_string())),
                },
                None => send_response(proxy, id, true, json!({ "cancelled": true })),
            }
        }
        "import_profile" => {
            let picked = rfd::FileDialog::new()
                .set_title("Import Profile JSON")
                .add_filter("JSON Profile", &["json"])
                .pick_file();
            match picked {
                Some(path) => match std::fs::read_to_string(&path) {
                    Ok(raw) => match serde_json::from_str::<SavedProfile>(&raw) {
                        Ok(mut prof) => {
                            if prof.name.trim().is_empty() {
                                prof.name = "Imported".into();
                            }
                            let mut guard = cfg_arc.lock().unwrap();
                            if let Some(ex) = guard
                                .profiles
                                .iter_mut()
                                .find(|p| p.name.eq_ignore_ascii_case(&prof.name))
                            {
                                *ex = prof.clone();
                            } else {
                                guard.profiles.push(prof.clone());
                            }
                            let _ = save_config(&guard);
                            let cfg = guard.clone();
                            drop(guard);
                            send_response(
                                proxy,
                                id,
                                true,
                                json!({
                                    "message": format!("Imported profile '{}'", prof.name),
                                    "config": cfg
                                }),
                            );
                        }
                        Err(e) => send_response(proxy, id, false, json!(format!("Invalid profile JSON: {e}"))),
                    },
                    Err(e) => send_response(proxy, id, false, json!(format!("Cannot read file: {e}"))),
                },
                None => send_response(proxy, id, true, json!({ "cancelled": true })),
            }
        }
        _ => send_response(proxy, id, false, json!(format!("Unknown command: {}", msg.cmd))),
    }
}
