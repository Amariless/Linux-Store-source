//! Lo que puede cambiar con el tiempo, fuera del código: `itch/itch.json`.
//! `~/.config/linux-store/itch.json`, si existe, cambia los valores que traiga:
//! sirve para arreglar una dirección o una versión sin volver a compilar.
//!
//! Entre los dos va el arreglo a distancia: un itch.json corregido que se
//! publica junto a las versiones de Linux Store, firmado con la misma clave. La
//! app lo busca sola cuando algo falla (y una vez al día al abrir la pestaña),
//! así que itch.io se puede arreglar sin publicar una versión nueva. Sin firma
//! válida no se usa. Se publica con itch/publicar-arreglo.sh.

use crate::fixes;
pub use crate::fixes::local;
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::RwLock;
use std::time::Duration;

#[derive(Deserialize, Clone, Debug)]
pub struct Config {
    /// Sube con cada arreglo publicado: solo se usa uno más nuevo que el que trae
    /// la app.
    pub revision: u32,
    /// Por dónde se reconoce cada cosa en las páginas de itch.io.
    pub marks: Marks,
    pub site: String,
    /// Donde se busca por nombre (con la sesión del usuario).
    pub api: String,
    pub butler: Butler,
    pub oauth: OAuth,
    /// Las etiquetas de lo que es para adultos.
    pub adult_tags: Vec<String>,
    /// Lo que se añade a la página de un juego para comprarlo.
    pub purchase: String,
    /// Lo que se ha comprado con la cuenta, en la web.
    pub purchases_page: String,
    pub keys_page: String,
    pub register_page: String,
    pub orders: Vec<String>,
    pub prices: Vec<String>,
    /// Cada plataforma, y lo que se añade a la dirección para pedir solo esa.
    pub platforms: Vec<(String, String)>,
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
    /// Los archivos de prueba de un juego de pago.
    pub demo: String,
    /// Se juega en la propia página.
    pub web: String,
    pub info: String,
    /// La nota, en las listas que la traen.
    pub rating: String,
    /// La página avisa de que es para adultos antes de enseñarse.
    pub adult: String,
    pub shot: String,
    /// La lista de todas las etiquetas y, por orden de uso, cada una.
    pub tags: String,
    pub tag: String,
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

fn read(fix: Option<&str>, own: Option<&str>) -> Result<Config, serde_json::Error> {
    let mut v: Value = serde_json::from_str(BUILT_IN)?;
    for t in [fix, own].into_iter().flatten() {
        fixes::merge(&mut v, serde_json::from_str(t)?);
    }
    serde_json::from_value(v)
}

fn load() -> &'static Config {
    let own = std::fs::read_to_string(crate::paths::config_dir().join("itch.json")).ok();
    let fix = fixes::saved("itch", built_in(), number).map(|f| f.1);
    // El del usuario manda; si alguno está mal, se prueba sin él.
    let c = [(fix.as_deref(), own.as_deref()), (fix.as_deref(), None), (None, own.as_deref())].into_iter().find_map(|(f, o)| read(f, o).inspect_err(|e| crate::note!("[itch] itch.json: {e}")).ok());
    // Solo cambia con un arreglo nuevo: son unos KB que se quedan.
    Box::leak(Box::new(c.unwrap_or_else(|| read(None, None).expect("itch.json"))))
}

static CURRENT: RwLock<Option<&'static Config>> = RwLock::new(None);

pub fn get() -> &'static Config {
    if let Some(c) = *CURRENT.read().unwrap_or_else(|e| e.into_inner()) {
        return c;
    }
    CURRENT.write().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(load)
}

// ---------- Arreglo a distancia ----------

fn built_in() -> u32 {
    read(None, None).map_or(0, |c| c.revision)
}

/// El número de un arreglo que se entiende.
fn number(data: &str) -> Option<u32> {
    let c = read(Some(data), None).ok()?;
    (c.site.starts_with("https://") && c.butler.base.starts_with("https://")).then_some(c.revision)
}

/// Busca un arreglo, si no se ha mirado en `every`. true si hay uno nuevo y ya
/// está en uso.
pub fn refresh(every: Duration) -> bool {
    let new = !local(&get().site) && fixes::refresh("itch", every, built_in(), number);
    if new {
        *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = Some(load());
    }
    new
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
        let accept = |f: &[u8], k: &str, than| fixes::accept("itch", f, k, than, number);
        assert!(fixes::accept("curseforge", FIX, KEY, 1, number).is_none(), "es de otra tienda");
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
