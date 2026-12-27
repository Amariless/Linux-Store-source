//! Dónde está un programa instalado, y enseñarlo en el gestor de archivos.

use crate::launch::Target;
use gtk::gio;
use gtk::prelude::*;
use std::path::{Path, PathBuf};

/// Donde se mezclan los programas de todos.
const SHARED: &[&str] = &["/usr/bin", "/usr/local/bin", "/usr/games", "/usr/local/games", "/bin"];
/// Donde cada app tiene su propia carpeta.
const OWN: &[&str] = &["/opt/", "/usr/lib/", "/usr/lib64/", "/usr/share/", "/usr/local/lib/", "/usr/local/share/"];

/// El programa de una app de la tienda o, si va en su propia instalación
/// (Flatpak, Snap), la carpeta.
pub fn of(source: &str, id: &str, scope: Option<&str>, t: &Target) -> Option<PathBuf> {
    match t {
        Target::Flatpak(id) => {
            use crate::model::FlatpakScope::{System, User};
            let all = if scope == Some("system") { [System, User] } else { [User, System] };
            all.into_iter().map(|s| crate::sources::flatpak::repo_dir(s).with_file_name("app").join(id).join("current/active/files")).find(|p| p.is_dir())
        }
        Target::Desktop(_) if source == "snap" => ["/snap", "/var/lib/snapd/snap"].iter().map(|d| Path::new(d).join(id).join("current")).find(|p| p.is_dir()),
        Target::Desktop(f) => program(crate::local::entry_keys(f).get("Exec")?),
    }
}

/// El programa que abre una línea Exec. Solo para enseñarlo: no se ejecuta.
fn program(exec: &str) -> Option<PathBuf> {
    let words = crate::local::exec_words(exec);
    let first = Path::new(words.first()?);
    let p = if first.is_absolute() { first.to_path_buf() } else { SHARED.iter().map(|d| Path::new(d).join(first)).find(|p| p.is_file())? };
    let p = p.canonicalize().ok()?;
    if !shared(&p) {
        return Some(p);
    }
    // «python /usr/share/app/app.py», «electron /usr/lib/app/app.asar».
    let arg = words[1..].iter().find(|w| own(w)).map(PathBuf::from);
    Some(arg.or_else(|| wrapped(&p)).unwrap_or(p))
}

fn shared(p: &Path) -> bool {
    p.parent().is_some_and(|d| SHARED.iter().any(|s| Path::new(s) == d))
}

fn own(w: &str) -> bool {
    OWN.iter().any(|d| w.starts_with(d)) && !w.contains("..") && Path::new(w).is_file()
}

/// Muchos programas de /usr/bin son un guion corto que abre el de verdad, en su
/// propia carpeta (Brave, Steam…).
fn wrapped(p: &Path) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let m = std::fs::metadata(p).ok()?;
    if m.len() > 4096 {
        return None;
    }
    let text = std::fs::read_to_string(p).ok().filter(|t| t.starts_with("#!"))?;
    let runs = |w: &str| own(w) && std::fs::metadata(w).is_ok_and(|m| m.permissions().mode() & 0o111 != 0);
    text.lines().skip(1).filter(|l| !l.trim_start().starts_with('#')).flat_map(|l| l.split(|c: char| c.is_whitespace() || "\"'=;()`".contains(c))).find(|w| runs(w)).map(PathBuf::from)
}

/// Un archivo, marcado en su carpeta; una carpeta, por dentro. Si el gestor de
/// archivos no sabe marcar, se abre la carpeta sin más.
pub fn show(p: &Path) -> Result<(), String> {
    if p.is_dir() {
        return crate::launch::open_folder(p);
    }
    // Si el lanzador apunta a un enlace, el archivo de verdad.
    let p = p.canonicalize().map_err(|_| tr!("Ya no existe: {path}", path = p.display()))?;
    if select(&p) {
        return Ok(());
    }
    crate::launch::open_folder(p.parent().unwrap_or(Path::new("/")))
}

/// La forma común a los escritorios (Dolphin, Archivos, Nemo, Thunar…).
fn select(p: &Path) -> bool {
    let Ok(bus) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else { return false };
    let args = (vec![gio::File::for_path(p).uri().to_string()], "").to_variant();
    let name = "org.freedesktop.FileManager1";
    match bus.call_sync(Some(name), "/org/freedesktop/FileManager1", name, "ShowItems", Some(&args), None, gio::DBusCallFlags::NONE, 8000, gio::Cancellable::NONE) {
        Ok(_) => true,
        // Le ha llegado y tarda en abrirse: no se abre otra ventana.
        Err(e) => e.matches(gio::IOErrorEnum::TimedOut),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encuentra_el_programa() {
        // «sh» está en todas partes; el resto, si lo hay en este equipo.
        let sh = program("sh -c 'x'").unwrap();
        assert!(sh.is_absolute() && sh.is_file() && shared(&sh), "{sh:?}");
        assert_eq!(program("no-existe-de-verdad %U"), None);
        assert_eq!(program(""), None);
        assert!(!own("/usr/share/../../etc/passwd") && !own("/etc/passwd") && !own("/usr/share"));
    }

    #[test]
    fn guiones_que_abren_otro() {
        let d = std::env::temp_dir().join(format!("ls-sitio-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("guion");
        // Un archivo con permiso de ejecución que está en cualquier distro.
        let real = std::fs::read_dir("/usr/lib").unwrap().flatten().map(|e| e.path()).find(|p| {
            use std::os::unix::fs::PermissionsExt;
            p.to_str().is_some_and(own) && std::fs::metadata(p).is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
        });
        if let Some(real) = real {
            std::fs::write(&f, format!("#!/bin/sh\n# {0}-no\nA=1 exec \"{0}\" \"$@\"\n", real.display())).unwrap();
            assert_eq!(wrapped(&f), Some(real));
        }
        std::fs::write(&f, "#!/bin/sh\nexec /usr/lib/no-existe \"$@\"\n").unwrap();
        assert_eq!(wrapped(&f), None);
        std::fs::write(&f, b"\x7fELF\0").unwrap();
        assert_eq!(wrapped(&f), None);
        std::fs::remove_dir_all(d).unwrap();
    }

    /// Lo que saldría con las apps de este equipo: cargo test -- --ignored --nocapture sitios_reales
    #[test]
    #[ignore]
    fn sitios_reales() {
        for e in std::fs::read_dir("/usr/share/applications").unwrap().flatten() {
            let k = crate::local::entry_keys(&e.path());
            if let Some(x) = k.get("Exec").filter(|_| !k.contains_key("NoDisplay")) {
                println!("{:45} {:?}", e.file_name().to_string_lossy(), program(x));
            }
        }
    }
}
