//! Detección de la distro (por /etc/os-release) para decidir qué gestor
//! nativo usar. La app se adapta a la familia, no a cada distro concreta.

use serde::Serialize;
use std::collections::HashMap;

#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Family {
    Arch,
    Debian,
    Fedora,
    Suse,
    /// Sin gestor soportado, o con el sistema de solo lectura: la app
    /// funciona con Flathub (y snap, si está).
    Other,
}

#[derive(Serialize, Clone, Debug)]
pub struct DistroInfo {
    pub id: String,
    pub name: String,
    pub family: Family,
    pub version: Option<String>,
    /// El sistema es de solo lectura (Silverblue, Bazzite, SteamOS, Aeon…):
    /// los paquetes de la distro no se instalan de la forma normal.
    pub immutable: bool,
    pub desktop: String,
}

/// Parser de os-release (formato tipo shell, sin ejecutar nada).
pub fn parse_os_release(text: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else { continue };
        let v = v.trim();
        let v = if v.len() >= 2
            && ((v.starts_with('"') && v.ends_with('"')) || (v.starts_with('\'') && v.ends_with('\'')))
        {
            &v[1..v.len() - 1]
        } else {
            v
        };
        out.insert(k.trim().to_string(), v.replace("\\\"", "\"").replace("\\\\", "\\"));
    }
    out
}

pub fn family_from(id: &str, id_like: &str) -> Family {
    let mut ids: Vec<&str> = vec![id];
    ids.extend(id_like.split_whitespace());
    for i in &ids {
        match *i {
            "arch" | "archlinux" | "cachyos" | "endeavouros" | "manjaro" | "garuda" | "artix" => {
                return Family::Arch
            }
            "debian" | "ubuntu" | "linuxmint" | "pop" | "elementary" | "zorin" | "raspbian" => {
                return Family::Debian
            }
            "fedora" | "rhel" | "centos" | "rocky" | "almalinux" | "nobara" | "ultramarine" => {
                return Family::Fedora
            }
            "opensuse" | "suse" | "sles" | "sled" => return Family::Suse,
            _ => {}
        }
    }
    Family::Other
}

/// Datos de la distro (vacío si no hay os-release).
pub fn os_release() -> HashMap<String, String> {
    let text = std::fs::read_to_string("/etc/os-release").or_else(|_| std::fs::read_to_string("/usr/lib/os-release")).unwrap_or_default();
    parse_os_release(&text)
}

/// Para una distro que no se conoce: qué gestor tiene, con su base de datos.
/// (Hay quien instala apt o dnf en Arch como herramienta suelta: la base de
/// datos es lo que dice cuál es el de verdad.)
fn family_by_tools(has: impl Fn(&str) -> bool) -> Family {
    let any = |l: &[&str]| l.iter().any(|p| has(p));
    if any(&["/usr/bin/pacman"]) && has("/var/lib/pacman/local/ALPM_DB_VERSION") {
        Family::Arch
    } else if any(&["/usr/bin/apt-get"]) && has("/var/lib/dpkg/status") {
        Family::Debian
    } else if any(&["/usr/bin/zypper"]) {
        Family::Suse
    } else if any(&["/usr/bin/dnf", "/usr/bin/dnf5"]) && any(&["/etc/yum.repos.d", "/usr/share/dnf5/repos.d"]) {
        Family::Fedora
    } else {
        Family::Other
    }
}

/// ¿`/usr` es de solo lectura? Entonces instalar paquetes de la distro falla o
/// se pierde en la siguiente actualización.
fn is_immutable() -> bool {
    if std::path::Path::new("/run/ostree-booted").exists() {
        return true;
    }
    // SAFETY: la ruta acaba en NUL y statvfs solo escribe en `s`.
    unsafe {
        let mut s: libc::statvfs = std::mem::zeroed();
        libc::statvfs(c"/usr".as_ptr(), &mut s) == 0 && s.f_flag & libc::ST_RDONLY != 0
    }
}

pub fn detect() -> DistroInfo {
    let map = os_release();
    let id = map.get("ID").cloned().unwrap_or_else(|| "linux".into());
    let id_like = map.get("ID_LIKE").cloned().unwrap_or_default();
    let immutable = is_immutable();
    let family = match family_from(&id, &id_like) {
        _ if immutable => Family::Other,
        Family::Other => family_by_tools(|p| std::path::Path::new(p).exists()),
        f => f,
    };
    DistroInfo {
        family,
        immutable,
        name: map
            .get("PRETTY_NAME")
            .or_else(|| map.get("NAME"))
            .cloned()
            .unwrap_or_else(|| "Linux".into()),
        version: map.get("VERSION_ID").cloned(),
        id,
        desktop: std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default(),
    }
}

/// Si hay algo instalado que no se usa hasta reiniciar: lo dice la distro
/// (Debian, Ubuntu y Mint; openSUSE) o se ve en los kernels instalados.
pub fn restart_needed() -> bool {
    if ["/run/reboot-required", "/run/reboot-needed"].iter().any(|f| std::path::Path::new(f).exists()) {
        return true;
    }
    let read = |p: &str| std::fs::read_to_string(p).unwrap_or_default();
    let stat = read("/proc/stat");
    let boot = stat.lines().find_map(|l| l.strip_prefix("btime ")).and_then(|v| v.trim().parse().ok());
    boot.is_some_and(|b| kernel_replaced(std::path::Path::new("/usr/lib/modules"), read("/proc/sys/kernel/osrelease").trim(), b))
}

