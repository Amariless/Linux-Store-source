//! Abrir apps instaladas desde la tienda. Igual que al instalar: programa
//! fijo (flatpak, gtk-launch o kioclient) y un único argumento validado, sin
//! shell. El entorno sí es el del usuario: la app tiene que ver su sesión
//! gráfica, su idioma y su tema.

use crate::exec::{system_bin, valid_flatpak_id};
use std::path::PathBuf;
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
    if source == "flatpak" {
        return valid_flatpak_id(id).then(|| Target::Flatpak(id.to_string()));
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

/// Abre la app y no espera a que se cierre.
pub fn launch(t: &Target) -> Result<(), String> {
    let mut c = command(t)?;
    for k in OWN_ENV.lock().unwrap().iter() {
        c.env_remove(k);
    }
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
