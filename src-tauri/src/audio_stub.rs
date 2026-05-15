//! Заглушка для не-Windows целей сборки.

use std::collections::HashMap;

pub fn get_sessions() -> Result<Vec<(String, u32, f32)>, String> {
    Err("аудио поддерживается только на Windows".into())
}

pub fn set_volume(_process_name: &str, _vol: f32) -> Result<(), String> {
    Err("аудио поддерживается только на Windows".into())
}

pub fn set_volume_for_pid(_pid: u32, _vol: f32) -> Result<(), String> {
    Err("аудио поддерживается только на Windows".into())
}

pub fn volumes_for_selected(_selected: &[String]) -> Result<HashMap<u32, f32>, String> {
    Err("аудио поддерживается только на Windows".into())
}

pub fn set_volume_for_pids(_pids: &[u32], _vol: f32) -> Result<(), String> {
    Err("аудио поддерживается только на Windows".into())
}
