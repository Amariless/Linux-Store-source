//! Instalar paquetes descargados a mano (`.flatpakref`, `.pkg.tar.zst`,
//! `.rpm`), siempre con el gestor de la distro y solo si su firma se puede
//! comprobar. Los `.deb` y los `.flatpak` sueltos no traen una firma
//! comprobable: se explican y no se instalan.

use crate::exec::{run_capture, system_bin, CommandSpec};
use crate::model::FlatpakScope;
use base64::Engine;
use serde::Serialize;
use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;

#[derive(Serialize, Clone, Debug, Default)]
pub struct LocalPackage {
    pub path: String,
    pub file_name: String,
    /// «flatpakref», «pacman», «rpm», «deb» o «flatpak-bundle».
    pub kind: &'static str,
    /// Fuente que lo instalaría (flatpak, pacman, dnf).
    pub source: Option<String>,
    /// Nombre del paquete o id de la app.
    pub id: String,
    pub name: String,
    pub version: String,
    pub summary: String,
    pub size: u64,
    pub installed_size: Option<u64>,
    /// De dónde viene (repositorio, web).
    pub origin: Option<String>,
    /// Claves con las que se comprueba la firma.
    pub keys: Vec<String>,
    /// Cómo se comprueba.
    pub signing: String,
    /// La app está en Flathub: mejor instalarla desde su ficha.
    pub flathub_id: Option<String>,
    /// Por qué no se puede instalar (None = se puede).
    pub problem: Option<String>,
}

/// Tipo por la extensión.
pub fn kind_of(path: &str) -> Option<&'static str> {
    let l = path.to_ascii_lowercase();
    if l.ends_with(".flatpakref") {
        Some("flatpakref")
    } else if l.ends_with(".flatpak") {
        Some("flatpak-bundle")
    } else if [".pkg.tar.zst", ".pkg.tar.xz", ".pkg.tar.gz", ".pkg.tar", ".pacman"].iter().any(|e| l.ends_with(e)) {
        Some("pacman")
    } else if l.ends_with(".rpm") {
        Some("rpm")
    } else if l.ends_with(".deb") {
        Some("deb")
    } else {
        None
    }
}

fn ini(text: &str, group: &str) -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    let mut inside = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line == format!("[{group}]");
        } else if inside && !line.starts_with('#') {
            if let Some((k, v)) = line.split_once('=') {
                m.insert(k.trim().to_string(), v.trim().to_string());
            }
        }
    }
    m
}

fn clean(v: &str) -> String {
    v.chars().filter(|c| !c.is_control()).take(300).collect::<String>().trim().to_string()
}

fn host(url: &str) -> Option<String> {
    let h = url.strip_prefix("https://")?.split('/').next()?;
    Some(h.chars().filter(|c| c.is_ascii_alphanumeric() || "-.:".contains(*c)).collect())
}

// ---------- .flatpakref ----------

pub fn parse_flatpakref(text: &str) -> LocalPackage {
    let r = ini(text, "Flatpak Ref");
    let id = r.get("Name").cloned().unwrap_or_default();
    let url = r.get("Url").cloned().unwrap_or_default();
    let mut p = LocalPackage {
        kind: "flatpakref",
        source: Some("flatpak".into()),
        name: clean(r.get("Title").unwrap_or(&id)),
        version: clean(r.get("Branch").map(String::as_str).unwrap_or("stable")),
        summary: clean(r.get("Comment").map(String::as_str).unwrap_or("")),
        origin: host(&url),
        signing: tr!("Flatpak comprueba la firma GPG de todo lo que descarga con la clave que trae el archivo."),
        id: id.clone(),
        ..Default::default()
    };
    let key = r.get("GPGKey").and_then(|k| base64::engine::general_purpose::STANDARD.decode(k.split_whitespace().collect::<String>()).ok());
    p.keys = key.as_deref().map(crate::pgp::key_fingerprints).unwrap_or_default().iter().map(|f| crate::pgp::pretty(f)).collect();
    p.problem = if !crate::exec::valid_flatpak_id(&id) {
        Some(tr!("El archivo no indica una app válida."))
    } else if !url.starts_with("https://") {
        Some(tr!("El repositorio no usa HTTPS: no se instala."))
    } else if p.keys.is_empty() {
        Some(tr!("El archivo no trae una clave GPG: Flatpak no podría comprobar la firma."))
    } else if r.get("IsRuntime").is_some_and(|v| v == "true") {
        Some(tr!("Es un runtime, no una app: se instala solo cuando una app lo necesita."))
    } else {
        None
    };
    p
}

