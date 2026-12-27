//! Abrir apps instaladas desde la tienda. Igual que al instalar: programa
//! fijo (flatpak, gtk-launch o kioclient) y un único argumento validado, sin
//! shell. El entorno sí es el del usuario: la app tiene que ver su sesión
//! gráfica, su idioma y su tema.

use crate::keep::Hold;
use crate::exec::{system_bin, valid_flatpak_id};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;

/// Variables que puso la propia tienda para WebKitGTK (ver lib.rs): no se
/// pasan a las apps que abre.
pub static OWN_ENV: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

const APP_DIRS: &[&str] = &["/usr/share/applications", "/usr/local/share/applications"];

#[derive(Debug, PartialEq)]
pub enum Target {
    Flatpak(String),
    Desktop(PathBuf),
}

/// Nombre de archivo .desktop seguro: sin rutas ni opciones.
pub fn valid_desktop_id(s: &str) -> bool {
    s.len() <= 255
        && s.ends_with(".desktop")
        && s.len() > ".desktop".len()
        && !s.starts_with(['-', '.'])
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'+'))
}

/// Qué abrir para un paquete instalado (None si no tiene lanzador).
pub fn resolve(source: &str, id: &str, launchable: Option<&str>) -> Option<Target> {
    if crate::model::is_flatpak(source) {
        return valid_flatpak_id(id).then(|| Target::Flatpak(id.to_string()));
    }
    if source == "snap" {
        return snap_launcher(id).map(Target::Desktop);
    }
    let own = format!("{id}.desktop");
    for name in launchable.into_iter().chain(std::iter::once(own.as_str())) {
        if !valid_desktop_id(name) {
            continue;
        }
        for d in APP_DIRS {
            let p = PathBuf::from(d).join(name);
            if p.is_file() {
                return Some(Target::Desktop(p));
            }
        }
    }
    None
}

/// snapd exporta cada lanzador como «paquete_programa.desktop».
fn snap_launcher(id: &str) -> Option<PathBuf> {
    if !crate::sources::snap::valid_snap_name(id) {
        return None;
    }
    let dir = PathBuf::from(crate::sources::snap::DESKTOP_DIR);
    let main = dir.join(format!("{id}_{id}.desktop"));
    if main.is_file() {
        return Some(main);
    }
    let mut all: Vec<PathBuf> = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).collect();
    all.sort();
    all.into_iter().find(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| valid_desktop_id(n) && n.starts_with(&format!("{id}_"))))
}

fn command(t: &Target) -> Result<Command, String> {
    match t {
        Target::Flatpak(id) => {
            let bin = system_bin("flatpak").ok_or_else(|| tr!("Flatpak no está instalado."))?;
            let mut c = Command::new(bin);
            c.args(["run", "--", id]);
            Ok(c)
        }
        Target::Desktop(path) => {
            let name = path.file_name().and_then(|n| n.to_str()).ok_or_else(|| tr!("Lanzador inválido"))?;
            if let Some(bin) = system_bin("gtk-launch") {
                let mut c = Command::new(bin);
                c.arg(name);
                Ok(c)
            } else if let Some(bin) = system_bin("kioclient").or_else(|| system_bin("kioclient6")) {
                let mut c = Command::new(bin);
                c.arg("exec").arg(path);
                Ok(c)
            } else {
                Err(tr!("No se encontró gtk-launch ni kioclient para abrir la app."))
            }
        }
    }
}

/// Variables que pone el AppImage para sí mismo y no llevan su ruta dentro.
const APPIMAGE_ENV: &[&str] = &["APPDIR", "APPIMAGE", "ARGV0", "OWD", "GTK_THEME", "GDK_BACKEND", "APPIMAGE_EXTRACT_AND_RUN"];

/// Quita de una lista «a:b:c» las rutas que están dentro de `dir`.
fn outside(list: &str, dir: &str) -> Option<String> {
    let left: Vec<&str> = list.split(':').filter(|p| !p.is_empty() && !p.starts_with(dir)).collect();
    (!left.is_empty()).then(|| left.join(":"))
}

