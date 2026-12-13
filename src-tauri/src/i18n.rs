//! Traducciones del backend (errores, descripciones del plan de instalación…).
//! Usa los mismos catálogos que la interfaz (src/locales/*.json): la clave es
//! el texto en español y lo que falte sale en español.

use serde_json::Value;
use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

/// Idiomas con catálogo. «es» es el idioma del código y no lo necesita.
pub const LANGUAGES: &[&str] = &["es", "en", "pt", "fr", "de", "it", "pl", "ru", "tr", "zh", "ja", "ko"];

const CATALOGS: &[(&str, &str)] = &[
    ("en", include_str!("../../src/locales/en.json")),
    ("pt", include_str!("../../src/locales/pt.json")),
    ("fr", include_str!("../../src/locales/fr.json")),
    ("de", include_str!("../../src/locales/de.json")),
    ("it", include_str!("../../src/locales/it.json")),
    ("pl", include_str!("../../src/locales/pl.json")),
    ("ru", include_str!("../../src/locales/ru.json")),
    ("tr", include_str!("../../src/locales/tr.json")),
    ("zh", include_str!("../../src/locales/zh.json")),
    ("ja", include_str!("../../src/locales/ja.json")),
    ("ko", include_str!("../../src/locales/ko.json")),
];

static CURRENT: RwLock<&'static str> = RwLock::new("es");

fn catalog(lang: &str) -> Option<&'static HashMap<String, String>> {
    static PARSED: OnceLock<HashMap<&'static str, HashMap<String, String>>> = OnceLock::new();
    PARSED
        .get_or_init(|| {
            CATALOGS
                .iter()
                .map(|(code, text)| {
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
                    (*code, map)
                })
                .collect()
        })
        .get(lang)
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
            if let Some(l) = LANGUAGES.iter().find(|l| **l == code) {
                return l;
            }
        }
    }
    "en"
}

/// Fija el idioma: un código de LANGUAGES, o «auto»/vacío para el del sistema.
pub fn set(choice: Option<&str>) -> &'static str {
    let lang = choice.and_then(|c| LANGUAGES.iter().find(|l| **l == c).copied()).unwrap_or_else(system_language);
    *CURRENT.write().unwrap() = lang;
    lang
}

pub fn current() -> &'static str {
    *CURRENT.read().unwrap()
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