// ---------- paquete de pacman ----------

/// .PKGINFO de un paquete (va al principio del tar).
fn pkginfo(path: &Path) -> Option<BTreeMap<String, String>> {
    let f = std::fs::File::open(path).ok()?;
    let mut magic = [0u8; 6];
    std::fs::File::open(path).ok()?.read_exact(&mut magic).ok()?;
    let mut r: Box<dyn Read> = match magic {
        [0x28, 0xb5, 0x2f, 0xfd, ..] => Box::new(ruzstd::decoding::StreamingDecoder::new(std::io::BufReader::new(f)).ok()?),
        [0x1f, 0x8b, ..] => Box::new(flate2::read::GzDecoder::new(f)),
        [0xfd, b'7', b'z', b'X', b'Z', 0] => Box::new(lzma_rust2::XzReader::new(std::io::BufReader::new(f), false)),
        _ => Box::new(f),
    };
    // makepkg la pone al principio del tar; electron-builder, tras unos iconos.
    let mut left: u64 = 64 << 20;
    for _ in 0..200 {
        let mut hdr = [0u8; 512];
        r.read_exact(&mut hdr).ok()?;
        let name = String::from_utf8_lossy(&hdr[..hdr[..100].iter().position(|&b| b == 0).unwrap_or(100)]).into_owned();
        let size_s = String::from_utf8_lossy(&hdr[124..136]).trim_matches(|c: char| c == '\0' || c.is_whitespace()).to_string();
        let size = usize::from_str_radix(&size_s, 8).ok()?;
        if size > 1 << 20 {
            let skip = size.div_ceil(512) as u64 * 512;
            left = left.checked_sub(skip)?;
            std::io::copy(&mut r.by_ref().take(skip), &mut std::io::sink()).ok()?;
            continue;
        }
        let mut data = vec![0u8; size.div_ceil(512) * 512];
        r.read_exact(&mut data).ok()?;
        if name == ".PKGINFO" {
            let mut m = BTreeMap::new();
            for l in String::from_utf8_lossy(&data[..size]).lines() {
                if let Some((k, v)) = l.split_once(" = ") {
                    m.entry(k.trim().to_string()).or_insert_with(|| v.trim().to_string());
                }
            }
            return Some(m);
        }
    }
    None
}

/// «nombre-1.2-1-x86_64.pkg.tar.zst» → (nombre, 1.2-1).
fn pacman_name_from_file(file: &str) -> (String, String) {
    let stem = file.split(".pkg.tar").next().unwrap_or(file);
    let parts: Vec<&str> = stem.rsplitn(4, '-').collect();
    if parts.len() == 4 {
        (parts[3].to_string(), format!("{}-{}", parts[2], parts[1]))
    } else {
        (stem.to_string(), String::new())
    }
}

fn inspect_pacman(path: &Path, p: &mut LocalPackage) {
    let (n, v) = pacman_name_from_file(&p.file_name);
    let info = pkginfo(path).unwrap_or_default();
    p.id = info.get("pkgname").cloned().unwrap_or(n);
    p.name = p.id.clone();
    p.version = info.get("pkgver").cloned().unwrap_or(v);
    p.summary = clean(info.get("pkgdesc").map(String::as_str).unwrap_or(""));
    p.installed_size = info.get("size").and_then(|s| s.parse().ok());
    p.origin = info.get("packager").map(|s| clean(s)).filter(|s| !s.is_empty() && s != "Unknown Packager");
    p.source = Some("pacman".into());
    p.signing = tr!("pacman comprueba la firma con las claves de tu sistema (las mismas que para los repositorios).");
    let sig = std::fs::read(format!("{}.sig", path.display())).ok().filter(|s| s.len() < 64 * 1024);
    p.keys = sig.as_deref().and_then(crate::pgp::signature_issuer).map(|k| crate::pgp::pretty(&k)).into_iter().collect();
    let pm = crate::sources::pacman::Pacman::new();
    p.problem = if system_bin("pacman").is_none() {
        Some(tr!("Es un paquete de Arch Linux y esta distro no usa pacman."))
    } else if !crate::exec::valid_pacman_name(&p.id) {
        Some(tr!("El paquete no tiene un nombre válido."))
    } else if sig.is_none() {
        Some(tr!(
            "No trae firma: falta «{file}.sig» junto al archivo. Los paquetes del AUR o compilados por ti no van firmados; instálalos con tu herramienta habitual.",
            file = p.file_name
        ))
    } else {
        pm.local_siglevel_problem()
    };
}

