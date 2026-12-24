//! Arreglos a distancia de las tiendas que pueden cambiar (itch/, curseforge/):
//! una copia corregida de su archivo de datos, publicada junto a las versiones
//! de Linux Store y firmada con la misma clave. Sin firma válida no se usa.

use crate::selfupdate::{verify, BASE, PUBKEY};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

/// Pone los valores de `b` encima de los de `a`.
pub fn merge(a: &mut Value, b: Value) {
    match (a, b) {
        (Value::Object(a), Value::Object(b)) => {
            for (k, v) in b {
                merge(a.entry(k).or_insert(Value::Null), v);
            }
        }
        (a, b) => *a = b,
    }
}

fn path(store: &str) -> PathBuf {
    crate::paths::data_home().join("linux-store").join(store).join("arreglo.json")
}

/// Un arreglo que se puede usar: con firma buena, para esta tienda, que se
/// entiende (`read` da su número) y más nuevo que `than`.
pub fn accept(store: &str, file: &[u8], key: &str, than: u32, read: impl Fn(&str) -> Option<u32>) -> Option<(u32, String)> {
    let v: Value = serde_json::from_slice(file).ok()?;
    let data = v["data"].as_str()?;
    verify(data.as_bytes(), v["signature"].as_str()?, key).ok()?;
    let own = serde_json::from_str::<Value>(data).ok()?["store"].as_str().unwrap_or("itch") == store;
    let n = read(data)?;
    (own && n > than).then(|| (n, data.to_string()))
}

/// El que ya se bajó, si sigue valiendo.
pub fn saved(store: &str, than: u32, read: impl Fn(&str) -> Option<u32>) -> Option<(u32, String)> {
    accept(store, &std::fs::read(path(store)).ok()?, PUBKEY, than, read)
}

/// Busca uno, si no se ha mirado en `every`. true si hay uno nuevo y ya está
/// guardado. Si no se puede mirar, se queda como estaba.
pub fn refresh(store: &str, every: Duration, built_in: u32, read: impl Fn(&str) -> Option<u32>) -> bool {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = crate::keep::Hold::hold(&ONE);
    if PUBKEY.trim().is_empty() {
        return false;
    }
    let seen = crate::paths::cache_dir().join(format!("{store}-arreglo-mirado"));
    if std::fs::metadata(&seen).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e < every)) {
        return false;
    }
    let _ = crate::appimage::write_atomic(&seen, b"", 0o600);
    let url = format!("{BASE}latest/download/{store}-arreglo.json");
    // Lo normal es que no haya ninguno (404).
    let Ok(b) = crate::http::get_bytes_from(&url, BASE, 256 * 1024) else { return false };
    let have = saved(store, built_in, &read).map_or(built_in, |f| f.0);
    accept(store, &b, PUBKEY, have, &read).is_some() && crate::appimage::write_atomic(&path(store), &b, 0o600).is_ok()
}

/// Un servicio de pruebas en este mismo equipo.
pub fn local(url: &str) -> bool {
    url.strip_prefix("http://127.0.0.1:").is_some_and(|r| r.split('/').next().is_some_and(|p| p.parse::<u16>().is_ok()))
}
