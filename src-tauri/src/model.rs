//! Tipos compartidos entre el backend y el frontend (se serializan a JSON).

use serde::{Deserialize, Serialize};

/// Fuentes soportadas. Añadir una fuente nueva = añadir una variante aquí y un
/// módulo en `sources/`. No hay otra forma de que entre una fuente.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[serde(rename_all = "lowercase")]
pub enum SourceKind {
    Pacman,
    Apt,
    Dnf,
    Zypper,
    Flatpak,
    Elementary,
    Snap,
}

impl SourceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SourceKind::Pacman => "pacman",
            SourceKind::Apt => "apt",
            SourceKind::Dnf => "dnf",
            SourceKind::Zypper => "zypper",
            SourceKind::Flatpak => "flatpak",
            SourceKind::Elementary => "elementary",
            SourceKind::Snap => "snap",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "pacman" => Some(SourceKind::Pacman),
            "apt" => Some(SourceKind::Apt),
            "dnf" => Some(SourceKind::Dnf),
            "zypper" => Some(SourceKind::Zypper),
            "flatpak" => Some(SourceKind::Flatpak),
            "elementary" => Some(SourceKind::Elementary),
            "snap" => Some(SourceKind::Snap),
            _ => None,
        }
    }

    /// El gestor de paquetes de la propia distro.
    pub fn native(self) -> bool {
        !matches!(self, SourceKind::Flatpak | SourceKind::Elementary | SourceKind::Snap)
    }

    /// Sus apps las gestiona `flatpak`.
    pub fn flatpak(self) -> bool {
        matches!(self, SourceKind::Flatpak | SourceKind::Elementary)
    }

    /// Nombre para mostrar, en el idioma de la interfaz.
    pub fn label(self) -> String {
        match self {
            SourceKind::Pacman => tr!("Repositorios oficiales (pacman)"),
            SourceKind::Apt => tr!("Repositorios oficiales (APT)"),
            SourceKind::Dnf => tr!("Repositorios oficiales (DNF)"),
            SourceKind::Zypper => tr!("Repositorios oficiales (zypper)"),
            SourceKind::Flatpak => "Flathub".into(),
            SourceKind::Elementary => "elementary AppCenter".into(),
            SourceKind::Snap => "Snap Store".into(),
        }
    }
}

/// ¿Las apps de esta fuente las gestiona `flatpak`?
pub fn is_flatpak(source: &str) -> bool {
    SourceKind::parse(source).is_some_and(SourceKind::flatpak)
}

/// Entrada del catálogo tal como se guarda en el índice.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct AppEntry {
    pub source: String,
    /// Nombre del paquete (nativo) o app-id (Flatpak). Es lo único que viaja
    /// del frontend al backend para identificar qué instalar.
    pub id: String,
    pub name: String,
    pub summary: String,
    pub version: String,
    /// Categoría principal freedesktop (AudioVideo, Development, Game...).
    pub category: Option<String>,
    /// URL https o ruta local (icono en caché de AppStream).
    pub icon: Option<String>,
    /// Repositorio de origen (core, extra, main, fedora...) o remoto (flathub).
    pub repo: Option<String>,
    /// true si es una aplicación de escritorio (tiene ficha AppStream).
    pub desktop: bool,
    /// 0..1, se usa para ordenar (instalaciones en Flathub).
    pub popularity: f64,
    pub keywords: String,
    /// Id AppStream (org.gimp.GIMP) para relacionar la misma app entre fuentes.
    pub appstream_id: Option<String>,
    /// Datos extra de AppStream local (descripción, capturas...) en JSON.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extra: Option<String>,
    #[serde(default)]
    pub installed: bool,
    /// Otras fuentes que tienen la misma app (se muestran en la misma tarjeta).
    #[serde(default)]
    pub also: Vec<String>,
    /// Grupo de la app entre fuentes (solo interno).
    #[serde(skip)]
    pub grp: Option<String>,
    /// Quién la hace, según su ficha (solo para guardarlo en el índice).
    #[serde(skip)]
    pub developer: Option<String>,
    /// Media de estrellas (1-5) de ESTE paquete en ODRS y número de votos.
    #[serde(default)]
    pub rating: Option<f32>,
    #[serde(default)]
    pub rating_n: u32,
}