// ---------- .rpm ----------

/// Salida de `rpm -K`: ¿firmas comprobadas con una clave conocida?
pub fn rpm_signature_ok(out: &str) -> bool {
    out.lines().any(|l| l.contains(" signatures OK") || l.contains(" pgp ") && l.trim_end().ends_with("OK") && !l.contains("NOT OK"))
}

/// «RSA/SHA256, mar 03 dic 2024, Key ID 809a8d7ceb10b464» → 809A8D7CEB10B464.
pub fn rpm_key_id(s: &str) -> Option<String> {
    let i = s.find("Key ID ")?;
    let id: String = s[i + 7..].chars().take_while(|c| c.is_ascii_hexdigit()).collect();
    (id.len() >= 8).then(|| id.to_ascii_uppercase())
}

/// El gestor que instala los .rpm aquí. En openSUSE también se puede tener
/// dnf, pero el suyo es zypper.
fn rpm_manager() -> Option<(&'static str, String)> {
    [("zypper", "zypper"), ("dnf", "dnf"), ("dnf", "dnf5")].into_iter().find_map(|(m, b)| Some((m, system_bin(b)?)))
}

fn inspect_rpm(path: &Path, p: &mut LocalPackage) {
    let manager = rpm_manager();
    p.source = Some(manager.as_ref().map_or("dnf", |m| m.0).into());
    p.signing = tr!("rpm comprueba la firma con las claves que ya tienes importadas (las de tus repositorios).");
    let Some(rpm) = system_bin("rpm") else {
        p.problem = Some(tr!("Es un paquete .rpm (Fedora, openSUSE…) y esta distro no lo usa."));
        return;
    };
    let fp = path.to_string_lossy().into_owned();
    let qf = "%{NAME}\\t%{EPOCHNUM}:%{VERSION}-%{RELEASE}\\t%{SIZE}\\t%{SUMMARY}\\t%{URL}\\t%{SIGPGP:pgpsig}%{RSAHEADER:pgpsig}\\n";
    if let Ok((0, out, _)) = run_capture(&CommandSpec::new(rpm.clone(), &["-qp", "--qf", qf, "--", &fp])) {
        let t: Vec<&str> = out.lines().next().unwrap_or("").split('\t').collect();
        p.id = t.first().map(|s| clean(s)).unwrap_or_default();
        p.name = p.id.clone();
        p.version = t.get(1).map(|v| clean(v.trim_start_matches("0:"))).unwrap_or_default();
        p.installed_size = t.get(2).and_then(|s| s.parse().ok());
        p.summary = t.get(3).map(|s| clean(s)).unwrap_or_default();
        p.origin = t.get(4).and_then(|u| host(u).or_else(|| u.strip_prefix("http://").map(|x| clean(x.split('/').next().unwrap_or("")))));
        p.keys = t.get(5).and_then(|s| rpm_key_id(s)).into_iter().collect();
    }
    let checked = run_capture(&CommandSpec::new(rpm, &["-K", "--", &fp])).map(|(_, o, e)| format!("{o}{e}")).unwrap_or_default();
    p.problem = if manager.is_none() {
        Some(tr!("Este .rpm es para Fedora u openSUSE; en esta distro no se puede instalar."))
    } else if !crate::exec::valid_rpm_name(&p.id) {
        Some(tr!("No se pudo leer el paquete."))
    } else if !rpm_signature_ok(&checked) {
        Some(if p.keys.is_empty() {
            tr!("No está firmado: rpm no puede comprobar de dónde viene, así que no se instala.")
        } else {
            tr!("Está firmado con una clave que tu sistema no conoce. Si confías en quien lo publica, importa su clave con «rpm --import» y vuelve a intentarlo.")
        })
    } else {
        None
    };
}