/// Una variable como era antes de que el AppImage metiera sus carpetas.
pub fn system_env(key: &str) -> Option<String> {
    let v = std::env::var(key).ok()?;
    match std::env::var("APPDIR") {
        Ok(dir) if !dir.is_empty() => outside(&v, &dir),
        _ => Some(v),
    }
}

/// Si Linux Store corre como AppImage, lo que abre no debe heredar sus
/// bibliotecas ni sus rutas: son de otra versión de GTK y dejan de existir al
/// cerrar la tienda.
pub fn without_appimage(c: &mut Command) {
    let Some(dir) = std::env::var("APPDIR").ok().filter(|d| !d.is_empty()) else { return };
    for (k, v) in std::env::vars() {
        if APPIMAGE_ENV.contains(&k.as_str()) {
            c.env_remove(k);
        } else if v.contains(&dir) {
            match outside(&v, &dir) {
                Some(v) => c.env(k, v),
                None => c.env_remove(k),
            };
        }
    }
}

/// Abre la app y no espera a que se cierre.
pub fn launch(t: &Target) -> Result<(), String> {
    spawn(command(t)?)
}

/// Abre una página en el navegador del usuario.
pub fn open_url(url: &str) -> Result<(), String> {
    let ok = (url.starts_with("https://") || url.starts_with("http://")) && url.len() < 4000 && !url.chars().any(|c| c.is_control() || c.is_whitespace() || "\"'<>\\`".contains(c));
    if !ok {
        return Err(tr!("URL no permitida: {url}", url = url));
    }
    let mut c = Command::new(system_bin("xdg-open").ok_or_else(|| tr!("No se encontró xdg-open para abrir el navegador."))?);
    c.arg(url);
    spawn(c)
}

/// Abre una carpeta en el gestor de archivos del usuario.
pub fn open_folder(dir: &Path) -> Result<(), String> {
    // Una ruta relativa podría pasar por una opción o una dirección.
    if !dir.is_absolute() || !dir.is_dir() {
        return Err(tr!("Ya no existe: {path}", path = dir.display()));
    }
    let mut c = Command::new(system_bin("xdg-open").ok_or_else(|| tr!("No se encontró xdg-open para abrir el navegador."))?);
    c.arg(dir);
    spawn(c)
}

pub(crate) fn spawn(mut c: Command) -> Result<(), String> {
    for k in OWN_ENV.hold().iter() {
        c.env_remove(k);
    }
    without_appimage(&mut c);
    if let Some(home) = std::env::var_os("HOME") {
        c.current_dir(home);
    }
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    {
        // Su propio grupo de procesos: no depende de la tienda.
        use std::os::unix::process::CommandExt;
        c.process_group(0);
    }
    let mut child = c.spawn().map_err(|e| tr!("No se pudo abrir la app: {e}", e = e))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lo_que_se_abre_no_hereda_el_appimage() {
        let d = "/tmp/.mount_LinuxAbc";
        assert_eq!(outside("/tmp/.mount_LinuxAbc/usr/share:/usr/share::/usr/local/share", d).as_deref(), Some("/usr/share:/usr/local/share"));
        assert_eq!(outside("/tmp/.mount_LinuxAbc//usr/lib/gtk-3.0", d), None);
    }

    #[test]
    fn ids_de_lanzador() {
        assert!(valid_desktop_id("org.gnome.Calculator.desktop"));
        assert!(valid_desktop_id("firefox.desktop"));
        assert!(!valid_desktop_id("../../etc/x.desktop"));
        assert!(!valid_desktop_id("-x.desktop"));
        assert!(!valid_desktop_id(".desktop"));
        assert!(!valid_desktop_id("a b.desktop"));
        assert!(!valid_desktop_id("firefox"));
    }

    #[test]
    fn resolucion() {
        assert_eq!(resolve("flatpak", "org.gimp.GIMP", None), Some(Target::Flatpak("org.gimp.GIMP".into())));
        assert_eq!(resolve("flatpak", "--help", None), None);
        assert_eq!(resolve("pacman", "no-existe-de-verdad", Some("../x.desktop")), None);
    }
}
