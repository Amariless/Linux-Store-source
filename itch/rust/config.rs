//! Lo que puede cambiar con el tiempo, fuera del código: `itch/itch.json`.
//! `~/.config/linux-store/itch.json`, si existe, cambia los valores que traiga:
//! sirve para arreglar una dirección o una versión sin volver a compilar.

use serde::Deserialize;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Deserialize, Clone, Debug)]
pub struct Config {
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

fn read(own: Option<&str>) -> Result<Config, serde_json::Error> {
    let mut v: Value = serde_json::from_str(BUILT_IN)?;
    if let Some(t) = own {
        merge(&mut v, serde_json::from_str(t)?);
    }
    serde_json::from_value(v)
}

pub fn get() -> &'static Config {
    static C: OnceLock<Config> = OnceLock::new();
    C.get_or_init(|| {
        let own = std::fs::read_to_string(crate::paths::config_dir().join("itch.json")).ok();
        read(own.as_deref()).unwrap_or_else(|e| {
            eprintln!("[itch] itch.json: {e}; se usa el que trae la app");
            read(None).expect("itch.json")
        })
    })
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
        let c = read(None).unwrap();
        assert_eq!(c.site, "https://itch.io");
        for a in ["linux-amd64", "linux-arm64"] {
            assert!(c.butler.sha256[a].len() == 64, "{a}");
        }
        assert!(c.butler.version.split('.').count() == 3 && c.orders[0].is_empty() && c.prices[0].is_empty());
    }

    #[test]
    fn el_del_usuario_cambia_solo_lo_suyo() {
        let c = read(Some(r#"{"butler":{"version":"15.40.1"}}"#)).unwrap();
        assert_eq!(c.butler.version, "15.40.1");
        assert_eq!(c.butler.base, read(None).unwrap().butler.base);
        assert!(read(Some("{roto")).is_err());
    }

    #[test]
    fn solo_este_equipo_sin_https() {
        assert!(local("http://127.0.0.1:8080/x") && local("http://127.0.0.1:1"));
        for u in ["http://127.0.0.1.evil.com/", "http://127.0.0.1:80@evil.com/", "http://itch.io", "https://127.0.0.1:1"] {
            assert!(!local(u), "{u}");
        }
    }
}
