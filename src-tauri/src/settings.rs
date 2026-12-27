//! Preferencias del usuario (~/.config/linux-store/settings.json).

use crate::model::FlatpakScope;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Settings {
    /// Instalación de Flatpak preseleccionada en el diálogo de instalación.
    #[serde(default = "default_scope")]
    pub flatpak_scope: FlatpakScope,
    /// Mostrar valoraciones y reseñas de ODRS (odrs.gnome.org).
    #[serde(default = "yes")]
    pub reviews: bool,
    /// Idioma de la interfaz (código de i18n::languages); None = el del sistema.
    #[serde(default)]
    pub language: Option<String>,
    /// Modo ligero: según el equipo, siempre o nunca.
    #[serde(default)]
    pub performance: crate::perf::Performance,
    /// Tema: según el escritorio, claro, oscuro o con los colores de este.
    #[serde(default)]
    pub theme: crate::theme::Choice,
    /// Ya se ha visto la bienvenida. Quien usaba la app antes de que la
    /// hubiera no la ve.
    #[serde(default = "yes")]
    pub welcomed: bool,
    /// Tiendas que no se enseñan: fuentes («flatpak», «snap»…) y pestañas
    /// («github», «appimagehub», «itch»). Lo instalado desde ellas se queda.
    #[serde(default)]
    pub hidden: Vec<String>,
    /// CurseForge es provisional: viene apagada y se activa con una clave propia.
    #[serde(default)]
    pub curseforge: bool,
    /// El comprobador de itch.io: un botón en su pestaña que dice qué falla.
    #[serde(default)]
    pub itch_check: bool,
}

fn yes() -> bool {
    true
}

fn default_scope() -> FlatpakScope {
    FlatpakScope::System
}

impl Default for Settings {
    fn default() -> Self {
        Settings { flatpak_scope: default_scope(), reviews: true, language: None, performance: Default::default(), theme: Default::default(), welcomed: true, hidden: vec![], curseforge: false, itch_check: false }
    }
}

fn path() -> std::path::PathBuf {
    crate::paths::config_dir().join("settings.json")
}

/// La primera vez que se abre (ni ajustes ni catálogo de antes) se enseña la
/// bienvenida. Se llama antes de crear nada en disco.
pub fn first_run() {
    if !path().exists() && !crate::paths::cache_dir().join("index.sqlite").exists() {
        let _ = save(&Settings { welcomed: false, ..Default::default() });
    }
}

pub fn load() -> Settings {
    std::fs::read_to_string(path()).ok().map(|t| read(&t)).unwrap_or_default()
}

/// Si un ajuste no se entiende (es de otra versión, o alguien lo ha tocado),
/// vale el de fábrica para ese y los demás se quedan.
fn read(text: &str) -> Settings {
    if let Ok(s) = serde_json::from_str(text) {
        return s;
    }
    let mut good = serde_json::Map::new();
    for (k, v) in serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(text).unwrap_or_default() {
        let had = good.insert(k.clone(), v);
        if serde_json::from_value::<Settings>(good.clone().into()).is_err() {
            match had {
                Some(h) => good.insert(k, h),
                None => good.remove(&k),
            };
        }
    }
    serde_json::from_value(good.into()).unwrap_or_default()
}

pub fn save(s: &Settings) -> Result<(), String> {
    let t = serde_json::to_string_pretty(s).map_err(|e| e.to_string())?;
    crate::appimage::write_atomic(&path(), t.as_bytes(), 0o600)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_ajuste_raro_no_se_lleva_a_los_demas() {
        let s = read(r#"{"reviews":false,"theme":"arcoíris","hidden":["itch"],"curseforge":"sí","language":"de"}"#);
        assert!(!s.reviews && s.hidden == ["itch"] && !s.curseforge && s.language.as_deref() == Some("de"));
        for bad in crate::keep::broken(&serde_json::to_string(&s).unwrap()) {
            read(&bad);
        }
        assert!(read("{\"reviews\":fal").reviews);
    }
}