/// Valoración de un paquete en ODRS.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Rating {
    /// Id de ODRS del que sale (p. ej. `discord.desktop`).
    pub key: String,
    pub average: f32,
    pub total: u32,
    /// Votos de 1, 2, 3, 4 y 5 estrellas.
    pub stars: [u32; 5],
}

impl Rating {
    pub fn from_stars(key: &str, stars: [u32; 5]) -> Option<Rating> {
        let total: u32 = stars.iter().sum();
        if total == 0 {
            return None;
        }
        let sum: u32 = stars.iter().enumerate().map(|(i, n)| (i as u32 + 1) * n).sum();
        Some(Rating { key: key.to_string(), average: sum as f32 / total as f32, total, stars })
    }
}

/// Una reseña de ODRS (texto plano: el frontend nunca la pinta como HTML).
#[derive(Serialize, Clone, Debug)]
pub struct Review {
    pub id: i64,
    /// true si la escribiste tú desde Linux Store (se puede borrar).
    pub mine: bool,
    pub summary: String,
    pub description: String,
    /// 1 a 5 estrellas.
    pub stars: u8,
    pub user: String,
    /// Distro desde la que se escribió (la de quien la escribe).
    pub distro: String,
    pub version: String,
    /// Segundos Unix.
    pub date: i64,
}

/// Valoración de un paquete de la misma app en una fuente.
#[derive(Serialize, Clone, Debug)]
pub struct PackageRating {
    pub source: String,
    pub id: String,
    pub current: bool,
    pub rating: Option<Rating>,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct ReviewsReport {
    pub enabled: bool,
    /// La misma app en cada fuente, con su valoración (para comparar).
    pub packages: Vec<PackageRating>,
    /// Reseñas de ESTE paquete.
    pub reviews: Vec<Review>,
    pub error: Option<String>,
    /// Se puede escribir una reseña: el paquete está instalado y aún no hay
    /// una tuya.
    pub can_review: bool,
    /// Versión instalada (va en la reseña).
    pub installed_version: Option<String>,
    /// Id de ODRS con el que se publicaría.
    pub submit_id: Option<String>,
}

/// Captura: miniatura para el carrusel y versión grande para ampliar.
#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct Shot {
    pub thumb: String,
    pub full: String,
    /// Tamaño de la miniatura si se conoce (0 = desconocido): el carrusel
    /// reserva el hueco exacto antes de que cargue.
    pub w: u32,
    pub h: u32,
}

/// Datos de AppStream que se guardan en `extra` para las fuentes nativas.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct AppstreamExtra {
    /// Archivo .desktop de la app (para buscar sus reseñas en ODRS).
    #[serde(default)]
    pub launchable: Option<String>,
    pub description: Vec<String>,
    pub screenshots: Vec<String>,
    pub homepage: Option<String>,
    pub license: Option<String>,
    pub developer: Option<String>,
    /// Lo que el autor sugiere pagar, en dólares (elementary).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price: Option<u32>,
    /// Página para apoyar al autor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub donate: Option<String>,
    /// Plataforma de Flatpak que necesita.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime: Option<String>,
    /// Año de su última versión.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<i64>,
}

/// Quién responde de lo que se instala, para verlo de un vistazo en la ficha.
#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct Trust {
    /// ok | warn | bad
    pub level: String,
    pub title: String,
    pub text: String,
    /// Huellas de las claves que se exigen.
    pub keys: Vec<String>,
}

/// Precio que propone el autor. Nunca es obligatorio: lo que se tiene que
/// pagar para instalarse no se ofrece.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Payment {
    pub price: Option<u32>,
    pub url: Option<String>,
}

/// Ficha completa de una app.
#[derive(Serialize, Clone, Debug, Default)]
pub struct AppDetail {
    pub entry: AppEntry,
    /// El icono a la mayor resolución que hay.
    pub icon_big: Option<String>,
    pub source_label: String,
    /// Párrafos de texto plano (nunca HTML: el frontend lo pinta como texto).
    pub description: Vec<String>,
    pub screenshots: Vec<Shot>,
    /// Si capturas/descripción vienen de la misma app en otra fuente.
    pub borrowed_from: Option<String>,
    /// Está instalada y tiene lanzador: se puede abrir desde la tienda.
    pub can_open: bool,
    pub homepage: Option<String>,
    pub license: Option<String>,
    pub developer: Option<String>,
    /// Cuántas apps suyas hay en el catálogo, contando esta.
    pub more_by: usize,
    pub download_size: Option<u64>,
    pub installed_size: Option<u64>,
    pub installed_version: Option<String>,
    pub verified_developer: bool,
    /// La misma app en otras fuentes (mismo id AppStream).
    pub alternatives: Vec<AppEntry>,
    pub trust: Trust,
    pub payment: Option<Payment>,
    /// Lo que conviene saber antes de instalarla.
    pub notes: Vec<String>,
}

