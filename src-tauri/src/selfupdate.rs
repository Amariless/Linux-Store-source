//! Actualizaciones de la propia Linux Store desde las releases públicas de
//! GitHub. Solo se instala lo que esté firmado con la clave de `updater.pub`,
//! que va dentro del binario: sin firma válida no se toca nada. Mientras ese
//! archivo esté vacío, la comprobación está apagada y no se contacta a GitHub.

use base64::Engine;
use minisign_verify::{PublicKey, Signature};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Única dirección desde la que se aceptan actualizaciones.
pub const BASE: &str = "https://github.com/Amariless/Linux-Store/releases/";
/// Nombre anterior del repo de descargas. Las versiones hasta la 1.1.1 solo
/// aceptan este prefijo, así que `latest.json` lo sigue usando (GitHub redirige
/// al nombre nuevo). Se acepta también aquí.
pub const LEGACY_BASE: &str = "https://github.com/Amariless/Linux-Store-releases/releases/";

fn base_of(url: &str) -> Option<&'static str> {
    [BASE, LEGACY_BASE].into_iter().find(|b| url.starts_with(b))
}
pub const PUBKEY: &str = include_str!("../updater.pub");
/// El AppImage trae WebKit dentro: ronda los 80 MB.
const MAX_BINARY: u64 = 256 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub version: String,
    pub notes: String,
    url: String,
    signature: String,
}

#[derive(Serialize)]
pub struct AppUpdate {
    pub current: &'static str,
    pub version: String,
    pub notes: String,
}

/// Resultado de instalar: reemplazada (falta reiniciar) o, si la carpeta no
/// es del usuario, el comando para terminar con la copia ya verificada.
#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Installed {
    Restart,
    Command(String),
}

fn triple(v: &str) -> Option<[u64; 3]> {
    let mut it = v.strip_prefix('v').unwrap_or(v).split('.').map(|p| p.parse().ok());
    let t = [it.next()??, it.next()??, it.next()??];
    it.next().is_none().then_some(t)
}

pub fn newer(candidate: &str, current: &str) -> bool {
    matches!((triple(candidate), triple(current)), (Some(a), Some(b)) if a > b)
}

/// `latest.json`, con el mismo formato que el actualizador de Tauri.
pub fn parse(v: &serde_json::Value, platform: &str) -> Option<Release> {
    let s = |v: &serde_json::Value| v.as_str().map(String::from);
    let p = v.get("platforms")?.get(platform)?;
    let version = s(v.get("version")?)?;
    triple(&version)?;
    let url = s(p.get("url")?)?;
    // Nada de direcciones de fuera, ni de subir carpetas.
    if base_of(&url).is_none() || url.contains("..") {
        return None;
    }
    Some(Release {
        version: version.trim_start_matches('v').into(),
        notes: v.get("notes").and_then(s).unwrap_or_default().chars().take(2000).collect(),
        url,
        signature: s(p.get("signature")?)?,
    })
}

/// Cada forma de instalarla se actualiza con su propio archivo.
fn platform(appimage: bool) -> String {
    format!("linux-{}{}", std::env::consts::ARCH, if appimage { "-appimage" } else { "" })
}

/// Versión nueva publicada, si la hay.
pub fn check() -> Result<Option<Release>, String> {
    if PUBKEY.trim().is_empty() {
        return Ok(None);
    }
    let body = crate::http::get_bytes_from(&format!("{BASE}latest/download/latest.json"), BASE, 256 * 1024)?;
    let v = serde_json::from_slice(&body).map_err(|e| tr!("Respuesta inválida: {e}", e = e))?;
    Ok(parse(&v, &platform(crate::appimage::own().is_some())).filter(|r| newer(&r.version, env!("CARGO_PKG_VERSION"))))
}

/// Clave y firma van en base64 del texto de minisign (formato de Tauri).
pub fn verify(data: &[u8], signature: &str, pubkey: &str) -> Result<(), String> {
    let text = |b64: &str| {
        base64::engine::general_purpose::STANDARD
            .decode(b64.trim())
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
            .ok_or_else(|| tr!("La firma de la actualización no se puede leer."))
    };
    let bad = |_| tr!("La firma de la actualización no es válida: no se ha instalado nada.");
    let key = PublicKey::decode(&text(pubkey)?).map_err(bad)?;
    let sig = Signature::decode(&text(signature)?).map_err(bad)?;
    key.verify(data, &sig, false).map_err(bad)
}

/// Deja el binario (ya verificado) en `dir` y comprueba que arranca aquí y que
/// es la versión anunciada: así una versión vieja firmada no pasa por nueva.
fn stage(data: &[u8], dir: &Path, version: &str) -> Result<PathBuf, String> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let path = dir.join(".linux-store.new");
    let _ = std::fs::remove_file(&path);
    let write = || -> std::io::Result<()> {
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o755).open(&path)?;
        f.write_all(data)?;
        f.sync_all()
    };
    write().map_err(|e| tr!("No se pudo escribir en {dir}: {e}", dir = dir.display(), e = e))?;
    // Otro hilo que esté lanzando un proceso puede tener el archivo abierto un
    // instante («text file busy»): se reintenta.
    let mut out = Command::new(&path).arg("--version").output();
    for _ in 0..20 {
        if !matches!(&out, Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
        out = Command::new(&path).arg("--version").output();
    }
    let ok = out.as_ref().is_ok_and(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).trim() == format!("linux-store {version}"));
    if !ok {
        let _ = std::fs::remove_file(&path);
        return Err(tr!("La versión nueva no arranca en este equipo. Se conserva la actual."));
    }
    Ok(path)
}

