//! Per-app громкость через WASAPI: IMMDeviceEnumerator → IAudioSessionManager2 → ISimpleAudioVolume.
//! COM: инициализация один раз; интерфейсы освобождаются при drop (внутренний Release).

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::sync::Once;

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Media::Audio::{
    AudioSessionStateExpired, IAudioSessionControl2, IAudioSessionEnumerator, IAudioSessionManager2,
    IMMDevice, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator,
};
use windows::core::Interface;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};

static COM_INIT: Once = Once::new();

/// Однократная инициализация COM (STA — типично для MMDevice API).
fn com_init() {
    COM_INIT.call_once(|| unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    });
}

/// Создаёт enumerator и возвращает default render device.
fn default_render_device() -> windows::core::Result<IMMDevice> {
    com_init();
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER)?;
        enumerator.GetDefaultAudioEndpoint(
            windows::Win32::Media::Audio::eRender,
            windows::Win32::Media::Audio::eConsole,
        )
    }
}

/// Активирует IAudioSessionManager2 на устройстве вывода.
fn session_manager(device: &IMMDevice) -> windows::core::Result<IAudioSessionManager2> {
    unsafe { device.Activate(CLSCTX_ALL, None) }
}

/// Имя exe по PID (только файл, например `chrome.exe`).
fn process_exe_name(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if !ok || len == 0 {
            return None;
        }
        let path = OsString::from_wide(&buf[..len as usize])
            .into_string()
            .ok()?;
        Some(
            std::path::Path::new(&path)
                .file_name()
                .and_then(|s| s.to_str())
                .map(|s| s.to_lowercase())?,
        )
    }
}

/// Перечисляет аудио-сессии на устройстве по умолчанию: (имя_exe, pid, громкость 0..1).
pub fn get_sessions() -> Result<Vec<(String, u32, f32)>, String> {
    let device = default_render_device().map_err(|e| e.to_string())?;
    let mgr = session_manager(&device).map_err(|e| e.to_string())?;
    let list = unsafe { mgr.GetSessionEnumerator() }.map_err(|e| e.to_string())?;
    collect_sessions(&list)
}

fn collect_sessions(list: &IAudioSessionEnumerator) -> Result<Vec<(String, u32, f32)>, String> {
    let count = unsafe { list.GetCount() }.map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for i in 0..count {
        let session = unsafe { list.GetSession(i) }.map_err(|e| e.to_string())?;
        let state = unsafe { session.GetState() }.map_err(|e| e.to_string())?;
        if state == AudioSessionStateExpired {
            continue;
        }

        let control2: IAudioSessionControl2 = session
            .cast()
            .map_err(|e| format!("IAudioSessionControl2: {e}"))?;
        let pid = unsafe { control2.GetProcessId() }.map_err(|e| e.to_string())?;
        let name = process_exe_name(pid).unwrap_or_else(|| format!("pid-{pid}"));
        let vol_iface: ISimpleAudioVolume = session
            .cast()
            .map_err(|e| format!("ISimpleAudioVolume: {e}"))?;
        let level = unsafe { vol_iface.GetMasterVolume() }.map_err(|e| e.to_string())?;
        out.push((name, pid, level));
    }
    Ok(out)
}

fn name_matches(target: &str, exe: &str) -> bool {
    target.to_lowercase() == exe.to_lowercase()
}

/// Установить громкость всем сессиям с данным именем процесса (без учёта регистра).
pub fn set_volume(process_name: &str, vol: f32) -> Result<(), String> {
    let vol = vol.clamp(0.0, 1.0);
    let device = default_render_device().map_err(|e| e.to_string())?;
    let mgr = session_manager(&device).map_err(|e| e.to_string())?;
    let list = unsafe { mgr.GetSessionEnumerator() }.map_err(|e| e.to_string())?;
    let count = unsafe { list.GetCount() }.map_err(|e| e.to_string())?;
    for i in 0..count {
        let session = unsafe { list.GetSession(i) }.map_err(|e| e.to_string())?;
        let control2: IAudioSessionControl2 = match session.cast() {
            Ok(c) => c,
            Err(_) => continue,
        };
        let pid = unsafe { control2.GetProcessId() }.unwrap_or(0);
        let Some(exe) = process_exe_name(pid) else {
            continue;
        };
        if !name_matches(process_name, &exe) {
            continue;
        }
        let vol_iface: ISimpleAudioVolume = match session.cast() {
            Ok(v) => v,
            Err(_) => continue,
        };
        unsafe {
            let null_guid = std::ptr::null::<windows::core::GUID>();
            let _ = vol_iface.SetMute(false, null_guid);
            let _ = vol_iface.SetMasterVolume(vol, null_guid);
        }
    }
    Ok(())
}

/// Установить громкость конкретной сессии по PID (для восстановления после тихого режима).
pub fn set_volume_for_pid(pid: u32, vol: f32) -> Result<(), String> {
    if pid == 0 {
        return Ok(());
    }
    let vol = vol.clamp(0.0, 1.0);
    let device = default_render_device().map_err(|e| e.to_string())?;
    let mgr = session_manager(&device).map_err(|e| e.to_string())?;
    let list = unsafe { mgr.GetSessionEnumerator() }.map_err(|e| e.to_string())?;
    let count = unsafe { list.GetCount() }.map_err(|e| e.to_string())?;
    for i in 0..count {
        let session = unsafe { list.GetSession(i) }.map_err(|e| e.to_string())?;
        let control2: IAudioSessionControl2 = match session.cast() {
            Ok(c) => c,
            Err(_) => continue,
        };
        let sid = unsafe { control2.GetProcessId() }.unwrap_or(0);
        if sid != pid {
            continue;
        }
        let vol_iface: ISimpleAudioVolume = match session.cast() {
            Ok(v) => v,
            Err(_) => continue,
        };
        unsafe {
            let null_guid = std::ptr::null::<windows::core::GUID>();
            let _ = vol_iface.SetMute(false, null_guid);
            let _ = vol_iface.SetMasterVolume(vol, null_guid);
        }
    }
    Ok(())
}

/// Текущие громкости по PID для выбранных имён процессов.
pub fn volumes_for_selected(selected: &[String]) -> Result<std::collections::HashMap<u32, f32>, String> {
    let sessions = get_sessions()?;
    let mut map = std::collections::HashMap::new();
    for (name, pid, vol) in sessions {
        if selected.iter().any(|s| name_matches(s, &name)) {
            map.insert(pid, vol);
        }
    }
    Ok(map)
}

/// Применить уровень B ко всем PID из `pids`.
pub fn set_volume_for_pids(pids: &[u32], vol: f32) -> Result<(), String> {
    for &pid in pids {
        set_volume_for_pid(pid, vol)?;
    }
    Ok(())
}