// ---------- .deb ----------

/// Datos del paquete, si está dpkg-deb (en Debian y derivadas). Solo lee.
fn inspect_deb(path: &Path, p: &mut LocalPackage) {
    let Some(bin) = system_bin("dpkg-deb") else { return };
    let fp = path.to_string_lossy().into_owned();
    let Ok((0, out, _)) = run_capture(&CommandSpec::new(bin, &["-f", &fp, "Package", "Version", "Maintainer", "Installed-Size", "Description"])) else { return };
    let f: BTreeMap<&str, &str> = out.lines().filter(|l| !l.starts_with(' ')).filter_map(|l| l.split_once(": ")).collect();
    let get = |k: &str| clean(f.get(k).copied().unwrap_or(""));
    if !get("Package").is_empty() {
        p.id = get("Package");
        p.name = p.id.clone();
    }
    p.version = get("Version");
    p.summary = get("Description");
    p.origin = Some(get("Maintainer")).filter(|s| !s.is_empty());
    p.installed_size = get("Installed-Size").parse::<u64>().ok().map(|k| k * 1024);
    p.source = Some("apt".into());
}

// ---------- Revisión ----------

/// Revisa un paquete descargado. `in_flathub` dice si un id está en el
/// catálogo de Flathub (entonces se instala desde allí).
pub fn inspect(path: &str, in_flathub: impl Fn(&str) -> bool) -> Result<LocalPackage, String> {
    let fp = Path::new(path);
    let meta = std::fs::metadata(fp).map_err(|e| tr!("No se puede leer el archivo: {e}", e = e))?;
    if !fp.is_absolute() || !meta.is_file() {
        return Err(tr!("Elige un archivo."));
    }
    let kind = kind_of(path).ok_or_else(|| tr!("No es un tipo de paquete que se pueda instalar."))?;
    let file_name = fp.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut p = match kind {
        "flatpakref" => {
            if meta.len() > 256 * 1024 {
                return Err(tr!("El archivo .flatpakref es demasiado grande."));
            }
            let mut p = parse_flatpakref(&std::fs::read_to_string(fp).map_err(|e| e.to_string())?);
            let flathub = p.origin.as_deref() == Some("dl.flathub.org");
            if flathub && in_flathub(&p.id) {
                p.flathub_id = Some(p.id.clone());
            }
            p
        }
        _ => LocalPackage { kind, ..Default::default() },
    };
    p.path = path.to_string();
    p.size = meta.len();
    p.file_name = file_name.clone();
    match kind {
        "pacman" => inspect_pacman(fp, &mut p),
        "rpm" => inspect_rpm(fp, &mut p),
        "deb" => {
            p.name = file_name.split('_').next().unwrap_or(&file_name).to_string();
            inspect_deb(fp, &mut p);
            p.problem = Some(tr!(
                "Los paquetes .deb sueltos casi nunca traen una firma comprobable (apt solo verifica los repositorios), así que Linux Store no los instala. Busca la app en Flathub o en los repositorios de tu distro."
            ));
        }
        "flatpak-bundle" => {
            p.name = file_name.trim_end_matches(".flatpak").to_string();
            p.problem = Some(tr!("Los paquetes .flatpak sueltos no traen una firma comprobable. Si la app tiene un .flatpakref o está en Flathub, usa eso."));
        }
        _ => {}
    }
    if p.name.is_empty() {
        p.name = file_name;
    }
    Ok(p)
}

