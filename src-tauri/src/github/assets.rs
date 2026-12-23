//! Qué es cada archivo de una descarga y si vale en este equipo: primero por
//! el nombre (antes de bajar nada) y, ya descargado, por el contenido.

use crate::distro::Family;
use serde::Serialize;

#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    AppImage,
    Deb,
    Rpm,
    Pacman,
    /// .flatpak suelto.
    Bundle,
    Windows,
    Mac,
    Android,
    /// Comprimidos: no se instalan, se guardan.
    Archive,
    /// Firmas, sumas, zsync y demás acompañantes.
    Side,
    Other,
}

/// Este equipo: familia de la distro, procesador y si hay Flatpak.
#[derive(Clone, Copy, Debug)]
pub struct Host {
    pub family: Family,
    pub arch: &'static str,
    pub flatpak: bool,
}

impl Host {
    pub fn detect(family: Family) -> Self {
        Host { family, arch: std::env::consts::ARCH, flatpak: crate::exec::system_bin("flatpak").is_some() }
    }
}

const SIDE: &[&str] = &[
    ".sig", ".asc", ".gpg", ".minisig", ".sigstore", ".sigstore.json", ".pem", ".crt", ".sha256", ".sha256sum", ".sha512", ".sha512sum", ".sha1", ".md5", ".zsync",
    ".blockmap", ".yml", ".yaml", ".json", ".jsonl", ".txt", ".md", ".sbom", ".spdx", ".xml", ".torrent", ".delta", ".nupkg",
];
/// Acompañantes que son una firma del archivo al que siguen.
pub const SIGNATURES: &[&str] = &[".sig", ".asc", ".gpg", ".minisig", ".sigstore", ".sigstore.json"];

pub fn kind_of(name: &str) -> Kind {
    let l = name.to_ascii_lowercase();
    let is = |exts: &[&str]| exts.iter().any(|e| l.ends_with(e));
    if is(SIDE) {
        Kind::Side
    } else if is(&[".appimage"]) {
        Kind::AppImage
    } else if is(&[".deb"]) {
        Kind::Deb
    } else if is(&[".rpm"]) {
        // Los .src.rpm son código fuente, no un programa.
        if l.ends_with(".src.rpm") { Kind::Other } else { Kind::Rpm }
    } else if is(&[".pkg.tar.zst", ".pkg.tar.xz", ".pkg.tar.gz", ".pacman"]) {
        Kind::Pacman
    } else if is(&[".flatpak"]) {
        Kind::Bundle
    } else if is(&[".exe", ".msi", ".msix", ".msixbundle", ".appx", ".appxbundle"]) {
        Kind::Windows
    } else if is(&[".dmg", ".pkg"]) {
        Kind::Mac
    } else if is(&[".apk", ".aab", ".apks", ".xapk"]) {
        Kind::Android
    } else if is(&[".zip", ".tgz", ".tbz", ".tbz2", ".txz", ".7z", ".rar", ".tar", ".gz", ".xz", ".zst", ".bz2"]) {
        Kind::Archive
    } else {
        Kind::Other
    }
}

/// ¿Parece un archivo (y no una página)? Para los enlaces del README.
pub fn looks_like_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or("");
    !matches!(kind_of(name), Kind::Side | Kind::Other) || [".sh", ".run", ".jar", ".snap", ".flatpakref", ".iso"].iter().any(|e| name.to_ascii_lowercase().ends_with(e))
}

/// Palabras del nombre, con las arquitecturas escritas de una sola forma.
fn words(name: &str) -> Vec<String> {
    let mut l = name.to_ascii_lowercase();
    for (a, b) in [("x86_64", "amd64"), ("x86-64", "amd64"), ("x64", "amd64"), ("aarch64", "arm64"), ("arm-64", "arm64"), ("arm_64", "arm64"), ("armv8", "arm64")] {
        l = l.replace(a, b);
    }
    l.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect()
}

/// Procesador según el nombre (como std::env::consts::ARCH). None = no lo dice.
pub fn arch_of(name: &str) -> Option<&'static str> {
    words(name).iter().find_map(|w| {
        let w = w.as_str();
        if w.contains("amd64") || matches!(w, "linux64" | "win64" | "64bit") {
            Some("x86_64")
        } else if w.contains("arm64") {
            Some("aarch64")
        } else if w.starts_with("armv") || w.starts_with("armhf") || w.starts_with("armel") || w.starts_with("arm32") || w == "arm" {
            Some("arm")
        } else if matches!(w, "i386" | "i486" | "i586" | "i686" | "386" | "x86" | "ia32" | "32bit" | "linux32" | "win32") {
            Some("x86")
        } else if w.starts_with("riscv64") {
            Some("riscv64")
        } else if w.starts_with("ppc64") || w == "powerpc64le" {
            Some("powerpc64")
        } else if w == "s390x" || w.starts_with("loong") || w.starts_with("mips") {
            Some("other")
        } else {
            None
        }
    })
}

