//! Lo que puede cambiar con el tiempo, fuera del código:
//! `curseforge/curseforge.json`. Encima va el arreglo firmado, si lo hay
//! (src-tauri/src/fixes.rs), y encima `~/.config/linux-store/curseforge.json`.

use crate::fixes;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Component, Path, PathBuf};
use std::sync::RwLock;
use std::time::Duration;

const STORE: &str = "curseforge";

#[derive(Deserialize, Clone, Debug)]
pub struct Config {
    pub store: String,
    /// Sube con cada arreglo publicado.
    pub revision: u32,
    pub api: String,
    pub site: String,
    pub key_page: String,
    pub terms_page: String,
    pub paths: Paths,
    pub page_size: u32,
    pub sorts: Vec<Sort>,
    /// De dónde se pueden bajar archivos e imágenes. La clave no va nunca ahí.
    pub file_hosts: Vec<String>,
    pub image_hosts: Vec<String>,
    /// Estados de un archivo que se puede ofrecer (aprobado, publicado).
    pub good_status: Vec<i64>,
    pub folders: Vec<Folder>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Paths {
    pub games: String,
    pub categories: String,
    pub search: String,
    #[serde(rename = "mod")]
    pub project: String,
    pub description: String,
    pub files: String,
    pub file: String,
    pub mods_by_id: String,
    pub files_by_id: String,
}

#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct Sort {
    pub id: u32,
    pub name: String,
    #[serde(skip_serializing)]
    pub order: String,
}

/// La carpeta de un juego que se reconoce con seguridad: solo si existe `proof`.
/// Las dos, dentro de la carpeta personal.
#[derive(Deserialize, Clone, Debug)]
pub struct Folder {
    pub game: i64,
    pub class: i64,
    pub path: String,
    pub proof: String,
}

const BUILT_IN: &str = include_str!("../curseforge.json");

/// La clave solo sale hacia aquí, diga lo que diga el archivo.
fn trusted(url: &str) -> bool {
    crate::http::https_host(url).is_some_and(|h| h == "curseforge.com" || h.ends_with(".curseforge.com"))
}

fn inside(p: &str) -> bool {
    !p.is_empty() && Path::new(p).components().all(|c| matches!(c, Component::Normal(_)))
}

fn read(fix: Option<&str>, own: Option<&str>) -> Option<Config> {
    let mut v: Value = serde_json::from_str(BUILT_IN).ok()?;
    for t in [fix, own].into_iter().flatten() {
        fixes::merge(&mut v, serde_json::from_str(t).ok()?);
    }
    let c: Config = serde_json::from_value(v).ok()?;
    // Un servidor de pruebas solo lo puede poner el usuario en su archivo.
    let api = trusted(&c.api) || fix.is_none() && fixes::local(&c.api);
    let p = &c.paths;
    let paths = [&p.games, &p.categories, &p.search, &p.project, &p.description, &p.files, &p.file, &p.mods_by_id, &p.files_by_id].iter().all(|p| p.starts_with('/'));
    let good = c.store == STORE && api && paths && trusted(&c.site) && (1..=50).contains(&c.page_size) && c.folders.iter().all(|f| inside(&f.path) && inside(&f.proof));
    good.then_some(c)
}

fn built_in() -> Config {
    read(None, None).expect("curseforge.json")
}

/// El número de un arreglo que se entiende.
fn number(data: &str) -> Option<u32> {
    read(Some(data), None).map(|c| c.revision)
}

fn load() -> &'static Config {
    let own = std::fs::read_to_string(crate::paths::config_dir().join("curseforge.json")).ok();
    let base = built_in();
    let fix = fixes::saved(STORE, base.revision, number).map(|f| f.1);
    // El del usuario manda; si alguno está mal, se prueba sin él.
    let c = [(fix.as_deref(), own.as_deref()), (None, own.as_deref()), (fix.as_deref(), None)].into_iter().find_map(|(f, o)| read(f, o));
    // Solo cambia con un arreglo nuevo: son unos KB que se quedan.
    Box::leak(Box::new(c.unwrap_or(base)))
}

static CURRENT: RwLock<Option<&'static Config>> = RwLock::new(None);

pub fn get() -> &'static Config {
    if let Some(c) = *CURRENT.read().unwrap_or_else(|e| e.into_inner()) {
        return c;
    }
    CURRENT.write().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(load)
}

/// Busca un arreglo publicado, si no se ha mirado en `every`. true si hay uno
/// nuevo y ya está en uso.
pub fn refresh(every: Duration) -> bool {
    let new = !fixes::local(&get().api) && fixes::refresh(STORE, every, built_in().revision, number);
    if new {
        *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = Some(load());
    }
    new
}

// ---------- La clave ----------

/// En un archivo aparte que solo puede leer el usuario: nunca en los ajustes ni
/// en ningún registro.
fn key_path() -> PathBuf {
    crate::paths::config_dir().join("curseforge.clave")
}

pub fn key() -> Option<String> {
    std::fs::read_to_string(key_path()).ok().map(|k| k.trim().to_string()).filter(|k| valid_key(k))
}

/// Va en una cabecera: nada de espacios ni saltos de línea.
pub fn valid_key(k: &str) -> bool {
    (8..=512).contains(&k.len()) && k.bytes().all(|b| b.is_ascii_graphic())
}

pub fn save_key(k: &str) -> Result<(), String> {
    crate::appimage::write_atomic(&key_path(), k.as_bytes(), 0o600)
}

pub fn forget_key() -> Result<(), String> {
    match std::fs::remove_file(key_path()) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_de_la_app_se_entiende() {
        let c = built_in();
        assert_eq!((c.api.as_str(), c.revision), ("https://api.curseforge.com", 1));
        assert!(!BUILT_IN.contains("x-api-key") && !BUILT_IN.contains("$2a$"), "sin ninguna clave dentro");
    }

    #[test]
    fn la_clave_no_sale_de_curseforge() {
        for (bad, api) in [(true, "https://api.example.org"), (true, "http://api.curseforge.com"), (true, "https://curseforge.com.example.org"), (true, "https://api.curseforge.com@example.org"), (true, "http://127.0.0.1.example.org"), (false, "https://api2.curseforge.com")] {
            let t = format!(r#"{{"api":"{api}"}}"#);
            assert_eq!(read(Some(&t), None).is_none(), bad, "{api}");
            assert_eq!(read(None, Some(&t)).is_none(), bad, "{api}");
        }
        let test = r#"{"api":"http://127.0.0.1:8080"}"#;
        assert!(read(None, Some(test)).is_some() && read(Some(test), None).is_none(), "las pruebas, solo desde el archivo del usuario");
    }

    #[test]
    fn datos_raros() {
        for t in ["", "{", "[]", "null", r#"{"page_size":0}"#, r#"{"paths":{"mod":"mal"}}"#, r#"{"store":"itch"}"#, r#"{"folders":[{"game":1,"class":1,"path":"../fuera","proof":"x"}]}"#, r#"{"folders":[{"game":1,"class":1,"path":"/etc","proof":"x"}]}"#] {
            assert!(read(Some(t), None).is_none(), "{t}");
        }
        for t in crate::keep::broken(BUILT_IN) {
            read(Some(&t), None);
        }
        assert!(valid_key("$2a$10$abcdefghij") && !valid_key("corta") && !valid_key("con espacio dentro") && !valid_key("salto\r\nX-Otra: 1"));
    }
}
