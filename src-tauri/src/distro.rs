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
    /// Distro sin gestor soportado: la app funciona solo con Flathub.
    Other,
}

#[derive(Serialize, Clone, Debug)]
pub struct DistroInfo {
    pub id: String,
    pub name: String,
    pub family: Family,
    pub version: Option<String>,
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
            _ => {}
        }
    }
    Family::Other
}

pub fn detect() -> DistroInfo {
    let text = std::fs::read_to_string("/etc/os-release")
        .or_else(|_| std::fs::read_to_string("/usr/lib/os-release"))
        .unwrap_or_default();
    let map = parse_os_release(&text);
    let id = map.get("ID").cloned().unwrap_or_else(|| "linux".into());
    let id_like = map.get("ID_LIKE").cloned().unwrap_or_default();
    DistroInfo {
        family: family_from(&id, &id_like),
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

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(family_from("opensuse-tumbleweed", "opensuse suse"), Family::Other);
        assert_eq!(family_from("nixos", ""), Family::Other);
    }
}
