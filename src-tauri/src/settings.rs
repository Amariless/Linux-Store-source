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
}

fn yes() -> bool {
    true
}

fn default_scope() -> FlatpakScope {
    FlatpakScope::System
}

impl Default for Settings {
    fn default() -> Self {
        Settings { flatpak_scope: default_scope(), reviews: true, language: None, performance: Default::default(), theme: Default::default(), welcomed: true, hidden: vec![] }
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
    std::fs::read_to_string(path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn save(s: &Settings) -> Result<(), String> {
    let t = serde_json::to_string_pretty(s).map_err(|e| e.to_string())?;
    std::fs::write(path(), t).map_err(|e| e.to_string())
}