/// Sistema de un comprimido, según el nombre.
fn archive_system(name: &str) -> Option<Kind> {
    words(name).iter().find_map(|w| {
        if w.starts_with("darwin") || w.starts_with("mac") || w.starts_with("osx") {
            Some(Kind::Mac)
        } else if matches!(w.as_str(), "win" | "win32" | "win64" | "windows" | "pc") || w.starts_with("windows") {
            Some(Kind::Windows)
        } else if w.starts_with("android") {
            Some(Kind::Android)
        } else {
            None
        }
    })
}

/// Kind que se enseña: los comprimidos para otro sistema cuentan como de ese
/// sistema.
pub fn shown_kind(name: &str) -> Kind {
    match kind_of(name) {
        Kind::Archive => archive_system(name).unwrap_or(Kind::Archive),
        k => k,
    }
}

fn arch_label(a: &str) -> String {
    match a {
        "x86_64" => tr!("de 64 bits (x86)"),
        "x86" => tr!("de 32 bits (x86)"),
        "aarch64" => tr!("ARM de 64 bits"),
        "arm" => tr!("ARM de 32 bits"),
        _ => tr!("de otra arquitectura"),
    }
}

/// Por qué no se puede instalar aquí (None = sí se puede).
pub fn why_not(kind: Kind, arch: Option<&str>, host: Host) -> Option<String> {
    let os = match kind {
        Kind::AppImage => None,
        Kind::Deb => (host.family != Family::Debian).then(|| tr!("Es un paquete para Debian, Ubuntu y Mint.")),
        Kind::Rpm => (!matches!(host.family, Family::Fedora | Family::Suse)).then(|| tr!("Es un paquete para Fedora y openSUSE.")),
        Kind::Pacman => (host.family != Family::Arch).then(|| tr!("Es un paquete para Arch Linux.")),
        Kind::Bundle => (!host.flatpak).then(|| tr!("Necesita Flatpak, que no está instalado.")),
        Kind::Windows => Some(tr!("Es para Windows.")),
        Kind::Mac => Some(tr!("Es para macOS.")),
        Kind::Android => Some(tr!("Es para Android.")),
        Kind::Archive => Some(tr!("Es un archivo comprimido: no se instala, se descomprime a mano.")),
        Kind::Side | Kind::Other => Some(tr!("No es un formato que Linux Store sepa instalar.")),
    };
    os.or_else(|| {
        let a = arch.filter(|a| *a != host.arch)?;
        // Un AppImage de 32 bits funciona casi siempre en un equipo de 64.
        (!(a == "x86" && host.arch == "x86_64" && kind == Kind::AppImage)).then(|| tr!("Es para procesadores {arch}.", arch = arch_label(a)))
    })
}

/// Orden entre los que sí valen: primero lo que no toca el sistema.
pub fn rank(kind: Kind, name: &str, arch: Option<&str>, host: Host) -> i32 {
    let base = match kind {
        Kind::AppImage => 0,
        Kind::Bundle => 10,
        _ => 20,
    };
    let w = words(name);
    let odd = w.iter().any(|w| matches!(w.as_str(), "debug" | "dbg" | "dbgsym" | "dbsym" | "dev" | "devel" | "symbols" | "cli" | "server" | "v3" | "v4"));
    base + if arch == Some(host.arch) { 0 } else { 3 } + if odd { 5 } else { 0 }
}

/// Lo que es de verdad, por sus primeros bytes. Los formatos sin una marca
/// al principio (dmg…) dan None.
pub fn sniff(b: &[u8]) -> Option<Kind> {
    match b {
        [0x7f, b'E', b'L', b'F', ..] => Some(if b.len() > 10 && &b[8..10] == b"AI" { Kind::AppImage } else { Kind::Other }),
        _ if b.starts_with(b"!<arch>\ndebian-binary") => Some(Kind::Deb),
        [0xed, 0xab, 0xee, 0xdb, ..] => Some(Kind::Rpm),
        _ if b.starts_with(b"flatpak\0") => Some(Kind::Bundle),
        [b'M', b'Z', ..] => Some(Kind::Windows),
        [b'P', b'K', 3, 4, ..] | [0x1f, 0x8b, ..] | [0x28, 0xb5, 0x2f, 0xfd, ..] | [0xfd, b'7', b'z', b'X', b'Z', ..] | [b'B', b'Z', b'h', ..] | [b'7', b'z', 0xbc, 0xaf, ..] => Some(Kind::Archive),
        [b'#', b'!', ..] => Some(Kind::Other),
        _ => None,
    }
}

