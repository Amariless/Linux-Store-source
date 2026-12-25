//! Protocolo `media://`: iconos y capturas pasan por el backend. Así el
//! WebView nunca contacta con terceros (ni cookies ni referer), las URLs se
//! validan y las imágenes quedan en caché local.
//!
//! Formato: media://localhost/u/<url en base64url>  (remota, solo https)
//!          media://localhost/f/<ruta en base64url> (local, solo en raíces permitidas)

use crate::keep::Hold;
use crate::http;
use base64::Engine;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, OnceLock};

pub fn sniff(b: &[u8]) -> &'static str {
    match b {
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [0xFF, 0xD8, 0xFF, ..] => "image/jpeg",
        [b'G', b'I', b'F', ..] => "image/gif",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        [0xFF, 0x0A, ..] | [0, 0, 0, 0x0C, b'J', b'X', b'L', b' ', ..] => "image/jxl",
        _ if b.iter().take(512).any(|&c| c == b'<') && String::from_utf8_lossy(&b[..b.len().min(512)]).contains("<svg") => "image/svg+xml",
        _ => "application/octet-stream",
    }
}

pub fn decode_b64(s: &str) -> Option<String> {
    let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(s.trim_end_matches('=')).ok()?;
    String::from_utf8(raw).ok()
}

/// ¿Se puede servir este archivo local? Debe estar (tras resolver enlaces)
/// dentro de una de las raíces de iconos y ser una imagen.
pub fn local_allowed(path: &str, roots: &[PathBuf]) -> Option<PathBuf> {
    let p = Path::new(path);
    if !p.is_absolute() {
        return None;
    }
    let canon = p.canonicalize().ok()?;
    let ext = canon.extension()?.to_str()?.to_ascii_lowercase();
    if !matches!(ext.as_str(), "png" | "svg" | "jxl" | "jpg" | "jpeg" | "webp" | "gif" | "xpm") {
        return None;
    }
    roots
        .iter()
        .filter_map(|r| r.canonicalize().ok())
        .any(|r| canon.starts_with(&r))
        .then_some(canon)
}

fn cache_path(url: &str) -> PathBuf {
    let dir = crate::paths::cache_dir().join("media");
    let _ = std::fs::create_dir_all(&dir);
    dir.join(sha1_smol::Sha1::from(url).digest().to_string())
}

/// Descargas en curso: si dos peticiones piden la misma URL (la precarga y
/// la tarjeta, por ejemplo) la segunda espera a la primera en vez de
/// descargarla otra vez.
fn inflight() -> &'static (Mutex<HashSet<String>>, Condvar) {
    static I: OnceLock<(Mutex<HashSet<String>>, Condvar)> = OnceLock::new();
    I.get_or_init(Default::default)
}

/// Imagen remota desde la caché de disco o la red. La URL ya está validada.
fn remote(url: &str) -> Option<(Vec<u8>, String)> {
    let cp = cache_path(url);
    let (lock, cv) = inflight();
    {
        let mut set = lock.hold();
        while set.contains(url) {
            set = cv.wait(set).unwrap_or_else(|e| e.into_inner());
        }
        if let Ok(b) = std::fs::read(&cp) {
            touch(&cp);
            let ct = sniff(&b).to_string();
            return Some((b, ct));
        }
        set.insert(url.to_string());
    }
    let r = http::get_image(url).ok();
    if let Some((b, _)) = r.as_ref().filter(|_| !crate::curseforge::no_copies(url)) {
        // Escritura atómica: nadie lee nunca un archivo a medias.
        let tmp = cp.with_extension("part");
        if std::fs::write(&tmp, b).is_ok() {
            let _ = std::fs::rename(&tmp, &cp);
        }
    }
    lock.hold().remove(url);
    cv.notify_all();
    r
}

/// Descarga a la caché, en segundo plano y de 4 en 4, las imágenes que la
/// interfaz va a pedir enseguida (capturas de una ficha, iconos populares).
pub fn prefetch(urls: Vec<String>) {
    if urls.is_empty() {
        return;
    }
    let queue = std::sync::Arc::new(Mutex::new(urls));
    for _ in 0..4 {
        let q = queue.clone();
        std::thread::spawn(move || loop {
            let Some(u) = q.hold().pop() else { break };
            if http::https_host(&u).is_some() && !cache_path(&u).exists() {
                let _ = remote(&u);
            }
        });
    }
}

/// Mantiene la caché de imágenes acotada: borra lo que lleva más de
/// `max_days` sin usarse y, si aun así pasa de `max_bytes`, lo más antiguo.
/// Devuelve (archivos borrados, bytes que quedan).
/// Lo que se sigue viendo no caduca: la limpieza borra por antigüedad
/// (fecha de modificación). Como mucho una escritura al día por imagen.
fn touch(p: &Path) {
    let now = std::time::SystemTime::now();
    let stale = std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| now.duration_since(t).ok()).is_some_and(|d| d.as_secs() > 86400);
    if stale {
        if let Ok(f) = std::fs::File::options().append(true).open(p) {
            let _ = f.set_modified(now);
        }
    }
}

