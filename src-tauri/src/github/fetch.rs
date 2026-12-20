//! Bajar un archivo de un proyecto y decir qué es antes de hacer nada con él.
//! Solo se baja lo que el propio backend ha visto en una ficha (sus versiones
//! o los enlaces de su README): la interfaz nunca manda una dirección suya.

use super::assets::{self, Host, Kind};
use super::track::Origin;
use crate::appimage::AppImageInfo;
use crate::http;
use crate::localpkg::LocalPackage;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Nadie publica programas de más de 8 GB así; es un tope, no un límite útil.
const MAX: u64 = 8 << 30;

/// Lo que se sabe de un enlace por la ficha del proyecto.
#[derive(Clone, Debug, Default)]
pub struct Offer {
    pub repo: String,
    pub name: Option<String>,
    pub size: Option<u64>,
    pub modified: Option<String>,
    /// Suma que publica GitHub.
    pub sha256: Option<String>,
    /// Archivo de firma que lo acompaña.
    pub signature: Option<String>,
    /// Es un archivo de una versión publicada (no un enlace del README).
    pub release: bool,
    /// De qué versión es.
    pub from: Option<Origin>,
}

/// Qué es, antes de bajarlo.
#[derive(Serialize, Clone, Debug)]
pub struct Look {
    pub url: String,
    pub repo: String,
    /// Servidor del que sale de verdad, tras las redirecciones.
    pub host: String,
    pub name: String,
    pub size: Option<u64>,
    pub modified: Option<String>,
    /// No es un archivo, es una página web.
    pub page: bool,
    pub kind: Kind,
    pub why: Option<String>,
    pub release: bool,
}

/// Lo descargado, revisado.
#[derive(Serialize, Clone, Debug)]
pub struct Report {
    #[serde(flatten)]
    pub look: Look,
    #[serde(skip)]
    pub path: String,
    pub sha256: String,
    /// GitHub publica la suma y coincide.
    pub matched: bool,
    pub signature: Option<String>,
    /// GitHub guarda un certificado de origen de este archivo.
    pub attested: bool,
    /// Se ha podido preguntar si está en listas de archivos maliciosos (si
    /// está, no hay informe: se borra).
    pub asked: bool,
    /// Por qué no se puede instalar, ya visto por dentro.
    #[serde(skip)]
    pub why: Option<String>,
    /// Se instala como administrador.
    pub root: bool,
    pub appimage: Option<AppImageInfo>,
    pub package: Option<LocalPackage>,
    pub warnings: Vec<String>,
}

fn offers() -> &'static Mutex<HashMap<String, Offer>> {
    static O: OnceLock<Mutex<HashMap<String, Offer>>> = OnceLock::new();
    O.get_or_init(Default::default)
}

fn reports() -> &'static Mutex<HashMap<String, Report>> {
    static R: OnceLock<Mutex<HashMap<String, Report>>> = OnceLock::new();
    R.get_or_init(Default::default)
}

/// Descargas que se ha pedido parar.
fn stops() -> &'static Mutex<HashSet<String>> {
    static S: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    S.get_or_init(Default::default)
}

pub fn offer(url: &str, o: Offer) {
    let mut m = offers().lock().unwrap();
    // Un enlace del README a un archivo de una versión: vale más lo que dice
    // la versión (trae la suma).
    if !o.release && m.get(url).is_some_and(|x| x.release) {
        return;
    }
    m.insert(url.to_string(), o);
}

pub fn offered(url: &str) -> Result<Offer, String> {
    offers().lock().unwrap().get(url).cloned().ok_or_else(|| tr!("URL no permitida: {url}", url = url))
}

/// De qué versión salió lo descargado. Un enlace del README puede llevar al
/// mismo archivo por otra dirección: entonces lo dice la suma.
pub fn origin_of(url: &str, sha256: &str) -> Option<Origin> {
    let m = offers().lock().unwrap();
    let o = m.get(url)?;
    o.from.clone().or_else(|| m.values().find(|x| x.repo == o.repo && x.sha256.as_deref() == Some(sha256)).and_then(|x| x.from.clone()))
}

