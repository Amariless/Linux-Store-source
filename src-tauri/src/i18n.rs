//! Traducciones del backend (errores, descripciones del plan de instalación…).
//! Usa los mismos catálogos que la interfaz (src/locales/*.json): la clave es
//! el texto en español y lo que falte sale en español.

use serde_json::Value;
use std::collections::HashMap;
use std::sync::RwLock;

/// (código, contenido) de cada archivo de src/locales (lo escribe build.rs).
const CATALOGS: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/locales.rs"));

#[derive(serde::Serialize, Clone)]
pub struct Language {
    pub code: &'static str,
    pub name: String,
}

/// Idiomas con catálogo: el español va escrito en el código.
pub fn languages() -> Vec<Language> {
    let first = [("es", "Español".to_string())];
    let rest = CATALOGS.iter().map(|(c, t)| (*c, name_in(t).unwrap_or_else(|| c.to_string())));
    first.into_iter().chain(rest).map(|(code, name)| Language { code, name }).collect()
}

/// Es la primera línea del archivo: no hace falta leerlo entero.
fn name_in(text: &str) -> Option<String> {
    let line = text.lines().find(|l| l.trim_start().starts_with("\"_name\""))?;
    serde_json::from_str(line.split_once(':')?.1.trim().trim_end_matches(',')).ok()
}

fn known(code: &str) -> Option<&'static str> {
    if code == "es" { Some("es") } else { CATALOGS.iter().map(|c| c.0).find(|c| *c == code) }
}

static CURRENT: RwLock<&'static str> = RwLock::new("es");

type Catalog = HashMap<String, String>;

/// Solo se lee el catálogo del idioma en uso.
fn catalog(lang: &str) -> Option<&'static Catalog> {
    static PARSED: RwLock<Vec<(&'static str, &'static Catalog)>> = RwLock::new(Vec::new());
    let find = |v: &[(&'static str, &'static Catalog)]| v.iter().find(|c| c.0 == lang).map(|c| c.1);
    if let Some(c) = find(&PARSED.read().unwrap_or_else(|e| e.into_inner())) {
        return Some(c);
    }
    let (code, text) = CATALOGS.iter().find(|c| c.0 == lang)?;
    let mut v = PARSED.write().unwrap_or_else(|e| e.into_inner());
    if let Some(c) = find(&v) {
        return Some(c);
    }
    let raw: HashMap<String, Value> = serde_json::from_str(text).unwrap_or_default();
    // Las entradas con plural guardan un objeto; aquí basta «other».
    let map = raw
        .into_iter()
        .filter_map(|(k, v)| match v {
            Value::String(s) => Some((k, s)),
            Value::Object(o) => o.get("other").and_then(Value::as_str).map(|s| (k, s.to_string())),
            _ => None,
        })
        .collect();
    let map: &'static Catalog = Box::leak(Box::new(map));
    v.push((code, map));
    Some(map)
}

/// Idioma del sistema (LANGUAGE, LC_ALL, LC_MESSAGES, LANG) si hay catálogo;
/// si no, inglés (es más probable que se entienda que el español).
pub fn system_language() -> &'static str {
    let vars = ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"];
    for v in vars.iter().filter_map(|k| std::env::var(k).ok()).filter(|v| !v.is_empty()) {
        // LANGUAGE puede traer una lista: «pt_BR:pt:en».
        for item in v.split(':') {
            let code = item.split(['_', '.', '@', '-']).next().unwrap_or("").to_ascii_lowercase();
            if code == "c" || code == "posix" || code.is_empty() {
                continue;
            }
            if let Some(l) = known(&code) {
                return l;
            }
        }
    }
    "en"
}

/// Fija el idioma: un código con catálogo, o «auto»/vacío para el del sistema.
pub fn set(choice: Option<&str>) -> &'static str {
    let lang = choice.and_then(known).unwrap_or_else(system_language);
    *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = lang;
    lang
}

pub fn current() -> &'static str {
    *CURRENT.read().unwrap_or_else(|e| e.into_inner())
}

/// Traduce un texto en español al idioma actual.
pub fn tr(s: &str) -> String {
    match current() {
        "es" => s.to_string(),
        l => catalog(l).and_then(|c| c.get(s)).cloned().unwrap_or_else(|| s.to_string()),
    }
}

/// Sustituye `{nombre}` por su valor.
pub fn fill(mut s: String, params: &[(&str, String)]) -> String {
    for (k, v) in params {
        s = s.replace(&format!("{{{k}}}"), v);
    }
    s
}

/// `tr!(texto)` o `tr!(texto con {name}, name = x)`.
#[macro_export]
macro_rules! tr {
    ($s:literal) => {
        $crate::i18n::tr($s)
    };
    ($s:literal, $($k:ident = $v:expr),+ $(,)?) => {
        $crate::i18n::fill($crate::i18n::tr($s), &[$((stringify!($k), ($v).to_string())),+])
    };
}

/// Marca un texto para traducir sin traducirlo (listas de datos que se
/// traducen al usarlas con `i18n::tr`). Solo sirve para scripts/i18n.py.
#[macro_export]
macro_rules! tk {
    ($s:literal) => {
        $s
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sustituye_y_cae_al_espanol() {
        assert_eq!(fill("Hola {a}, {b}".into(), &[("a", "x".into()), ("b", "y".into())]), "Hola x, y");
        // Un texto sin traducción sale tal cual.
        assert_eq!(catalog("en").and_then(|c| c.get("zzz-no-existe")), None);
    }

    #[test]
    fn catalogos_validos() {
        for (code, text) in CATALOGS {
            assert!(serde_json::from_str::<HashMap<String, Value>>(text).is_ok(), "{code}.json no es JSON válido");
        }
    }
}
