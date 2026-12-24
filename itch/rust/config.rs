//! Lo que puede cambiar con el tiempo, fuera del código: `itch/itch.json`.
//! `~/.config/linux-store/itch.json`, si existe, cambia los valores que traiga:
//! sirve para arreglar una dirección o una versión sin volver a compilar.
//!
//! Entre los dos va el arreglo a distancia: un itch.json corregido que se
//! publica junto a las versiones de Linux Store, firmado con la misma clave. La
//! app lo busca sola cuando algo falla (y una vez al día al abrir la pestaña),
//! así que itch.io se puede arreglar sin publicar una versión nueva. Sin firma
//! válida no se usa. Se publica con itch/publicar-arreglo.sh.

use serde::Deserialize;
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, RwLock};
use std::time::Duration;

#[derive(Deserialize, Clone, Debug)]
pub struct Config {
    /// Sube con cada arreglo publicado: solo se usa uno más nuevo que el que trae
    /// la app.
    pub revision: u32,
    /// Por dónde se reconoce cada cosa en las páginas de itch.io.
    pub marks: Marks,
    pub site: String,
    pub butler: Butler,
    pub oauth: OAuth,
    pub keys_page: String,
    pub register_page: String,
    pub orders: Vec<String>,
    pub prices: Vec<String>,
    pub genres: Vec<String>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Marks {
    pub cell: String,
    pub cell_title: String,
    pub cell_text: String,
    pub cell_price: String,
    pub description: String,
    pub files: String,
    pub file: String,
    pub file_size: String,
    pub linux: String,
    pub info: String,
    pub shot: String,
    pub id: String,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Butler {
    pub base: String,
    /// La que se ha probado con esta versión de Linux Store.
    pub version: String,
    pub sha256: HashMap<String, String>,
    /// Lo que se usa de él: si a una versión nueva le falta algo, no se usa.
    pub methods: Vec<String>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct OAuth {
    /// Vacío: no hay aplicación registrada y se entra con una clave de API.
    pub client_id: String,
    pub authorize: String,
    pub scope: String,
    pub redirect_path: String,
}

const BUILT_IN: &str = include_str!("../itch.json");

/// Pone los valores de `b` encima de los de `a`.
fn merge(a: &mut Value, b: Value) {
    match (a, b) {
        (Value::Object(a), Value::Object(b)) => {
            for (k, v) in b {
                merge(a.entry(k).or_insert(Value::Null), v);
            }
        }
        (a, b) => *a = b,
    }
}

fn read(fix: Option<&str>, own: Option<&str>) -> Result<Config, serde_json::Error> {
    let mut v: Value = serde_json::from_str(BUILT_IN)?;
    for t in [fix, own].into_iter().flatten() {
        merge(&mut v, serde_json::from_str(t)?);
    }
    serde_json::from_value(v)
}

fn load() -> &'static Config {
    let own = std::fs::read_to_string(crate::paths::config_dir().join("itch.json")).ok();
    let fix = std::fs::read(fix_path()).ok().and_then(|b| accept(&b, crate::selfupdate::PUBKEY, built_in())).map(|f| f.1);
    // El del usuario manda; si alguno está mal, se prueba sin él.
    let c = [(fix.as_deref(), own.as_deref()), (fix.as_deref(), None), (None, own.as_deref())].into_iter().find_map(|(f, o)| read(f, o).inspect_err(|e| eprintln!("[itch] itch.json: {e}")).ok());
    // Solo cambia con un arreglo nuevo: son unos KB que se quedan.
    Box::leak(Box::new(c.unwrap_or_else(|| read(None, None).expect("itch.json"))))
}

static CURRENT: RwLock<Option<&'static Config>> = RwLock::new(None);

pub fn get() -> &'static Config {
    if let Some(c) = *CURRENT.read().unwrap() {
        return c;
    }
    CURRENT.write().unwrap().get_or_insert_with(load)
}

// ---------- Arreglo a distancia ----------

fn built_in() -> u32 {
    read(None, None).map_or(0, |c| c.revision)
}

fn fix_path() -> PathBuf {
    crate::paths::data_home().join("linux-store/itch/arreglo.json")
}

/// Un arreglo que se puede usar: con firma buena, que se entiende y más nuevo
/// que `than`. Devuelve su número y el itch.json.
fn accept(file: &[u8], key: &str, than: u32) -> Option<(u32, String)> {
    let v: Value = serde_json::from_slice(file).ok()?;
    let data = v["data"].as_str()?;
    crate::selfupdate::verify(data.as_bytes(), v["signature"].as_str()?, key).ok()?;
    let c = read(Some(data), None).ok()?;
    let safe = c.site.starts_with("https://") && c.butler.base.starts_with("https://");
    (safe && c.revision > than).then(|| (c.revision, data.to_string()))
}

/// Busca un arreglo, si no se ha mirado en `every`. true si hay uno nuevo y ya
/// está en uso. Si no se puede mirar, se queda como estaba.
pub fn refresh(every: Duration) -> bool {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    if crate::selfupdate::PUBKEY.trim().is_empty() || local(&get().site) {
        return false;
    }
    let seen = crate::paths::cache_dir().join("itch-arreglo-mirado");
    if std::fs::metadata(&seen).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e < every)) {
        return false;
    }
    let _ = crate::appimage::write_atomic(&seen, b"", 0o600);
    let url = format!("{}latest/download/itch-arreglo.json", crate::selfupdate::BASE);
    // Lo normal es que no haya ninguno (404).
    let Ok(b) = crate::http::get_bytes_from(&url, crate::selfupdate::BASE, 256 * 1024) else { return false };
    let have = std::fs::read(fix_path()).ok().and_then(|b| accept(&b, crate::selfupdate::PUBKEY, built_in())).map_or(built_in(), |f| f.0);
    if accept(&b, crate::selfupdate::PUBKEY, have).is_none() || crate::appimage::write_atomic(&fix_path(), &b, 0o600).is_err() {
        return false;
    }
    *CURRENT.write().unwrap() = Some(load());
    true
}