/// Procesador de un ELF (AppImage), por su cabecera.
pub fn elf_arch(b: &[u8]) -> Option<&'static str> {
    if b.len() < 20 || &b[..4] != b"\x7fELF" {
        return None;
    }
    match u16::from_le_bytes([b[18], b[19]]) {
        0x3e => Some("x86_64"),
        0xb7 => Some("aarch64"),
        0x03 => Some("x86"),
        0x28 => Some("arm"),
        0xf3 => Some("riscv64"),
        _ => None,
    }
}

/// ¿El contenido cuadra con lo que dice el nombre?
pub fn matches_name(named: Kind, real: Option<Kind>) -> bool {
    match named {
        Kind::AppImage | Kind::Deb | Kind::Rpm | Kind::Bundle => real == Some(named),
        Kind::Pacman => real == Some(Kind::Archive),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ARCH: Host = Host { family: Family::Arch, arch: "x86_64", flatpak: true };
    const MINT: Host = Host { family: Family::Debian, arch: "x86_64", flatpak: false };

    fn fits(name: &str, h: Host) -> bool {
        why_not(shown_kind(name), arch_of(name), h).is_none()
    }

    #[test]
    fn que_vale_en_cada_equipo() {
        for n in ["LocalSend-1.19.1-linux-x86-64.AppImage", "nvim-linux-x86_64.appimage", "App.AppImage", "duckstation-x64.AppImage"] {
            assert!(fits(n, ARCH) && fits(n, MINT), "{n}");
        }
        assert!(fits("gh_2.108.0_linux_amd64.deb", MINT));
        assert!(!fits("gh_2.108.0_linux_amd64.deb", ARCH));
        assert!(!fits("gh_2.108.0_linux_386.deb", MINT), "32 bits");
        assert!(!fits("gh_2.108.0_linux_arm64.deb", MINT));
        assert!(!fits("LocalSend-1.19.1-linux-arm-64.deb", MINT));
        assert!(!fits("nvim-linux-arm64.appimage", ARCH));
        assert!(fits("yay-12-1-x86_64.pkg.tar.zst", ARCH) && !fits("yay-12-1-x86_64.pkg.tar.zst", MINT));
        assert!(fits("app.flatpak", ARCH) && !fits("app.flatpak", MINT));
        for n in ["x.exe", "x.dmg", "x.apk", "x-linux-x86_64.tar.gz", "x.sh", "x.AppImage.zsync", "x.src.rpm", "x-dbsym.ddeb", "SHA256SUMS"] {
            assert!(!fits(n, ARCH) && !fits(n, MINT), "{n}");
        }
    }

    #[test]
    fn sistema_de_los_comprimidos() {
        assert_eq!(shown_kind("cli-macos-arm-64.tar.gz"), Kind::Mac);
        assert_eq!(shown_kind("tool-darwin-amd64.tar.gz"), Kind::Mac, "darwin no es win");
        assert_eq!(shown_kind("nvim-win64.zip"), Kind::Windows);
        assert_eq!(shown_kind("tool-linux-amd64.tar.gz"), Kind::Archive);
    }

    #[test]
    fn contenido() {
        assert_eq!(sniff(b"\x7fELF\x02\x01\x01\x00AI\x02"), Some(Kind::AppImage));
        assert_eq!(sniff(b"\x7fELF\x02\x01\x01\x00\0\0\0"), Some(Kind::Other));
        assert_eq!(sniff(b"!<arch>\ndebian-binary   "), Some(Kind::Deb));
        assert_eq!(sniff(b"MZ\x90"), Some(Kind::Windows));
        assert!(!matches_name(Kind::AppImage, sniff(b"MZ\x90")));
        assert!(!matches_name(Kind::Deb, None));
        assert!(matches_name(Kind::Mac, None));
    }

    #[test]
    fn primero_lo_que_no_toca_el_sistema() {
        let r = |n: &str| rank(kind_of(n), n, arch_of(n), MINT);
        assert!(r("a-x86_64.AppImage") < r("a_amd64.deb"));
        assert!(r("a-x86_64.AppImage") < r("a-debug-x86_64.AppImage"));
    }

    #[test]
    fn enlaces_que_son_archivos() {
        assert!(looks_like_file("/a/b/App-1.0.AppImage"));
        assert!(looks_like_file("/dl/setup.exe"));
        assert!(!looks_like_file("/localsend/localsend"));
        assert!(!looks_like_file("/docs/README.md"));
    }
}
