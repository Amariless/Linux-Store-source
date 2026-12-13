//! Rutas XDG de la app (sin crates extra).

use std::path::PathBuf;

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/tmp"))
}

fn xdg(var: &str, fallback: &str) -> PathBuf {
    match std::env::var_os(var) {
        Some(v) if PathBuf::from(&v).is_absolute() => PathBuf::from(v),
        _ => home().join(fallback),
    }
}

pub fn config_home() -> PathBuf {
    xdg("XDG_CONFIG_HOME", ".config")
}
pub fn state_home() -> PathBuf {
    xdg("XDG_STATE_HOME", ".local/state")
}
pub fn data_home() -> PathBuf {
    xdg("XDG_DATA_HOME", ".local/share")
}
pub fn cache_home() -> PathBuf {
    xdg("XDG_CACHE_HOME", ".cache")
}

/// Idioma de la interfaz («es»), o None si es inglés: para pedir los textos
/// del catálogo traducidos. Solo letras minúsculas (va en URLs).
pub fn lang() -> Option<String> {
    let l = crate::i18n::current();
    (l != "en").then(|| l.to_string())
}

pub fn cache_dir() -> PathBuf {
    let d = xdg("XDG_CACHE_HOME", ".cache").join("linux-store");
    let _ = std::fs::create_dir_all(&d);
    d
}

pub fn config_dir() -> PathBuf {
    let d = config_home().join("linux-store");
    let _ = std::fs::create_dir_all(&d);
    d
}
