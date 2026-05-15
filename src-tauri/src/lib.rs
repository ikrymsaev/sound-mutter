//! Volume Toggle — Tauri 2: трей, хоткей, громкость per-app (Windows).

mod config;

#[cfg(windows)]
mod audio;
#[cfg(not(windows))]
#[path = "audio_stub.rs"]
mod audio;

#[cfg(windows)]
mod keyboard_hook;

use config::AppConfig;
use serde::Serialize;
use std::collections::HashMap;
use std::io;
use std::sync::Mutex;
use tauri::menu::{Menu, MenuEvent, MenuItem};
use tauri::tray::{MouseButton, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

/// Снимок UI: выбранные процессы и уровни (обновляется с фронта для хоткея).
#[derive(Debug, Clone, Default)]
pub struct RuntimeSnapshot {
    pub selected: Vec<String>,
    pub level_a: f32,
    pub level_b: f32,
}

/// Состояние переключения A/B и запомненные громкости по PID.
#[derive(Debug, Default)]
pub struct AppMuteState {
    pub quiet: Mutex<bool>,
    pub saved_volumes: Mutex<HashMap<u32, f32>>,
    pub runtime: Mutex<RuntimeSnapshot>,
}

#[derive(Debug, Serialize)]
pub struct SessionDto {
    pub name: String,
    pub pid: u32,
    pub volume: f32,
}

#[tauri::command]
fn get_sessions() -> Result<Vec<SessionDto>, String> {
    audio::get_sessions().map(|v| {
        v.into_iter()
            .map(|(name, pid, volume)| SessionDto {
                name,
                pid,
                volume,
            })
            .collect()
    })
}

#[tauri::command]
fn set_volume(process_name: String, vol: f32) -> Result<(), String> {
    audio::set_volume(&process_name, vol)
}

/// Синхронизация выбора и слайдеров (нужно, чтобы хоткей знал актуальные A/B и список).
#[tauri::command]
fn sync_runtime_state(
    state: State<'_, AppMuteState>,
    selected: Vec<String>,
    level_a: f32,
    level_b: f32,
) -> Result<(), String> {
    let mut rt = state.runtime.lock().map_err(|e| e.to_string())?;
    rt.selected = selected;
    rt.level_a = level_a.clamp(0.0, 1.0);
    rt.level_b = level_b.clamp(0.0, 1.0);
    Ok(())
}

pub(crate) fn toggle_inner(state: &AppMuteState) -> Result<(), String> {
    let rt = state.runtime.lock().map_err(|e| e.to_string())?;
    let selected = rt.selected.clone();
    let level_a = rt.level_a;
    let level_b = rt.level_b;
    drop(rt);

    if selected.is_empty() {
        return Ok(());
    }

    let mut quiet = state.quiet.lock().map_err(|e| e.to_string())?;
    let mut saved = state.saved_volumes.lock().map_err(|e| e.to_string())?;

    if !*quiet {
        let vols = audio::volumes_for_selected(&selected)?;
        let pids: Vec<u32> = vols.keys().copied().collect();
        *saved = vols;
        audio::set_volume_for_pids(&pids, level_b)?;
        *quiet = true;
    } else {
        *quiet = false;
        let saved_copy = std::mem::take(&mut *saved);
        let sessions = audio::get_sessions()?;
        for (name, pid, _) in sessions {
            if !selected
                .iter()
                .any(|s| s.eq_ignore_ascii_case(name.as_str()))
            {
                continue;
            }
            let v = saved_copy.get(&pid).copied().unwrap_or(level_a);
            audio::set_volume_for_pid(pid, v)?;
        }
    }
    Ok(())
}

#[tauri::command]
fn toggle(state: State<'_, AppMuteState>) -> Result<(), String> {
    toggle_inner(&state)
}

#[tauri::command]
fn load_config() -> Result<AppConfig, String> {
    config::load_config().map_err(|e| e.to_string())
}

#[tauri::command]
fn save_config(cfg: AppConfig) -> Result<(), String> {
    config::save_config(&cfg).map_err(|e| e.to_string())
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[tauri::command]
fn register_hotkeys(
    app: AppHandle,
    volume_hotkey: String,
    permissive_hotkeys: bool,
) -> Result<(), String> {
    #[cfg(windows)]
    {
        if permissive_hotkeys {
            let gs = app.global_shortcut();
            let _ = gs.unregister_all();
            return keyboard_hook::install(app.clone(), &volume_hotkey);
        }
        keyboard_hook::uninstall();
    }

    #[cfg(not(windows))]
    let _ = permissive_hotkeys;

    let gs = app.global_shortcut();
    let _ = gs.unregister_all();

    let vol = volume_hotkey.trim();
    if !vol.is_empty() {
        gs.on_shortcut(vol, {
            move |app_h, _, event| {
                if event.state != ShortcutState::Pressed {
                    return;
                }
                let Some(st) = app_h.try_state::<AppMuteState>() else {
                    return;
                };
                if let Err(e) = toggle_inner(&*st) {
                    let _ = app_h.emit("toggle-error", e);
                }
            }
        })
        .map_err(|e| e.to_string())?;
    }

    Ok(())
}

#[cfg(any(target_os = "android", target_os = "ios"))]
#[tauri::command]
fn register_hotkeys(
    _app: AppHandle,
    _volume_hotkey: String,
    _permissive_hotkeys: bool,
) -> Result<(), String> {
    Err("global shortcut не поддерживается".into())
}

fn show_main_window(app: &AppHandle) -> tauri::Result<()> {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        w.show()?;
        w.set_focus()?;
    }
    Ok(())
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let settings = MenuItem::with_id(app, "settings", "Настройки", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Выход", true, None::<&str>)?;
    let menu = Menu::new(app)?;
    menu.append(&settings)?;
    menu.append(&quit)?;

    let Some(icon) = app.default_window_icon() else {
        return Err(tauri::Error::InvalidIcon(io::Error::new(
            io::ErrorKind::NotFound,
            "нет default_window_icon",
        )));
    };

    let app_h = app.clone();
    TrayIconBuilder::new()
        .icon(icon.clone())
        .menu(&menu)
        .tooltip("Volume Toggle")
        // Чтобы клик по трею не мешал двойному клику и открытию окна.
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event: MenuEvent| {
            match event.id.as_ref() {
                "settings" => {
                    let _ = show_main_window(app);
                }
                "quit" => {
                    app.exit(0);
                }
                _ => {}
            }
        })
        .on_tray_icon_event(move |_tray, event| {
            if let TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } = event
            {
                let _ = show_main_window(&app_h);
            }
        })
        .build(app)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let mut builder = tauri::Builder::default();

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        builder = builder.plugin(tauri_plugin_global_shortcut::Builder::new().build());
    }

    builder
        .manage(AppMuteState::default())
        .setup(|app| {
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            {
                setup_tray(app.handle())?;
                if let Some(win) = app.get_webview_window("main") {
                    let win_clone = win.clone();
                    win.on_window_event(move |event| {
                        if let WindowEvent::Resized(_) = event {
                            if win_clone.is_minimized().unwrap_or(false) {
                                let _ = win_clone.hide();
                            }
                        }
                    });
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_sessions,
            set_volume,
            sync_runtime_state,
            toggle,
            load_config,
            save_config,
            register_hotkeys,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