pub fn prune(max_bytes: u64, max_days: u64) -> (usize, u64) {
    let dir = crate::paths::cache_dir().join("media");
    let Ok(rd) = std::fs::read_dir(&dir) else { return (0, 0) };
    let now = std::time::SystemTime::now();
    let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = rd
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            m.is_file().then(|| (m.modified().unwrap_or(now), m.len(), e.path()))
        })
        .collect();
    files.sort_by_key(|f| f.0);
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    let mut removed = 0;
    for (t, len, p) in files {
        let old = now.duration_since(t).map(|d| d.as_secs() > max_days * 86400).unwrap_or(false);
        // Restos de descargas cortadas.
        let partial = p.extension().is_some_and(|e| e == "part");
        if (old || total > max_bytes || partial) && std::fs::remove_file(&p).is_ok() {
            total = total.saturating_sub(len);
            removed += 1;
        }
    }
    (removed, total)
}

/// Iconos sueltos que se pueden servir aunque no estén en las raíces de
/// iconos (los de tus apps, p. ej. junto a un AppImage). Rutas exactas.
fn extra_files() -> &'static Mutex<HashSet<PathBuf>> {
    static F: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();
    F.get_or_init(Default::default)
}

pub fn allow_files(paths: impl Iterator<Item = String>) {
    let mut set = extra_files().hold();
    set.extend(paths.filter_map(|p| Path::new(&p).canonicalize().ok()));
}

/// Devuelve (bytes, content-type) o None (404).
pub fn serve(path: &str, url_allowed: impl Fn(&str) -> bool) -> Option<(Vec<u8>, String)> {
    let path = path.trim_start_matches('/');
    let (kind, payload) = path.split_once('/')?;
    let target = decode_b64(payload)?;
    match kind {
        "u" => {
            if http::https_host(&target).is_none() || !url_allowed(&target) {
                return None;
            }
            remote(&target)
        }
        "f" => {
            let p = local_allowed(&target, &crate::appstream::icon_roots()).or_else(|| {
                let c = Path::new(&target).canonicalize().ok()?;
                let ext = c.extension()?.to_str()?.to_ascii_lowercase();
                (matches!(ext.as_str(), "png" | "svg" | "jpg" | "jpeg" | "webp" | "gif" | "jxl" | "xpm") && extra_files().hold().contains(&c)).then_some(c)
            })?;
            let b = std::fs::read(&p).ok()?;
            if b.len() as u64 > http::MAX_IMAGE {
                return None;
            }
            let ct = sniff(&b).to_string();
            Some((b, ct))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limpieza_respeta_el_tope() {
        let dir = std::env::temp_dir().join(format!("ls-prune-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("linux-store/media")).unwrap();
        std::env::set_var("XDG_CACHE_HOME", &dir);
        let m = dir.join("linux-store/media");
        for i in 0..5 {
            std::fs::write(m.join(format!("f{i}")), vec![0u8; 1000]).unwrap();
        }
        std::fs::write(m.join("x.part"), b"x").unwrap();
        let (removed, left) = prune(2500, 365);
        assert_eq!((removed, left), (4, 2000));
        assert!(!m.join("x.part").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn tipos() {
        assert_eq!(sniff(&[0x89, b'P', b'N', b'G', 0]), "image/png");
        assert_eq!(sniff(&[0xFF, 0x0A, 0]), "image/jxl");
        assert_eq!(sniff(b"<?xml?><svg></svg>"), "image/svg+xml");
        assert_eq!(sniff(b"#!/bin/sh"), "application/octet-stream");
    }

    #[test]
    fn rutas_locales() {
        let dir = std::env::temp_dir().join(format!("ls-media-{}", std::process::id()));
        let root = dir.join("icons");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("a.png"), b"x").unwrap();
        std::fs::write(dir.join("secreto.png"), b"x").unwrap();
        std::fs::write(root.join("a.txt"), b"x").unwrap();
        let roots = vec![root.clone()];
        assert!(local_allowed(root.join("a.png").to_str().unwrap(), &roots).is_some());
        assert!(local_allowed(root.join("../secreto.png").to_str().unwrap(), &roots).is_none(), "traversal");
        assert!(local_allowed(root.join("a.txt").to_str().unwrap(), &roots).is_none(), "no imagen");
        assert!(local_allowed("icons/a.png", &roots).is_none(), "relativa");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.join("secreto.png"), root.join("link.png")).unwrap();
            assert!(local_allowed(root.join("link.png").to_str().unwrap(), &roots).is_none(), "enlace fuera de la raíz");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn urls_remotas() {
        let enc = |s: &str| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(s);
        // http, host no permitido o tipo desconocido -> 404 sin tocar la red.
        assert!(serve(&format!("u/{}", enc("http://dl.flathub.org/x.png")), |_| true).is_none());
        assert!(serve(&format!("u/{}", enc("https://evil.example/x.png")), |_| false).is_none());
        assert!(serve(&format!("x/{}", enc("https://dl.flathub.org/x.png")), |_| true).is_none());
        assert!(serve("u/%%%", |_| true).is_none());
    }
}