/// Pasos para instalarlo (solo si la revisión no encontró problemas).
pub fn install_steps(p: &LocalPackage, scope: FlatpakScope) -> Result<Vec<CommandSpec>, String> {
    if let Some(e) = &p.problem {
        return Err(e.clone());
    }
    match p.kind {
        "flatpakref" => Ok(vec![crate::sources::flatpak::Flatpak::new().install_ref_step(scope, &p.path)?]),
        "pacman" => Ok(vec![crate::sources::pacman::Pacman::new().local_install_step(&p.path)?]),
        "rpm" if p.source.as_deref() == Some("zypper") => Ok(vec![crate::sources::zypper::Zypper::new().local_install_step(&p.path)?]),
        "rpm" => Ok(vec![crate::sources::dnf::Dnf::new().local_install_step(&p.path)?]),
        _ => Err(tr!("Este tipo de paquete no se puede instalar.")),
    }
}

/// Pasos para instalar un paquete **sin firma comprobable** bajado desde la
/// pestaña GitHub, cuando quien usa la tienda lo ha aceptado tras ver el
/// aviso. Es la única excepción a la regla de las firmas: un archivo suelto
/// abierto a mano sigue pasando por `install_steps`.
pub fn unsigned_steps(p: &LocalPackage) -> Result<Vec<CommandSpec>, String> {
    let bad = || tr!("El paquete no tiene un nombre válido.");
    let bin = |n: &str| system_bin(n).ok_or_else(|| tr!("Este paquete no se puede instalar."));
    Ok(vec![match p.kind {
        "deb" if !crate::exec::valid_deb_name(&p.id) => return Err(bad()),
        "deb" => build_deb(&bin("apt-get")?, &p.path),
        "rpm" if !crate::exec::valid_rpm_name(&p.id) => return Err(bad()),
        // Si la firma sí se pudo comprobar, que dnf la exija.
        "rpm" if p.problem.is_none() => return install_steps(p, FlatpakScope::User),
        "rpm" => match rpm_manager() {
            Some(("zypper", bin)) => crate::sources::zypper::build_unsigned_install(&bin, &p.path),
            Some((_, bin)) => build_unsigned_rpm(&bin, &p.path),
            None => return Err(tr!("Este paquete no se puede instalar.")),
        },
        "pacman" if !crate::exec::valid_pacman_name(&p.id) => return Err(bad()),
        // pacman decide según su propia configuración (LocalFileSigLevel).
        "pacman" => crate::sources::pacman::build_local_install(&bin("pacman")?, &p.path),
        "flatpak-bundle" => build_bundle(&bin("flatpak")?, &p.path),
        _ => return Err(tr!("Este tipo de paquete no se puede instalar.")),
    }])
}

/// Sin quitar nada: si el paquete choca con algo del sistema, apt se niega.
fn build_deb(bin: &str, path: &str) -> CommandSpec {
    crate::sources::apt::build_local_install(bin, path)
}

fn build_unsigned_rpm(bin: &str, path: &str) -> CommandSpec {
    CommandSpec::new(bin, &["install", "-y", "--setopt=localpkg_gpgcheck=0", path]).root()
}

