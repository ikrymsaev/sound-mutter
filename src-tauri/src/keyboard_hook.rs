//! Низкоуровневый хук клавиатуры (WH_KEYBOARD_LL): срабатывание при удержании прочих клавиш.

use std::collections::HashSet;
use std::str::FromStr;
use std::sync::{LazyLock, Mutex, RwLock};

use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use tauri::{AppHandle, Emitter, Manager};
use windows::Win32::Foundation::{HINSTANCE, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VIRTUAL_KEY, VK_CONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU, VK_RMENU,
    VK_RSHIFT, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, SetWindowsHookExW, UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT, WH_KEYBOARD_LL,
    WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

struct HookConfig {
    app: AppHandle,
    volume: Binding,
}

#[derive(Clone, Copy)]
struct Binding {
    vk: u32,
    mods: Modifiers,
}

static CONFIG: RwLock<Option<HookConfig>> = RwLock::new(None);
/// HHOOK не Send в windows-rs — храним указатель как usize.
static HOOK_PTR: Mutex<Option<usize>> = Mutex::new(None);
static ARMED: LazyLock<Mutex<HashSet<u32>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

fn key_to_vk(key: &Code) -> Option<VIRTUAL_KEY> {
    use Code::*;
    Some(match key {
        KeyA => windows::Win32::UI::Input::KeyboardAndMouse::VK_A,
        KeyB => windows::Win32::UI::Input::KeyboardAndMouse::VK_B,
        KeyC => windows::Win32::UI::Input::KeyboardAndMouse::VK_C,
        KeyD => windows::Win32::UI::Input::KeyboardAndMouse::VK_D,
        KeyE => windows::Win32::UI::Input::KeyboardAndMouse::VK_E,
        KeyF => windows::Win32::UI::Input::KeyboardAndMouse::VK_F,
        KeyG => windows::Win32::UI::Input::KeyboardAndMouse::VK_G,
        KeyH => windows::Win32::UI::Input::KeyboardAndMouse::VK_H,
        KeyI => windows::Win32::UI::Input::KeyboardAndMouse::VK_I,
        KeyJ => windows::Win32::UI::Input::KeyboardAndMouse::VK_J,
        KeyK => windows::Win32::UI::Input::KeyboardAndMouse::VK_K,
        KeyL => windows::Win32::UI::Input::KeyboardAndMouse::VK_L,
        KeyM => windows::Win32::UI::Input::KeyboardAndMouse::VK_M,
        KeyN => windows::Win32::UI::Input::KeyboardAndMouse::VK_N,
        KeyO => windows::Win32::UI::Input::KeyboardAndMouse::VK_O,
        KeyP => windows::Win32::UI::Input::KeyboardAndMouse::VK_P,
        KeyQ => windows::Win32::UI::Input::KeyboardAndMouse::VK_Q,
        KeyR => windows::Win32::UI::Input::KeyboardAndMouse::VK_R,
        KeyS => windows::Win32::UI::Input::KeyboardAndMouse::VK_S,
        KeyT => windows::Win32::UI::Input::KeyboardAndMouse::VK_T,
        KeyU => windows::Win32::UI::Input::KeyboardAndMouse::VK_U,
        KeyV => windows::Win32::UI::Input::KeyboardAndMouse::VK_V,
        KeyW => windows::Win32::UI::Input::KeyboardAndMouse::VK_W,
        KeyX => windows::Win32::UI::Input::KeyboardAndMouse::VK_X,
        KeyY => windows::Win32::UI::Input::KeyboardAndMouse::VK_Y,
        KeyZ => windows::Win32::UI::Input::KeyboardAndMouse::VK_Z,
        Digit0 => windows::Win32::UI::Input::KeyboardAndMouse::VK_0,
        Digit1 => windows::Win32::UI::Input::KeyboardAndMouse::VK_1,
        Digit2 => windows::Win32::UI::Input::KeyboardAndMouse::VK_2,
        Digit3 => windows::Win32::UI::Input::KeyboardAndMouse::VK_3,
        Digit4 => windows::Win32::UI::Input::KeyboardAndMouse::VK_4,
        Digit5 => windows::Win32::UI::Input::KeyboardAndMouse::VK_5,
        Digit6 => windows::Win32::UI::Input::KeyboardAndMouse::VK_6,
        Digit7 => windows::Win32::UI::Input::KeyboardAndMouse::VK_7,
        Digit8 => windows::Win32::UI::Input::KeyboardAndMouse::VK_8,
        Digit9 => windows::Win32::UI::Input::KeyboardAndMouse::VK_9,
        Equal => windows::Win32::UI::Input::KeyboardAndMouse::VK_OEM_PLUS,
        Comma => windows::Win32::UI::Input::KeyboardAndMouse::VK_OEM_COMMA,
        Minus => windows::Win32::UI::Input::KeyboardAndMouse::VK_OEM_MINUS,
        Period => windows::Win32::UI::Input::KeyboardAndMouse::VK_OEM_PERIOD,
        Semicolon => windows::Win32::UI::Input::KeyboardAndMouse::VK_OEM_1,
        Slash => windows::Win32::UI::Input::KeyboardAndMouse::VK_OEM_2,
        Backquote => windows::Win32::UI::Input::KeyboardAndMouse::VK_OEM_3,
        BracketLeft => windows::Win32::UI::Input::KeyboardAndMouse::VK_OEM_4,
        Backslash => windows::Win32::UI::Input::KeyboardAndMouse::VK_OEM_5,
        BracketRight => windows::Win32::UI::Input::KeyboardAndMouse::VK_OEM_6,
        Quote => windows::Win32::UI::Input::KeyboardAndMouse::VK_OEM_7,
        Backspace => windows::Win32::UI::Input::KeyboardAndMouse::VK_BACK,
        Tab => windows::Win32::UI::Input::KeyboardAndMouse::VK_TAB,
        Space => windows::Win32::UI::Input::KeyboardAndMouse::VK_SPACE,
        Enter => windows::Win32::UI::Input::KeyboardAndMouse::VK_RETURN,
        CapsLock => windows::Win32::UI::Input::KeyboardAndMouse::VK_CAPITAL,
        Escape => windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE,
        PageUp => windows::Win32::UI::Input::KeyboardAndMouse::VK_PRIOR,
        PageDown => windows::Win32::UI::Input::KeyboardAndMouse::VK_NEXT,
        End => windows::Win32::UI::Input::KeyboardAndMouse::VK_END,
        Home => windows::Win32::UI::Input::KeyboardAndMouse::VK_HOME,
        ArrowLeft => windows::Win32::UI::Input::KeyboardAndMouse::VK_LEFT,
        ArrowUp => windows::Win32::UI::Input::KeyboardAndMouse::VK_UP,
        ArrowRight => windows::Win32::UI::Input::KeyboardAndMouse::VK_RIGHT,
        ArrowDown => windows::Win32::UI::Input::KeyboardAndMouse::VK_DOWN,
        PrintScreen => windows::Win32::UI::Input::KeyboardAndMouse::VK_SNAPSHOT,
        Insert => windows::Win32::UI::Input::KeyboardAndMouse::VK_INSERT,
        Delete => windows::Win32::UI::Input::KeyboardAndMouse::VK_DELETE,
        F1 => windows::Win32::UI::Input::KeyboardAndMouse::VK_F1,
        F2 => windows::Win32::UI::Input::KeyboardAndMouse::VK_F2,
        F3 => windows::Win32::UI::Input::KeyboardAndMouse::VK_F3,
        F4 => windows::Win32::UI::Input::KeyboardAndMouse::VK_F4,
        F5 => windows::Win32::UI::Input::KeyboardAndMouse::VK_F5,
        F6 => windows::Win32::UI::Input::KeyboardAndMouse::VK_F6,
        F7 => windows::Win32::UI::Input::KeyboardAndMouse::VK_F7,
        F8 => windows::Win32::UI::Input::KeyboardAndMouse::VK_F8,
        F9 => windows::Win32::UI::Input::KeyboardAndMouse::VK_F9,
        F10 => windows::Win32::UI::Input::KeyboardAndMouse::VK_F10,
        F11 => windows::Win32::UI::Input::KeyboardAndMouse::VK_F11,
        F12 => windows::Win32::UI::Input::KeyboardAndMouse::VK_F12,
        NumLock => windows::Win32::UI::Input::KeyboardAndMouse::VK_NUMLOCK,
        Numpad0 => windows::Win32::UI::Input::KeyboardAndMouse::VK_NUMPAD0,
        Numpad1 => windows::Win32::UI::Input::KeyboardAndMouse::VK_NUMPAD1,
        Numpad2 => windows::Win32::UI::Input::KeyboardAndMouse::VK_NUMPAD2,
        Numpad3 => windows::Win32::UI::Input::KeyboardAndMouse::VK_NUMPAD3,
        Numpad4 => windows::Win32::UI::Input::KeyboardAndMouse::VK_NUMPAD4,
        Numpad5 => windows::Win32::UI::Input::KeyboardAndMouse::VK_NUMPAD5,
        Numpad6 => windows::Win32::UI::Input::KeyboardAndMouse::VK_NUMPAD6,
        Numpad7 => windows::Win32::UI::Input::KeyboardAndMouse::VK_NUMPAD7,
        Numpad8 => windows::Win32::UI::Input::KeyboardAndMouse::VK_NUMPAD8,
        Numpad9 => windows::Win32::UI::Input::KeyboardAndMouse::VK_NUMPAD9,
        NumpadAdd => windows::Win32::UI::Input::KeyboardAndMouse::VK_ADD,
        NumpadDecimal => windows::Win32::UI::Input::KeyboardAndMouse::VK_DECIMAL,
        NumpadDivide => windows::Win32::UI::Input::KeyboardAndMouse::VK_DIVIDE,
        NumpadMultiply => windows::Win32::UI::Input::KeyboardAndMouse::VK_MULTIPLY,
        NumpadSubtract => windows::Win32::UI::Input::KeyboardAndMouse::VK_SUBTRACT,
        MediaPlayPause => windows::Win32::UI::Input::KeyboardAndMouse::VK_MEDIA_PLAY_PAUSE,
        _ => return None,
    })
}

fn parse_binding(s: &str) -> Result<Binding, String> {
    let hk = HotKey::from_str(s.trim()).map_err(|e| e.to_string())?;
    let vk = key_to_vk(&hk.key)
        .ok_or_else(|| format!("клавиша не поддерживается в режиме для игр: {:?}", hk.key))?;
    Ok(Binding {
        vk: vk.0 as u32,
        mods: hk.mods,
    })
}

fn key_pressed(vk: VIRTUAL_KEY) -> bool {
    unsafe { (GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000) != 0 }
}

/// Дополнительные модификаторы не мешают: нужные должны быть нажаты.
fn mods_satisfied(required: Modifiers) -> bool {
    let need_shift = required.contains(Modifiers::SHIFT);
    let need_ctrl = required.contains(Modifiers::CONTROL);
    let need_alt = required.contains(Modifiers::ALT);
    let need_win = required.contains(Modifiers::SUPER);

    if need_shift {
        let sh = key_pressed(VK_SHIFT) || key_pressed(VK_LSHIFT) || key_pressed(VK_RSHIFT);
        if !sh {
            return false;
        }
    }
    if need_ctrl {
        if !key_pressed(VK_CONTROL) {
            return false;
        }
    }
    if need_alt {
        let al = key_pressed(VK_MENU) || key_pressed(VK_LMENU) || key_pressed(VK_RMENU);
        if !al {
            return false;
        }
    }
    if need_win {
        let win = key_pressed(VK_LWIN) || key_pressed(VK_RWIN);
        if !win {
            return false;
        }
    }
    true
}

fn binding_matches_kb(b: &Binding, vk_code: u32) -> bool {
    vk_code == b.vk && mods_satisfied(b.mods)
}

fn release_armed(vk: u32) {
    if let Ok(mut a) = ARMED.lock() {
        a.remove(&vk);
    }
}

unsafe extern "system" fn keyboard_hook_proc(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if code < 0 {
        return unsafe { CallNextHookEx(None, code, wparam, lparam) };
    }

    let msg = wparam.0 as u32;
    let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);

    if msg == WM_KEYUP || msg == WM_SYSKEYUP {
        release_armed(kb.vkCode);
        return unsafe { CallNextHookEx(None, code, wparam, lparam) };
    }

    if msg != WM_KEYDOWN && msg != WM_SYSKEYDOWN {
        return unsafe { CallNextHookEx(None, code, wparam, lparam) };
    }

    let cfg_guard = match CONFIG.try_read() {
        Ok(g) => g,
        Err(_) => return unsafe { CallNextHookEx(None, code, wparam, lparam) },
    };
    let Some(cfg) = cfg_guard.as_ref() else {
        drop(cfg_guard);
        return unsafe { CallNextHookEx(None, code, wparam, lparam) };
    };

    let b = &cfg.volume;
    let should_fire = binding_matches_kb(b, kb.vkCode)
        && ARMED
            .lock()
            .map(|mut armed| armed.insert(kb.vkCode))
            .unwrap_or(false);

    let app = cfg.app.clone();
    drop(cfg_guard);

    if should_fire {
        let ah_inner = app.clone();
        let _ = app.run_on_main_thread(move || {
            let Some(st) = ah_inner.try_state::<crate::AppMuteState>() else {
                return;
            };
            if let Err(e) = crate::toggle_inner(&*st) {
                let _ = ah_inner.emit("toggle-error", e);
            }
        });
    }

    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

pub fn uninstall() {
    {
        let mut w = CONFIG.write().expect("keyboard hook config");
        *w = None;
    }
    if let Ok(mut armed) = ARMED.lock() {
        armed.clear();
    }
    if let Ok(mut h) = HOOK_PTR.lock() {
        if let Some(ptr) = h.take() {
            let hk = HHOOK(ptr as *mut _);
            unsafe {
                let _ = UnhookWindowsHookEx(hk);
            }
        }
    }
}

/// Устанавливает хук для хоткея громкости. Пустая строка — хук не ставится (no-op).
pub fn install(app: AppHandle, volume_hotkey: &str) -> Result<(), String> {
    uninstall();

    let vk = volume_hotkey.trim();
    if vk.is_empty() {
        return Ok(());
    }
    let volume = parse_binding(vk)?;

    let hook_cfg = HookConfig {
        app: app.clone(),
        volume,
    };

    {
        let mut w = CONFIG.write().expect("keyboard hook config");
        *w = Some(hook_cfg);
    }

    let hk = unsafe {
        SetWindowsHookExW(
            WH_KEYBOARD_LL,
            Some(keyboard_hook_proc),
            None::<HINSTANCE>,
            0,
        )
    }
    .map_err(|e| e.to_string())?;

    *HOOK_PTR.lock().expect("hook mutex") = Some(hk.0 as usize);
    Ok(())
}
