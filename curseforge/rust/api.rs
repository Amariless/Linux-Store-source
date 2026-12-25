//! La API oficial de CurseForge (https://docs.curseforge.com/rest-api/). Solo
//! eso: ni se lee su web ni se componen a mano enlaces de descarga.
//!
//! Sus condiciones prohíben guardar lo que contesta, así que aquí no hay copia
//! en disco de nada: ni listas, ni fichas, ni imágenes.

use super::config::{self, Config};
use super::problema::{Kind, Problem, R};
use crate::github::readme::{self, Block};
use crate::keep::Hold;
use serde::Serialize;
use serde_json::{json, Value};
use std::io::Read;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const MAX: u64 = 16 * 1024 * 1024;

fn agent() -> &'static ureq::Agent {
    static A: OnceLock<ureq::Agent> = OnceLock::new();
    A.get_or_init(|| {
        ureq::AgentBuilder::new()
            .https_only(!crate::fixes::local(&config::get().api))
            // Una redirección se llevaría la clave a otro sitio.
            .redirects(0)
            .timeout_connect(Duration::from_secs(10))
            // Para todo: una respuesta que gotea no acabaría nunca.
            .timeout(Duration::from_secs(30))
            .user_agent(concat!("LinuxStore/", env!("CARGO_PKG_VERSION")))
            .build()
    })
}

/// Rellena una dirección de curseforge.json. Los valores van codificados.
fn fill(path: &str, values: &[(&str, String)]) -> String {
    let enc = |s: &str| s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect::<String>();
    // Los filtros sin valor se quitan.
    let (base, query) = path.split_once('?').unwrap_or((path, ""));
    let put = |s: &str| values.iter().fold(s.to_string(), |s, (k, v)| s.replace(&format!("{{{k}}}"), &enc(v)));
    let q: Vec<String> = query.split('&').map(put).filter(|p| !p.is_empty() && !p.ends_with('=')).collect();
    if q.is_empty() { put(base) } else { format!("{}?{}", put(base), q.join("&")) }
}

/// Hasta cuándo pide CurseForge que se la deje en paz.
static WAIT: Mutex<Option<Instant>> = Mutex::new(None);

pub fn call_with(key: &str, path: &str, body: Option<Value>) -> R<Value> {
    call_once(key, path, body).inspect_err(|e| crate::note!("[curseforge] {path}: {e}"))
}

fn call_once(key: &str, path: &str, body: Option<Value>) -> R<Value> {
    if WAIT.hold().is_some_and(|t| t > Instant::now()) {
        return Err(Problem::status(429, path));
    }
    let url = format!("{}{path}", config::get().api);
    #[allow(clippy::result_large_err)]
    let get = |url: &str| {
        let r = if body.is_some() { agent().post(url) } else { agent().get(url) }.set("Accept", "application/json").set("x-api-key", key);
        match &body {
            Some(b) => r.set("Content-Type", "application/json").send_string(&b.to_string()),
            None => r.call(),
        }
    };
    match get(&url) {
        Ok(r) if r.status() == 200 => {
            let mut b = Vec::new();
            r.into_reader().take(MAX + 1).read_to_end(&mut b).map_err(Problem::net)?;
            read(&b).ok_or_else(|| Problem::format(path))
        }
        Ok(r) => Err(Problem::format(format!("HTTP {} {path}", r.status()))),
        Err(ureq::Error::Status(c, r)) => {
            if c == 429 {
                let secs = r.header("retry-after").and_then(|s| s.parse().ok()).unwrap_or(60u64).clamp(1, 3600);
                *WAIT.hold() = Some(Instant::now() + Duration::from_secs(secs));
            }
            Err(Problem::status(c, path))
        }
        Err(e) => Err(Problem::net(e)),
    }
}

/// Todas las respuestas llevan lo suyo en «data».
fn read(b: &[u8]) -> Option<Value> {
    if b.len() as u64 > MAX {
        return None;
    }
    serde_json::from_slice::<Value>(b).ok().filter(|v| !v["data"].is_null())
}

fn call(path: &str, body: Option<Value>) -> R<Value> {
    call_with(&config::key().ok_or_else(Problem::off)?, path, body)
}

// ---------- Lectura ----------