/// Solo para el usuario: no hace falta ser administrador.
fn build_bundle(bin: &str, path: &str) -> CommandSpec {
    CommandSpec::new(bin, &["install", "--user", "-y", "--noninteractive", "--bundle", path])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tipos() {
        assert_eq!(kind_of("/a/Zed.flatpakref"), Some("flatpakref"));
        assert_eq!(kind_of("/a/yay-12.4-1-x86_64.pkg.tar.zst"), Some("pacman"));
        assert_eq!(kind_of("/a/x.rpm"), Some("rpm"));
        assert_eq!(kind_of("/a/x.deb"), Some("deb"));
        assert_eq!(kind_of("/a/x.AppImage"), None);
    }

    #[test]
    fn nombre_de_paquete_pacman() {
        assert_eq!(pacman_name_from_file("visual-studio-code-bin-1.96.2-1-x86_64.pkg.tar.zst"), ("visual-studio-code-bin".into(), "1.96.2-1".into()));
    }

    #[test]
    fn flatpakref() {
        let key = base64::engine::general_purpose::STANDARD.encode(b"no es una clave");
        let p = parse_flatpakref(&format!("[Flatpak Ref]\nName=org.gimp.GIMP\nBranch=stable\nTitle=GIMP\nUrl=https://dl.flathub.org/repo/\nGPGKey={key}\n"));
        assert_eq!((p.id.as_str(), p.name.as_str(), p.origin.as_deref()), ("org.gimp.GIMP", "GIMP", Some("dl.flathub.org")));
        assert!(p.problem.is_some(), "sin clave válida no se instala");
        let p = parse_flatpakref("[Flatpak Ref]\nName=org.x.App\nUrl=http://repo.example/\n");
        assert!(p.problem.unwrap().contains("HTTPS"));
    }

    #[test]
    fn firmas_rpm() {
        assert!(rpm_signature_ok("/tmp/a.rpm: digests signatures OK\n"));
        assert!(!rpm_signature_ok("/tmp/a.rpm: digests SIGNATURES NOT OK\n"));
        assert!(!rpm_signature_ok("/tmp/a.rpm: digests OK\n"));
        assert_eq!(rpm_key_id("RSA/SHA256, Tue Dec  3 2024, Key ID 809a8d7ceb10b464").as_deref(), Some("809A8D7CEB10B464"));
    }

    #[test]
    fn comandos() {
        assert_eq!(
            crate::sources::pacman::build_local_install("/usr/bin/pacman", "/home/a/x.pkg.tar.zst").argv(),
            ["/usr/bin/pkexec", "/usr/bin/pacman", "-U", "--noconfirm", "--noprogressbar", "--", "/home/a/x.pkg.tar.zst"]
        );
        assert_eq!(
            crate::sources::dnf::build_local_install("/usr/bin/dnf", "/home/a/x.rpm").argv(),
            ["/usr/bin/pkexec", "/usr/bin/dnf", "install", "-y", "--setopt=localpkg_gpgcheck=1", "/home/a/x.rpm"]
        );
        assert_eq!(
            crate::sources::flatpak::build_install_ref("/usr/bin/flatpak", FlatpakScope::User, "/home/a/x.flatpakref").argv(),
            ["/usr/bin/flatpak", "install", "--user", "-y", "--noninteractive", "--from", "/home/a/x.flatpakref"]
        );
    }

    #[test]
    fn comandos_sin_firma() {
        let deb = build_deb("/usr/bin/apt-get", "/home/a/x.deb").argv();
        assert!(deb.contains(&"--no-remove".to_string()) && deb.ends_with(&["--".into(), "/home/a/x.deb".into()]), "{deb:?}");
        assert_eq!(build_unsigned_rpm("/usr/bin/dnf", "/a/x.rpm").argv(), ["/usr/bin/pkexec", "/usr/bin/dnf", "install", "-y", "--setopt=localpkg_gpgcheck=0", "/a/x.rpm"]);
        assert_eq!(build_bundle("/usr/bin/flatpak", "/a/x.flatpak").argv(), ["/usr/bin/flatpak", "install", "--user", "-y", "--noninteractive", "--bundle", "/a/x.flatpak"]);
        let raro = LocalPackage { kind: "deb", id: "-o".into(), path: "/a/x.deb".into(), ..Default::default() };
        assert!(unsigned_steps(&raro).is_err());
    }

    /// LS_FILE=/ruta/paquete cargo test -- --ignored un_paquete --nocapture
    #[test]
    #[ignore]
    fn un_paquete() {
        let p = inspect(&std::env::var("LS_FILE").unwrap(), |_| false).unwrap();
        println!("{p:#?}\n{:?}", unsigned_steps(&p).map(|s| s[0].argv()));
    }

    #[test]
    #[ignore]
    fn paquetes_reales() {
        for e in std::fs::read_dir("/var/cache/pacman/pkg").unwrap().flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if (n.starts_with("nano-") || n.starts_with("less-")) && kind_of(&n).is_some() {
                let p = inspect(&e.path().to_string_lossy(), |_| false).unwrap();
                println!("{} {} {} {:?} claves={:?} problema={:?}", p.id, p.version, p.summary, p.installed_size, p.keys, p.problem);
            }
        }
    }
}