#[derive(Serialize, Clone, Debug)]
pub struct InstalledApp {
    pub source: String,
    pub id: String,
    pub name: String,
    pub version: String,
    pub size: Option<u64>,
    /// Solo Flatpak: "system" o "user".
    pub scope: Option<String>,
    pub icon: Option<String>,
    pub summary: String,
    /// Tiene lanzador: se puede abrir desde la tienda.
    pub can_open: bool,
    /// Solo Flatpak: por qué ha dejado de mantenerse, si es el caso.
    pub eol: Option<String>,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct UpdateInfo {
    pub source: String,
    pub id: String,
    pub name: String,
    pub current: String,
    pub new: String,
    pub scope: Option<String>,
    /// Es una app (tiene ficha en el catálogo), no un paquete del sistema.
    pub app: bool,
    pub icon: Option<String>,
    /// Lo que se descarga (si se sabe).
    pub size: Option<u64>,
}

#[derive(Serialize, Clone, Debug)]
pub struct UpdatesReport {
    pub updates: Vec<UpdateInfo>,
    /// Avisos por fuente (p. ej. "checkupdates no está instalado").
    pub notes: Vec<String>,
    /// Fuentes donde solo se puede actualizar todo junto (pacman: nada de
    /// actualizaciones parciales).
    pub all_only: Vec<String>,
    /// Descarga total por fuente, con las dependencias nuevas (si se sabe).
    pub download: std::collections::HashMap<String, u64>,
    /// Ya hay algo instalado que no se usa hasta reiniciar.
    pub restart: bool,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct SigningInfo {
    /// Cómo se verifica: "Firma OpenPGP del paquete", "Release firmado"...
    pub method: String,
    /// Huellas de clave (hex, en mayúsculas).
    pub keys: Vec<String>,
    pub detail: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
pub struct PlanPackage {
    pub name: String,
    pub version: String,
    pub size: Option<u64>,
    pub repo: Option<String>,
}

/// Lo que se muestra antes de instalar. Se genera siempre en el backend.
#[derive(Serialize, Clone, Debug, Default)]
pub struct InstallPlan {
    pub source: String,
    pub source_label: String,
    pub id: String,
    pub name: String,
    pub version: String,
    pub origin: String,
    pub origin_url: Option<String>,
    pub signing: SigningInfo,
    pub download_size: Option<u64>,
    pub installed_size: Option<u64>,
    pub packages: Vec<PlanPackage>,
    pub permissions: Vec<String>,
    pub warnings: Vec<String>,
    /// Se muestra al usuario tal cual se va a ejecutar (solo informativo).
    pub commands: Vec<Vec<String>>,
    pub needs_root: bool,
    pub scope: Option<String>,
}

/// Resultado de comprobar la configuración de firmas de una fuente.
#[derive(Serialize, Clone, Debug, Default)]
pub struct VerifyReport {
    pub ok: bool,
    pub problems: Vec<String>,
    pub notes: Vec<String>,
}

impl VerifyReport {
    pub fn from_problems(problems: Vec<String>, notes: Vec<String>) -> Self {
        VerifyReport { ok: problems.is_empty(), problems, notes }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum FlatpakScope {
    System,
    User,
}

impl FlatpakScope {
    pub fn flag(self) -> &'static str {
        match self {
            FlatpakScope::System => "--system",
            FlatpakScope::User => "--user",
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            FlatpakScope::System => "system",
            FlatpakScope::User => "user",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "system" => Some(FlatpakScope::System),
            "user" => Some(FlatpakScope::User),
            _ => None,
        }
    }
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct ActionOptions {
    pub scope: Option<FlatpakScope>,
}