pub fn dir() -> PathBuf {
    crate::paths::cache_dir().join("downloads")
}

/// Cada dirección, su carpeta: dos archivos con el mismo nombre no se pisan.
fn slot(url: &str) -> PathBuf {
    dir().join(sha1_smol::Sha1::from(url).digest().to_string())
}

/// Nombre de archivo que se puede escribir sin sorpresas.
pub fn safe_name(n: &str) -> String {
    let n = n.rsplit(['/', '\\']).next().unwrap_or("");
    let s: String = n.chars().map(|c| if c.is_alphanumeric() || " ._-+()[]~".contains(c) { c } else { '_' }).collect();
    let s = s.trim().trim_start_matches(['.', '-', '~']);
    // El final (la extensión) es lo que importa.
    let skip = s.chars().count().saturating_sub(120);
    let s: String = s.chars().skip(skip).collect();
    if s.is_empty() { "descarga".into() } else { s }
}

fn unpercent(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        match (b[i], s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(v)) => {
                out.push(v);
                i += 3;
            }
            (c, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Nombre en Content-Disposition.
pub fn disposition_name(h: &str) -> Option<String> {
    let mut plain = None;
    for p in h.split(';').map(str::trim) {
        let Some((k, v)) = p.split_once('=') else { continue };
        let v = v.trim().trim_matches('"');
        match k.trim().to_ascii_lowercase().as_str() {
            "filename*" => return v.rsplit_once("''").map(|(_, n)| unpercent(n)).filter(|n| !n.is_empty()),
            "filename" => plain = Some(v.to_string()).filter(|n| !n.is_empty()),
            _ => {}
        }
    }
    plain
}

fn name_from(resp: &ureq::Response, url: &str) -> String {
    let path = |u: &str| unpercent(u.split(['?', '#']).next().unwrap_or("").rsplit('/').next().unwrap_or(""));
    let n = resp.header("content-disposition").and_then(disposition_name);
    // El del enlace, si la redirección acaba en una dirección sin nombre.
    let n = n.or_else(|| [resp.get_url(), url].into_iter().map(path).find(|n| assets::looks_like_file(n)));
    safe_name(&n.unwrap_or_else(|| path(resp.get_url())))
}

fn describe(url: &str, o: &Offer, resp: &ureq::Response, host: Host) -> Look {
    let name = o.name.as_deref().map(safe_name).unwrap_or_else(|| name_from(resp, url));
    let kind = assets::shown_kind(&name);
    Look {
        url: url.into(),
        repo: o.repo.clone(),
        host: if o.release { "github.com".into() } else { http::https_host(resp.get_url()).unwrap_or_default() },
        size: o.size.or_else(|| resp.header("content-length").and_then(|v| v.parse().ok())),
        modified: o.modified.clone().or_else(|| resp.header("last-modified").map(|s| s.chars().filter(|c| !c.is_control()).take(40).collect())),
        page: resp.content_type().eq_ignore_ascii_case("text/html") && resp.header("content-disposition").is_none(),
        why: assets::why_not(kind, assets::arch_of(&name), host),
        kind,
        name,
        release: o.release,
    }
}

pub fn look(url: &str, host: Host) -> Result<Look, String> {
    let o = offered(url)?;
    if let (true, Some(n)) = (o.release, &o.name) {
        // Ya se sabe todo por la ficha.
        let name = safe_name(n);
        let kind = assets::shown_kind(&name);
        let why = assets::why_not(kind, assets::arch_of(&name), host);
        return Ok(Look { url: url.into(), repo: o.repo, host: "github.com".into(), name, size: o.size, modified: o.modified, page: false, kind, why, release: true });
    }
    // Solo las cabeceras: el cuerpo no se lee.
    let resp = http::open_file(url)?;
    Ok(describe(url, &o, &resp, host))
}

// ---------- ¿Está en alguna lista de archivos maliciosos? ----------

/// CIRCL hashlookup (Luxemburgo): gratis y sin cuenta. Solo recibe la suma
/// del archivo. Devuelve la lista que lo señala, si hay alguna.
pub fn flagged_by(sha256: &str) -> Result<Option<String>, String> {
    let (code, resp) = http::get_status(&format!("https://hashlookup.circl.lu/lookup/sha256/{sha256}"), "application/json")?;
    match code {
        200 => {
            let v: serde_json::Value = serde_json::from_str(&http::body(resp)?).map_err(|e| e.to_string())?;
            let s = match &v["KnownMalicious"] {
                serde_json::Value::Array(a) => a.iter().map(|x| super::line(x, 60)).collect::<Vec<_>>().join(", "),
                x => super::line(x, 120),
            };
            Ok(Some(s).filter(|s| !s.is_empty()))
        }
        404 => Ok(None),
        _ => Err(format!("HTTP {code}")),
    }
}

pub fn flagged(list: &str) -> String {
    tr!("Este archivo está marcado como malicioso por {list}. Linux Store no lo instala ni lo guarda.", list = list)
}

/// ¿GitHub tiene un certificado de origen (attestation) de este archivo?
fn attested(repo: &str, sha256: &str) -> bool {
    http::get_status(&format!("https://api.github.com/repos/{repo}/attestations/sha256:{sha256}?per_page=1"), "application/vnd.github+json")
        .ok()
        .filter(|r| r.0 == 200)
        .and_then(|(_, r)| serde_json::from_str::<serde_json::Value>(&http::body(r).ok()?).ok())
        .is_some_and(|v| v["attestations"].as_array().is_some_and(|a| !a.is_empty()))
}

// ---------- Descarga ----------

pub fn cancel(url: &str) {
    stops().lock().unwrap().insert(url.to_string());
}

pub fn discard(url: &str) {
    cancel(url);
    reports().lock().unwrap().remove(url);
    let _ = std::fs::remove_dir_all(slot(url));
}

fn hex(h: Sha256) -> String {
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

pub fn download(url: &str, host: Host, mut progress: impl FnMut(u64, Option<u64>)) -> Result<Report, String> {
    let o = offered(url)?;
    discard(url);
    stops().lock().unwrap().remove(url);
    // Si GitHub ya dice la suma, se pregunta antes de bajar nada.
    if let Some(Ok(Some(list))) = o.sha256.as_deref().map(flagged_by) {
        return Err(flagged(&list));
    }
    let resp = http::open_file(url)?;
    let look = describe(url, &o, &resp, host);
    if look.page {
        return Err(tr!("El enlace lleva a una página web, no a un archivo."));
    }
    let total = resp.header("content-length").and_then(|v| v.parse().ok()).or(look.size);
    let dir = slot(url);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let path = dir.join(&look.name);
    let fail = |e: String| {
        let _ = std::fs::remove_dir_all(&dir);
        e
    };
    let sha256 = write_body(resp.into_reader(), &path, url, total, &mut progress).map_err(fail)?;
    let matched = match &o.sha256 {
        Some(want) if *want != sha256 => return Err(fail(tr!("El archivo no coincide con la suma que publica GitHub: se ha borrado."))),
        want => want.is_some(),
    };
    let (seen, proven) = std::thread::scope(|s| {
        let proven = s.spawn(|| o.release && attested(&o.repo, &sha256));
        (flagged_by(&sha256), proven.join().unwrap_or(false))
    });
    if let Ok(Some(list)) = &seen {
        return Err(fail(flagged(list)));
    }
    let r = review(look, &path, host, Report0 { sha256, matched, signature: o.signature, attested: proven, asked: seen.is_ok() })?;
    reports().lock().unwrap().insert(url.to_string(), r.clone());
    Ok(r)
}

fn write_body(r: impl Read, path: &Path, url: &str, total: Option<u64>, progress: &mut impl FnMut(u64, Option<u64>)) -> Result<String, String> {
    let mut r = r.take(MAX + 1);
    let mut f = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    let (mut done, mut last) = (0u64, Instant::now());
    progress(0, total);
    loop {
        if stops().lock().unwrap().remove(url) {
            return Err(tr!("Descarga cancelada."));
        }
        let n = r.read(&mut buf).map_err(|e| tr!("La descarga se ha cortado: {e}", e = e))?;
        if n == 0 {
            break;
        }
        f.write_all(&buf[..n]).map_err(|e| tr!("No se pudo guardar la descarga: {e}", e = e))?;
        h.update(&buf[..n]);
        done += n as u64;
        if last.elapsed() > Duration::from_millis(120) {
            last = Instant::now();
            progress(done, total);
        }
    }
    if done > MAX {
        return Err(tr!("El archivo es demasiado grande"));
    }
    progress(done, total);
    Ok(hex(h))
}

/// Lo que ya se sabe del archivo al empezar a mirarlo por dentro.
struct Report0 {
    sha256: String,
    matched: bool,
    signature: Option<String>,
    attested: bool,
    asked: bool,
}

/// Mira el archivo por dentro, sin ejecutarlo.
fn review(mut look: Look, path: &Path, host: Host, k: Report0) -> Result<Report, String> {
    let p = path.to_string_lossy().into_owned();
    let mut head = [0u8; 64];
    let n = std::fs::File::open(path).and_then(|mut f| f.read(&mut head)).unwrap_or(0);
    let head = &head[..n];
    look.size = std::fs::metadata(path).map(|m| m.len()).ok();
    let (mut appimage, mut package) = (None, None);
    let mut why = look.why.clone();
    if why.is_none() {
        why = if !assets::matches_name(look.kind, assets::sniff(head)) {
            Some(tr!("Lo que hay dentro no es lo que dice su nombre: no se instala."))
        } else if let Some(a) = assets::elf_arch(head).filter(|_| look.kind == Kind::AppImage) {
            assets::why_not(look.kind, Some(a), host)
        } else {
            None
        };
    }
    if why.is_none() {
        let seen = match look.kind {
            Kind::AppImage => crate::appimage::inspect(&p).map(|i| appimage = Some(i)),
            _ => crate::localpkg::inspect(&p, |_| false).and_then(|i| {
                let ok = crate::localpkg::unsigned_steps(&i).map(|_| ());
                package = Some(i);
                ok
            }),
        };
        why = seen.err();
    }
    look.why = why.clone();
    Ok(Report {
        root: package.as_ref().is_some_and(|p| p.kind != "flatpak-bundle"),
        look,
        path: p,
        sha256: k.sha256,
        matched: k.matched,
        signature: k.signature,
        attested: k.attested,
        asked: k.asked,
        why,
        appimage,
        package,
        warnings: vec![],
    })
}

/// El informe de algo ya descargado, si el archivo no ha cambiado.
pub fn reviewed(url: &str, sha256: &str) -> Result<Report, String> {
    let changed = || tr!("El archivo ha cambiado desde que lo revisaste: vuelve a abrirlo.");
    let r = reports().lock().unwrap().get(url).cloned().ok_or_else(changed)?;
    let mut h = Sha256::new();
    std::io::copy(&mut std::fs::File::open(&r.path).map_err(|_| changed())?, &mut HashWriter(&mut h)).map_err(|e| e.to_string())?;
    if r.sha256 != sha256 || hex(h) != sha256 {
        return Err(changed());
    }
    Ok(r)
}

struct HashWriter<'a>(&'a mut Sha256);
impl Write for HashWriter<'_> {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.update(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// XDG_DOWNLOAD_DIR de ~/.config/user-dirs.dirs, o ~/Downloads.
fn downloads_dir() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME").map(PathBuf::from).filter(|h| h.is_absolute()).ok_or_else(|| tr!("No se encuentra tu carpeta personal."))?;
    let conf = std::fs::read_to_string(crate::paths::config_home().join("user-dirs.dirs")).unwrap_or_default();
    Ok(download_dir_in(&conf, &home).unwrap_or_else(|| home.join("Downloads")))
}

pub fn download_dir_in(conf: &str, home: &Path) -> Option<PathBuf> {
    let v = conf.lines().find_map(|l| l.trim().strip_prefix("XDG_DOWNLOAD_DIR="))?.trim().trim_matches('"');
    match v.strip_prefix("$HOME") {
        Some(r) => Some(home.join(r.trim_start_matches('/'))),
        None => Some(PathBuf::from(v)).filter(|p| p.is_absolute()),
    }
}

pub fn save(url: &str, sha256: &str) -> Result<String, String> {
    let r = reviewed(url, sha256)?;
    let dir = downloads_dir()?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let (stem, ext) = r.look.name.rsplit_once('.').map(|(a, b)| (a, format!(".{b}"))).unwrap_or((&r.look.name, String::new()));
    let dest = std::iter::once(r.look.name.clone())
        .chain((2..1000).map(|i| format!("{stem}-{i}{ext}")))
        .map(|n| dir.join(n))
        .find(|p| !p.exists())
        .ok_or_else(|| tr!("Ruta no válida"))?;
    if std::fs::rename(&r.path, &dest).is_err() {
        std::fs::copy(&r.path, &dest).map_err(|e| {
            let _ = std::fs::remove_file(&dest);
            format!("{}: {e}", dest.display())
        })?;
    }
    discard(url);
    Ok(dest.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nombres_seguros() {
        assert_eq!(safe_name("../../.bashrc"), "bashrc");
        assert_eq!(safe_name("a b$(x).deb"), "a b_(x).deb");
        assert_eq!(safe_name("-o.deb"), "o.deb");
        assert_eq!(safe_name("/"), "descarga");
        assert!(safe_name(&format!("{}.AppImage", "x".repeat(300))).ends_with(".AppImage"));
        assert_eq!(disposition_name("attachment; filename=\"a.deb\"; filename*=UTF-8''b%20c.deb").as_deref(), Some("b c.deb"));
        assert_eq!(disposition_name("attachment; filename=LocalSend.AppImage").as_deref(), Some("LocalSend.AppImage"));
        assert_eq!(disposition_name("inline"), None);
    }

    #[test]
    fn solo_lo_ofrecido() {
        assert!(offered("https://example.com/nada.deb").is_err());
        offer("https://example.com/a.deb", Offer { sha256: Some("x".into()), release: true, ..Default::default() });
        offer("https://example.com/a.deb", Offer::default());
        assert!(offered("https://example.com/a.deb").unwrap().sha256.is_some(), "el README no borra la suma");
    }

    /// Contra la red: lo señalado no se baja, y lo que no cuadra se borra.
    #[test]
    #[ignore]
    fn descargas_malas() {
        let host = Host::detect(crate::distro::detect().family);
        let eicar = "275a021bbfb6489e54d471899f7db9d1663fc695ec2fe2a2c4538aabf651fd0f";
        assert!(flagged_by(eicar).unwrap().is_some());
        let url = "https://raw.githubusercontent.com/neovim/neovim/master/README.md?";
        for (sha, word) in [(eicar, "malicioso"), (&"0".repeat(64), "no coincide")] {
            let u = format!("{url}{sha}");
            offer(&u, Offer { name: Some("a.AppImage".into()), sha256: Some(sha.into()), release: true, ..Default::default() });
            let e = download(&u, host, |_, _| {}).unwrap_err();
            println!("{e}");
            assert!(e.contains(word), "{e}");
            assert!(!slot(&u).exists());
        }
        // Un README con nombre de AppImage: se baja, pero no se instala.
        let u = format!("{url}x");
        offer(&u, Offer { name: Some("a.AppImage".into()), ..Default::default() });
        let r = download(&u, host, |_, _| {}).unwrap();
        println!("{:?} {}", r.why, r.look.host);
        assert!(r.why.is_some() && !r.matched);
        assert!(reviewed(&u, &r.sha256).is_ok());
        std::fs::write(&r.path, "cambiado").unwrap();
        assert!(reviewed(&u, &r.sha256).is_err());
        discard(&u);
        assert!(http::open_file("https://localhost/a.deb").is_err());
    }

    #[test]
    fn carpeta_de_descargas() {
        let h = Path::new("/home/a");
        assert_eq!(download_dir_in("# x\nXDG_DOWNLOAD_DIR=\"$HOME/Descargas\"\n", h), Some("/home/a/Descargas".into()));
        assert_eq!(download_dir_in("XDG_DOWNLOAD_DIR=\"/datos/d\"", h), Some("/datos/d".into()));
        assert_eq!(download_dir_in("", h), None);
    }
}
