//! Qué ha fallado, para poder decir algo útil en la pestaña.

use serde::Serialize;

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Apagada en Ajustes, o sin clave.
    Off,
    /// CurseForge no acepta la clave.
    Key,
    /// Sin conexión, o no contesta.
    Net,
    /// Contesta con un error suyo, o pide ir más despacio.
    Server,
    /// Contesta, pero no como dice su documentación: ha cambiado algo.
    Format,
    /// Ese proyecto o archivo ya no está.
    Gone,
    /// El autor no deja descargarlo desde otras apps.
    Page,
    Cancelled,
    Other,
}

#[derive(Serialize, Clone, Debug)]
pub struct Problem {
    pub kind: Kind,
    pub text: String,
    pub detail: Option<String>,
}

pub type R<T> = Result<T, Problem>;

impl Problem {
    pub fn new(kind: Kind, text: impl Into<String>) -> Self {
        Problem { kind, text: text.into(), detail: None }
    }
    pub fn with(mut self, d: impl std::fmt::Display) -> Self {
        self.detail = Some(d.to_string().chars().filter(|c| !c.is_control()).take(400).collect());
        self
    }
    pub fn off() -> Self {
        Problem::new(Kind::Off, tr!("CurseForge está apagada. Se activa en Ajustes con una clave propia."))
    }
    pub fn net(e: impl std::fmt::Display) -> Self {
        Problem::new(Kind::Net, tr!("No se ha podido hablar con CurseForge. Comprueba tu conexión.")).with(e)
    }
    pub fn format(what: impl std::fmt::Display) -> Self {
        Problem::new(Kind::Format, tr!("CurseForge ha cambiado algo que esta versión de Linux Store no entiende. Mira si hay una versión nueva de Linux Store.")).with(what)
    }
    pub fn page() -> Self {
        Problem::new(Kind::Page, tr!("Su autor no permite descargarlo desde otras apps. Descárgalo desde su página de CurseForge."))
    }
    pub fn status(code: u16, path: &str) -> Self {
        match code {
            401 | 403 => Problem::new(Kind::Key, tr!("CurseForge no acepta la clave. Revísala en Ajustes.")),
            404 | 410 => Problem::new(Kind::Gone, tr!("Esto ya no está en CurseForge.")),
            429 => Problem::new(Kind::Server, tr!("CurseForge pide ir más despacio. Espera un momento y vuelve a probar.")),
            500..=599 => Problem::new(Kind::Server, tr!("CurseForge está fallando ahora mismo. Suele arreglarse solo: prueba dentro de un rato.")),
            _ => return Problem::format(format!("HTTP {code} {path}")),
        }
        .with(format!("HTTP {code}"))
    }
}

/// Errores del disco y de la propia app, que ya vienen explicados.
impl From<String> for Problem {
    fn from(s: String) -> Self {
        Problem::new(Kind::Other, s)
    }
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text)?;
        self.detail.as_ref().map_or(Ok(()), |d| write!(f, " ({d})"))
    }
}