fn quote(p: &Path) -> String {
    format!("'{}'", p.display().to_string().replace('\'', r"'\''"))
}

fn apply(data: &[u8], r: &Release, pubkey: &str, exe: &Path, fallback: &Path) -> Result<Installed, String> {
    verify(data, &r.signature, pubkey)?;
    let dir = exe.parent().ok_or_else(|| tr!("Ruta de instalación inválida"))?;
    let probe = dir.join(".linux-store.probe");
    let writable = std::fs::write(&probe, b"").is_ok();
    let _ = std::fs::remove_file(&probe);
    if writable {
        let new = stage(data, dir, &r.version)?;
        // Un cambio de nombre es atómico: nunca queda un binario a medias.
        std::fs::rename(&new, exe).map_err(|e| tr!("No se pudo reemplazar {path}: {e}", path = exe.display(), e = e))?;
        return Ok(Installed::Restart);
    }
    std::fs::create_dir_all(fallback).map_err(|e| e.to_string())?;
    let new = stage(data, fallback, &r.version)?;
    Ok(Installed::Command(format!("sudo install -m755 {} {}", quote(&new), quote(exe))))
}

pub fn install() -> Result<Installed, String> {
    let r = check()?.ok_or_else(|| tr!("Ya tienes la última versión."))?;
    let base = base_of(&r.url).ok_or_else(|| tr!("URL no permitida: {url}", url = r.url))?;
    let data = crate::http::get_bytes_from(&r.url, base, MAX_BINARY)?;
    let exe = match crate::appimage::own() {
        Some(p) => p,
        None => std::env::current_exe().map_err(|e| e.to_string())?,
    };
    apply(&data, &r, PUBKEY, &exe, &crate::paths::cache_dir().join("update"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // Clave de usar y tirar, solo para estas pruebas.
    const KEY: &str = include_str!("../tests/update/test.pub");
    const SIG: &str = include_str!("../tests/update/app.sig");
    const APP: &[u8] = include_bytes!("../tests/update/app");

    fn release(version: &str) -> Release {
        Release { version: version.into(), notes: String::new(), url: String::new(), signature: SIG.into() }
    }
    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ls-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn compara_versiones() {
        assert!(newer("1.10.0", "1.9.9") && newer("v2.0.0", "1.9.9"));
        assert!(!newer("1.1.0", "1.1.0") && !newer("1.0.9", "1.1.0") && !newer("basura", "1.0.0") && !newer("1.2", "1.0.0"));
    }

    #[test]
    fn solo_acepta_archivos_del_repo() {
        let m = |url: &str| json!({"version":"1.2.0","platforms":{"linux-x86_64":{"signature":"x","url":url}}});
        assert!(parse(&m(&format!("{BASE}download/v1.2.0/linux-store")), "linux-x86_64").is_some());
        assert!(parse(&m("https://evil.com/linux-store"), "linux-x86_64").is_none());
        assert!(parse(&m(&format!("{BASE}../../../otro/repo")), "linux-x86_64").is_none());
        assert!(parse(&m(&format!("{BASE}download/v1.2.0/linux-store")), "linux-aarch64").is_none());
    }

    #[test]
    fn firma_valida_reemplaza_y_alterada_no() {
        let d = tmp("firma");
        let exe = d.join("linux-store");
        std::fs::write(&exe, b"vieja").unwrap();
        let mut bad = APP.to_vec();
        bad.push(b'\n');
        assert!(apply(&bad, &release("9.9.9"), KEY, &exe, &d).is_err());
        assert_eq!(std::fs::read(&exe).unwrap(), b"vieja");
        // Firmada, pero no es la versión anunciada (intento de degradar).
        assert!(apply(APP, &release("9.9.10"), KEY, &exe, &d).is_err());
        assert_eq!(std::fs::read(&exe).unwrap(), b"vieja");
        assert_eq!(apply(APP, &release("9.9.9"), KEY, &exe, &d), Ok(Installed::Restart));
        assert_eq!(std::fs::read(&exe).unwrap(), APP);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn carpeta_de_solo_lectura_da_un_comando() {
        use std::os::unix::fs::PermissionsExt;
        let d = tmp("ro");
        let ro = d.join("con espacio");
        std::fs::create_dir_all(&ro).unwrap();
        std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o555)).unwrap();
        let r = apply(APP, &release("9.9.9"), KEY, &ro.join("linux-store"), &d.join("cache"));
        std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o755)).unwrap();
        let Ok(Installed::Command(c)) = r else { panic!("{r:?}") };
        assert!(c.starts_with("sudo install -m755 '") && c.ends_with("con espacio/linux-store'"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Lo ejecuta scripts/release.sh antes de publicar: la release preparada
    /// en LS_RELEASE_DIR se instala bien con la clave que lleva la app.
    #[test]
    #[ignore]
    fn release_preparada() {
        let dir = PathBuf::from(std::env::var("LS_RELEASE_DIR").unwrap());
        let v = serde_json::from_slice(&std::fs::read(dir.join("latest.json")).unwrap()).unwrap();
        let d = tmp("release");
        let exe = d.join("linux-store");
        for platform in ["linux-x86_64", "linux-x86_64-appimage"] {
            let r = parse(&v, platform).unwrap_or_else(|| panic!("latest.json no trae {platform}"));
            let data = std::fs::read(dir.join(r.url.rsplit('/').next().unwrap())).unwrap();
            std::fs::write(&exe, b"vieja").unwrap();
            assert_eq!(apply(&data, &r, PUBKEY, &exe, &d), Ok(Installed::Restart));
            assert_eq!(std::fs::read(&exe).unwrap(), data);
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