fn line(v: &Value, max: usize) -> String {
    v.as_str().unwrap_or("").chars().filter(|c| !c.is_control() && !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')).take(max).collect::<String>().trim().to_string()
}

fn id(v: &Value) -> Option<i64> {
    v.as_i64().filter(|n| *n > 0)
}

fn host_in(url: &str, hosts: &[String]) -> bool {
    crate::fixes::local(&config::get().api) && url.starts_with(&format!("{}/", config::get().api)) || crate::http::https_host(url).is_some_and(|h| hosts.contains(&h))
}

fn image(v: &Value) -> Option<String> {
    v.as_str().filter(|u| u.len() < 1000 && crate::http::https_host(u).is_some() && host_in(u, &config::get().image_hosts)).map(String::from)
}

/// ¿Es una imagen de CurseForge? Esas no se guardan en el equipo.
pub fn is_image(url: &str) -> bool {
    crate::http::https_host(url).is_some_and(|h| config::get().image_hosts.contains(&h))
}

/// Una lista de «data». Si trae algo y no se entiende nada, ha cambiado.
fn list<T>(v: &Value, what: &str, f: impl Fn(&Value) -> Option<T>) -> R<Vec<T>> {
    let a = v["data"].as_array().ok_or_else(|| Problem::format(what))?;
    let out: Vec<T> = a.iter().filter_map(f).collect();
    if out.is_empty() && !a.is_empty() { Err(Problem::format(what)) } else { Ok(out) }
}

#[derive(Serialize, Clone, Debug)]
pub struct Named {
    pub id: i64,
    pub name: String,
}

fn named(v: &Value) -> Option<Named> {
    Some(Named { id: id(&v["id"])?, name: Some(line(&v["name"], 80)).filter(|n| !n.is_empty())? })
}

pub fn games_with(key: &str) -> R<Vec<Named>> {
    let mut out: Vec<Named> = vec![];
    for page in 0..10 {
        let v = call_with(key, &fill(&config::get().paths.games, &[("index", (page * 50).to_string())]), None)?;
        let l = list(&v, "games", named)?;
        let n = l.len();
        out.extend(l);
        let total = v["pagination"]["totalCount"].as_u64().unwrap_or(0);
        if n == 0 || out.len() as u64 >= total {
            break;
        }
    }
    out.sort_by_key(|g| g.name.to_lowercase());
    out.dedup_by_key(|g| g.id);
    Ok(out)
}

pub fn games() -> R<Vec<Named>> {
    games_with(&config::key().ok_or_else(Problem::off)?)
}

/// Los apartados de un juego (mods, texturas, mapas…).
pub fn classes(game: i64) -> R<Vec<Named>> {
    let v = call(&fill(&config::get().paths.categories, &[("game", game.to_string())]), None)?;
    let a = v["data"].as_array().ok_or_else(|| Problem::format("categories"))?;
    Ok(a.iter().filter(|c| c["isClass"] == true).filter_map(named).collect())
}

#[derive(Serialize, Clone, Debug)]
pub struct Project {
    pub id: i64,
    pub game: i64,
    pub class: i64,
    pub name: String,
    pub text: String,
    pub author: String,
    /// Cada autor, con su número.
    pub authors: Vec<Named>,
    pub logo: Option<String>,
    pub logo_full: Option<String>,
    pub downloads: u64,
    pub updated: String,
    pub url: String,
    /// El autor deja que otras apps lo descarguen. Si no lo dice, es que no.
    pub open: bool,
    pub shots: Vec<[String; 2]>,
    pub tags: Vec<String>,
}

fn project(v: &Value) -> Option<Project> {
    let c = config::get();
    let n = named(v)?;
    let url = v["links"]["websiteUrl"].as_str().filter(|u| u.len() < 500 && crate::http::https_host(u).is_some_and(|h| h == "curseforge.com" || h.ends_with(".curseforge.com"))).map_or_else(|| c.site.clone(), String::from);
    Some(Project {
        id: n.id,
        name: n.name,
        game: id(&v["gameId"])?,
        class: id(&v["classId"]).unwrap_or(0),
        text: line(&v["summary"], 400),
        author: v["authors"].as_array().into_iter().flatten().map(|a| line(&a["name"], 60)).filter(|a| !a.is_empty()).take(4).collect::<Vec<_>>().join(", "),
        authors: v["authors"].as_array().into_iter().flatten().filter_map(named).take(4).collect(),
        logo: image(&v["logo"]["thumbnailUrl"]).or_else(|| image(&v["logo"]["url"])),
        logo_full: image(&v["logo"]["url"]),
        downloads: v["downloadCount"].as_f64().filter(|n| *n >= 0.0).unwrap_or(0.0) as u64,
        updated: line(&v["dateModified"], 10),
        url,
        open: v["allowModDistribution"] == true,
        shots: v["screenshots"].as_array().into_iter().flatten().filter_map(|s| image(&s["url"]).map(|u| [image(&s["thumbnailUrl"]).unwrap_or_else(|| u.clone()), u])).take(30).collect(),
        tags: v["categories"].as_array().into_iter().flatten().map(|t| line(&t["name"], 40)).filter(|t| !t.is_empty()).take(12).collect(),
    })
}

#[derive(Serialize, Debug)]
pub struct Found {
    pub items: Vec<Project>,
    pub more: bool,
    pub total: u64,
}

pub fn search(game: i64, class: Option<i64>, query: &str, author: Option<i64>, sort: u32, page: u32) -> R<Found> {
    let c = config::get();
    let index = u64::from(page) * u64::from(c.page_size);
    // Más allá no contesta.
    if index + u64::from(c.page_size) > 10_000 {
        return Ok(Found { items: vec![], more: false, total: 0 });
    }
    let s = c.sorts.iter().find(|s| s.id == sort).or(c.sorts.first());
    let v = call(
        &fill(
            &c.paths.search,
            &[
                ("game", game.to_string()),
                ("class", class.map(|c| c.to_string()).unwrap_or_default()),
                ("query", query.trim().chars().take(100).collect()),
                ("author", author.map(|a| a.to_string()).unwrap_or_default()),
                ("sort", s.map(|s| s.id.to_string()).unwrap_or_default()),
                ("order", s.map(|s| s.order.clone()).unwrap_or_default()),
                ("index", index.to_string()),
                ("size", c.page_size.to_string()),
            ],
        ),
        None,
    )?;
    let items = list(&v, "search", project)?;
    let total = v["pagination"]["totalCount"].as_u64().unwrap_or(0);
    Ok(Found { more: !items.is_empty() && index + u64::from(c.page_size) < total.min(10_000), items, total })
}

#[derive(Serialize, Clone, Debug)]
pub struct File {
    pub id: i64,
    pub project: i64,
    pub name: String,
    /// Como se llama al guardarlo.
    pub file: String,
    pub size: u64,
    pub date: String,
    /// 1 estable, 2 beta, 3 alfa.
    pub release: i64,
    /// Versiones del juego y cargadores («1.20.1», «Fabric»).
    pub versions: Vec<String>,
    /// Se puede descargar desde aquí.
    pub open: bool,
    /// Proyectos que necesita.
    pub needs: Vec<i64>,
    #[serde(skip)]
    pub url: Option<String>,
    #[serde(skip)]
    pub sha1: Option<String>,
}

/// Un nombre que se puede usar tal cual en una carpeta.
fn file_name(v: &Value) -> Option<String> {
    v.as_str().filter(|n| !n.is_empty() && n.len() <= 200 && !n.starts_with('.') && n.trim() == *n && !n.chars().any(|c| c.is_control() || matches!(c, '/' | '\\' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))).map(String::from)
}

fn file(v: &Value) -> Option<File> {
    let c = config::get();
    let file = file_name(&v["fileName"])?;
    let sha1 = v["hashes"].as_array().into_iter().flatten().filter(|h| h["algo"] == 1).filter_map(|h| h["value"].as_str()).find(|h| h.len() == 40 && h.bytes().all(|b| b.is_ascii_hexdigit())).map(|h| h.to_ascii_lowercase());
    let url = v["downloadUrl"].as_str().filter(|u| u.len() < 1000 && host_in(u, &c.file_hosts)).map(String::from);
    let size = v["fileLength"].as_u64().unwrap_or(0);
    let good = v["isAvailable"] == true && v["fileStatus"].as_i64().is_some_and(|s| c.good_status.contains(&s)) && v["isEarlyAccessContent"] != true;
    Some(File {
        id: id(&v["id"])?,
        project: id(&v["modId"])?,
        name: Some(line(&v["displayName"], 150)).filter(|n| !n.is_empty()).unwrap_or_else(|| file.clone()),
        file,
        size,
        date: line(&v["fileDate"], 30),
        release: v["releaseType"].as_i64().unwrap_or(3),
        versions: v["gameVersions"].as_array().into_iter().flatten().map(|g| line(g, 40)).filter(|g| !g.is_empty()).take(40).collect(),
        open: good && url.is_some() && sha1.is_some() && size > 0,
        needs: v["dependencies"].as_array().into_iter().flatten().filter(|d| d["relationType"] == 3).filter_map(|d| id(&d["modId"])).take(30).collect(),
        url,
        sha1,
    })
}

pub fn get(n: i64) -> R<Project> {
    let v = call(&fill(&config::get().paths.project, &[("mod", n.to_string())]), None)?;
    project(&v["data"]).filter(|p| p.id == n).ok_or_else(|| Problem::format("mod"))
}

pub fn description(n: i64) -> R<Vec<Block>> {
    let v = call(&fill(&config::get().paths.description, &[("mod", n.to_string())]), None)?;
    let mut b = readme::blocks(v["data"].as_str().ok_or_else(|| Problem::format("description"))?, "curseforge");
    for b in &mut b {
        let cells = b.rows.iter_mut().flatten().flatten();
        for s in b.spans.iter_mut().chain(cells) {
            // El intérprete es el de los README: lo relativo lo completa con
            // GitHub. Aquí todo enlace es una web, y las imágenes, solo suyas.
            s.link = s.link.take().filter(|l| !l.url.starts_with("https://github.com/curseforge/")).map(|l| readme::Link { kind: "web", id: None, ..l });
            s.img = s.img.take().filter(|u| is_image(u));
        }
    }
    Ok(b)
}

pub struct Files {
    pub list: Vec<File>,
    pub more: bool,
}

pub fn files(n: i64, page: u32) -> R<Files> {
    let c = config::get();
    let index = page.min(300) * c.page_size;
    let v = call(&fill(&c.paths.files, &[("mod", n.to_string()), ("index", index.to_string()), ("size", c.page_size.to_string())]), None)?;
    let mut list = list(&v, "files", file)?;
    list.retain(|f| f.project == n);
    list.sort_by(|a, b| b.date.cmp(&a.date));
    Ok(Files { more: u64::from(index + c.page_size) < v["pagination"]["totalCount"].as_u64().unwrap_or(0), list })
}

pub fn one_file(n: i64, f: i64) -> R<File> {
    let v = call(&fill(&config::get().paths.file, &[("mod", n.to_string()), ("file", f.to_string())]), None)?;
    file(&v["data"]).filter(|x| x.id == f && x.project == n).ok_or_else(|| Problem::format("file"))
}

/// Varios proyectos de un juego, cada uno con sus últimos archivos.
pub fn projects(ids: &[i64]) -> R<Vec<(Project, Vec<File>)>> {
    let mut out = vec![];
    for ids in ids.chunks(50) {
        let v = call(&config::get().paths.mods_by_id, Some(json!({ "modIds": ids, "filterPcOnly": false })))?;
        out.extend(list(&v, "mods", |m| Some((project(m)?, m["latestFiles"].as_array().into_iter().flatten().filter_map(file).collect())))?);
    }
    Ok(out)
}

pub fn files_by_id(ids: &[i64]) -> R<Vec<File>> {
    let mut out = vec![];
    for ids in ids.chunks(50) {
        out.extend(list(&call(&config::get().paths.files_by_id, Some(json!({ "fileIds": ids })))?, "files", file)?);
    }
    Ok(out)
}

/// Abre la descarga. Sin la clave, y mirando a dónde lleva cada redirección.
pub fn open(f: &File) -> R<ureq::Response> {
    static A: OnceLock<ureq::Agent> = OnceLock::new();
    let c: &Config = config::get();
    let a = A.get_or_init(|| ureq::AgentBuilder::new().https_only(!crate::fixes::local(&c.api)).redirects(0).timeout_connect(Duration::from_secs(10)).timeout_read(Duration::from_secs(30)).user_agent(concat!("LinuxStore/", env!("CARGO_PKG_VERSION"))).build());
    let mut url = f.url.clone().ok_or_else(Problem::page)?;
    for _ in 0..5 {
        if !host_in(&url, &c.file_hosts) {
            return Err(Problem::format(url));
        }
        match a.get(&url).call() {
            Ok(r) if r.status() == 200 => return Ok(r),
            Ok(r) if (300..400).contains(&r.status()) => url = r.header("location").unwrap_or("").to_string(),
            Ok(r) => return Err(Problem::format(format!("HTTP {}", r.status()))),
            Err(ureq::Error::Status(c @ (404 | 410 | 429 | 500..=599), _)) => return Err(Problem::status(c, "")),
            // La clave no tiene nada que ver con esto.
            Err(ureq::Error::Status(c, _)) => return Err(Problem::new(Kind::Server, tr!("CurseForge no deja descargar este archivo ahora.")).with(format!("HTTP {c}"))),
            Err(e) => return Err(Problem::net(e)),
        }
    }
    Err(Problem::format(url))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODS: &str = include_str!("../pruebas/muestras/mods.json");

    #[test]
    fn direcciones() {
        let p = config::get().paths.search.clone();
        let u = fill(&p, &[("game", "432".into()), ("class", String::new()), ("query", "a&b=ñ {game}".into()), ("author", String::new()), ("sort", "2".into()), ("order", "desc".into()), ("index", "0".into()), ("size", "30".into())]);
        assert_eq!(u, "/v1/mods/search?gameId=432&searchFilter=a%26b%3D%C3%B1%20%7Bgame%7D&sortField=2&sortOrder=desc&index=0&pageSize=30");
        assert_eq!(fill("/v1/mods/{mod}", &[("mod", "7".into())]), "/v1/mods/7");
    }

    #[test]
    fn lee_proyectos_y_archivos() {
        let v = read(MODS.as_bytes()).unwrap();
        let l = list(&v, "x", project).unwrap();
        assert_eq!(l.iter().map(|p| p.open).collect::<Vec<_>>(), [true, false, false], "no dicho = no permitido");
        assert_eq!((l[0].author.as_str(), l[0].downloads, l[0].shots.len()), ("Autora", 1234567, 1));
        assert_eq!(l[1].logo, None, "imágenes, solo de sus servidores");
        assert_eq!(l[1].url, "https://www.curseforge.com", "enlaces, solo suyos");
        let f: Vec<File> = v["data"][0]["latestFiles"].as_array().unwrap().iter().filter_map(file).collect();
        assert_eq!(f.iter().map(|f| (f.id, f.open)).collect::<Vec<_>>(), [(1001, true), (1002, false), (1003, false), (1004, false), (1005, false), (1006, false)]);
        assert_eq!(f[0].needs, [55]);
    }

    #[test]
    fn nombres_de_archivo() {
        let ok = |n: &str| file_name(&json!(n)).is_some();
        assert!(ok("jei-1.20.1-forge-15.2.0.27.jar") && ok("Mapa con espacios (v2).zip"));
        for n in ["", ".", "..", "../a.jar", "a/b.jar", "a\\b.jar", ".bashrc", "a\nb", "a\u{202e}raj.exe", " a", &"a".repeat(201)] {
            assert!(!ok(n), "{n:?}");
        }
    }

    #[test]
    fn respuestas_rotas() {
        let t = Instant::now();
        for bad in crate::keep::broken(MODS) {
            if let Some(v) = read(bad.as_bytes()) {
                let _ = list(&v, "x", named);
                if let Ok(l) = list(&v, "x", project) {
                    assert!(l.iter().all(|p| p.id > 0 && p.url.starts_with("https://")));
                }
                let _ = list(&v, "x", |m| Some(m["latestFiles"].as_array()?.iter().filter_map(file).collect::<Vec<_>>()));
                let _ = file(&v["data"]);
            }
        }
        assert!(read(&vec![b' '; MAX as usize + 1]).is_none());
        assert!(t.elapsed() < Duration::from_secs(30), "{:?}", t.elapsed());
    }
}