/// Un itch.io de pruebas en este mismo equipo (itch/pruebas/itch_falso.py).
pub fn local(url: &str) -> bool {
    url.strip_prefix("http://127.0.0.1:").is_some_and(|r| r.split('/').next().is_some_and(|p| p.parse::<u16>().is_ok()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_de_la_app_se_entiende() {
        let c = read(None, None).unwrap();
        assert_eq!(c.site, "https://itch.io");
        for a in ["linux-amd64", "linux-arm64"] {
            assert!(c.butler.sha256[a].len() == 64, "{a}");
        }
        assert!(c.butler.version.split('.').count() == 3 && c.orders[0].is_empty() && c.prices[0].is_empty());
    }

    #[test]
    fn el_del_usuario_cambia_solo_lo_suyo() {
        let c = read(None, Some(r#"{"butler":{"version":"15.40.1"}}"#)).unwrap();
        assert_eq!(c.butler.version, "15.40.1");
        assert_eq!(c.butler.base, read(None, None).unwrap().butler.base);
        assert!(read(None, Some("{roto")).is_err());
    }

    #[test]
    fn arreglo_solo_con_firma_y_mas_nuevo() {
        const KEY: &str = include_str!("../pruebas/muestras/clave-de-prueba.pub");
        const FIX: &[u8] = include_bytes!("../pruebas/muestras/arreglo.json");
        let (n, data) = accept(FIX, KEY, 1).expect("arreglo bueno");
        assert_eq!(n, 99);
        assert_eq!(read(Some(&data), None).unwrap().orders, ["", "newest"]);
        // Lo del usuario sigue por encima.
        assert_eq!(read(Some(&data), Some(r#"{"orders":[""]}"#)).unwrap().orders, [""]);
        assert!(accept(FIX, KEY, 99).is_none(), "no es más nuevo");
        assert!(accept(FIX, crate::selfupdate::PUBKEY, 1).is_none(), "otra clave");
        assert!(accept(&String::from_utf8_lossy(FIX).replace("newest", "oldest").into_bytes(), KEY, 1).is_none(), "cambiado");
        assert!(accept(b"{}", KEY, 1).is_none());
    }

    #[test]
    fn solo_este_equipo_sin_https() {
        assert!(local("http://127.0.0.1:8080/x") && local("http://127.0.0.1:1"));
        for u in ["http://127.0.0.1.evil.com/", "http://127.0.0.1:80@evil.com/", "http://itch.io", "https://127.0.0.1:1"] {
            assert!(!local(u), "{u}");
        }
    }
}