/// El kernel en marcha ya no está (Arch), o desde el arranque se ha instalado
/// otro de la misma variante (Fedora, openSUSE). Solo cuentan los que ponen su
/// `vmlinuz` junto a los módulos: así no confunden los contenedores ni los
/// restos de módulos compilados aparte.
fn kernel_replaced(modules: &std::path::Path, running: &str, boot: i64) -> bool {
    use std::os::unix::fs::MetadataExt;
    let base = |release: &str| std::fs::read_to_string(modules.join(release).join("pkgbase")).unwrap_or_default();
    let Ok(dir) = std::fs::read_dir(modules) else { return false };
    let since: Vec<(String, i64)> = dir
        .flatten()
        .filter_map(|e| Some((e.file_name().into_string().ok()?, std::fs::metadata(e.path().join("vmlinuz")).ok()?.ctime())))
        .collect();
    if since.is_empty() || running.is_empty() {
        return false;
    }
    !since.iter().any(|(r, _)| r == running) || since.iter().any(|(r, at)| *at > boot && base(r) == base(running))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hace_falta_reiniciar() {
        let d = std::env::temp_dir().join(format!("ls-kernels-{}", std::process::id()));
        let kernel = |r: &str, base: Option<&str>| {
            std::fs::create_dir_all(d.join(r)).unwrap();
            std::fs::write(d.join(r).join("vmlinuz"), "").unwrap();
            if let Some(b) = base {
                std::fs::write(d.join(r).join("pkgbase"), b).unwrap();
            }
        };
        let (past, future) = (0, i64::MAX);
        // Sin kernels a la vista (contenedor, Debian): no se sabe nada.
        assert!(!kernel_replaced(&d, "6.1", past));
        kernel("7.0-1-arch", Some("linux"));
        assert!(!kernel_replaced(&d, "7.0-1-arch", future), "nada nuevo desde el arranque");
        assert!(kernel_replaced(&d, "6.9-1-arch", future), "el que está en marcha ya no está");
        // Se ha actualizado otra variante: la que se usa sigue igual.
        std::fs::remove_dir_all(&d).unwrap();
        kernel("7.0-1-arch", Some("linux"));
        let boot = std::os::unix::fs::MetadataExt::ctime(&std::fs::metadata(d.join("7.0-1-arch/vmlinuz")).unwrap());
        std::thread::sleep(std::time::Duration::from_millis(1100));
        kernel("6.12-1-lts", Some("linux-lts"));
        assert!(!kernel_replaced(&d, "7.0-1-arch", boot));
        // Fedora guarda el anterior y añade el nuevo.
        kernel("7.1-1-arch", Some("linux"));
        assert!(kernel_replaced(&d, "7.0-1-arch", boot));
        std::fs::remove_dir_all(&d).unwrap();
    }


    #[test]
    fn os_release_cachyos() {
        let m = parse_os_release("NAME=\"CachyOS Linux\"\nID=cachyos\nID_LIKE=arch\n# comentario\n");
        assert_eq!(m["NAME"], "CachyOS Linux");
        assert_eq!(family_from(&m["ID"], &m["ID_LIKE"]), Family::Arch);
    }

    #[test]
    fn familias() {
        assert_eq!(family_from("ubuntu", "debian"), Family::Debian);
        assert_eq!(family_from("linuxmint", "ubuntu debian"), Family::Debian);
        assert_eq!(family_from("fedora", ""), Family::Fedora);
        assert_eq!(family_from("rocky", "rhel centos fedora"), Family::Fedora);
        assert_eq!(family_from("endeavouros", "arch"), Family::Arch);
        assert_eq!(family_from("opensuse-tumbleweed", "opensuse suse"), Family::Suse);
        assert_eq!(family_from("opensuse-leap", "suse opensuse"), Family::Suse);
        assert_eq!(family_from("nixos", ""), Family::Other);
    }

    #[test]
    fn por_sus_herramientas() {
        let on = |l: &'static [&'static str]| move |p: &str| l.contains(&p);
        assert_eq!(family_by_tools(on(&["/usr/bin/apt-get", "/usr/bin/pacman", "/var/lib/pacman/local/ALPM_DB_VERSION"])), Family::Arch);
        assert_eq!(family_by_tools(on(&["/usr/bin/apt-get", "/var/lib/dpkg/status", "/usr/bin/dnf"])), Family::Debian);
        assert_eq!(family_by_tools(on(&["/usr/bin/zypper", "/usr/bin/dnf", "/etc/yum.repos.d"])), Family::Suse);
        assert_eq!(family_by_tools(on(&["/usr/bin/dnf5", "/etc/yum.repos.d"])), Family::Fedora);
        assert_eq!(family_by_tools(on(&["/usr/bin/dnf"])), Family::Other);
    }
}
