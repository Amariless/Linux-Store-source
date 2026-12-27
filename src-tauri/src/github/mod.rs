//! Pestaña GitHub: buscar proyectos, ver sus versiones y su README, y bajar
//! lo que publican. Nada de esto está revisado por una distro ni por Flathub,
//! así que cada paso dice lo que se sabe y lo que no. Solo se habla con GitHub
//! cuando se abre la pestaña o si hay algo instalado desde ella (para avisar de
//! versiones nuevas); sin cuenta ni token.

use crate::keep::Hold;
pub mod assets;
pub mod catalog;
pub mod fetch;
pub mod readme;
pub mod track;

use crate::commands::{blocking, St};
use crate::http;
use crate::jobs::{Job, JobKind};
use assets::{Host, Kind};
use fetch::{Look, Offer, Report};
use serde::Serialize;
use serde_json::Value;
use track::{GhUpdate, Origin};
use std::path::PathBuf;
use std::time::{Duration, SystemTime};
use tauri::{AppHandle, Emitter};

const API: &str = "https://api.github.com";
const JSON: &str = "application/vnd.github+json";
const HTML: &str = "application/vnd.github.html+json";
const HOUR: u64 = 3600;

#[derive(Serialize, Clone, Debug, Default)]
pub struct Repo {
    /// «dueño/nombre».
    pub full_name: String,
    pub name: String,
    pub owner: String,
    pub description: String,
    pub avatar: Option<String>,
    pub stars: u64,
    pub license: Option<String>,
    pub language: Option<String>,
    pub created: String,
    pub pushed: String,
    pub archived: bool,
    pub fork: bool,
    pub homepage: Option<String>,
    pub url: String,
    pub forks: u64,
    pub topics: Vec<String>,
    /// Icono de la app, si se conoce (si no, la foto del autor).
    pub icon: Option<String>,
    /// Descargas de lo instalable de su última versión.
    pub downloads: Option<u64>,
    /// Lenguajes y su porcentaje, de más a menos.
    pub languages: Vec<(String, f64)>,
    /// Formatos que se pueden instalar aquí (vacío: no se sabe).
    pub kinds: Vec<Kind>,
    /// Día de su última versión.
    pub released: Option<String>,
    /// Publica una firma o un certificado de origen.
    pub signed: bool,
    /// GitHub guarda un certificado de con qué código se hizo cada archivo.
    pub attested: bool,
    /// Está en AppImageHub.
    pub hub: bool,
    /// Archivado, o más de dos años sin cambios ni versiones.
    pub abandoned: bool,
    /// Id de la misma app en Flathub.
    pub flathub: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
    pub updated: String,
    pub kind: Kind,
    /// Por qué no se puede instalar aquí (None = sí se puede).
    pub why: Option<String>,
    /// Lleva al lado un archivo de firma.
    pub signed: bool,
    pub downloads: u64,
}

#[derive(Serialize, Clone, Debug)]
pub struct Release {
    pub tag: String,
    pub name: String,
    pub date: String,
    pub prerelease: bool,
    pub url: String,
    /// Los que se pueden instalar aquí van primero, el mejor arriba.
    pub assets: Vec<Asset>,
}

#[derive(Serialize, Clone, Debug)]
pub struct Signal {
    /// ok | info | warn
    pub level: &'static str,
    pub text: String,
    /// Explicación o enlace.
    pub detail: Option<String>,
    /// Id de la app en Flathub, para ofrecer su ficha.
    pub flathub: Option<String>,
}

impl Signal {
    fn new(level: &'static str, text: String) -> Self {
        Signal { level, text, detail: None, flathub: None }
    }
}

#[derive(Serialize, Clone, Debug)]
pub struct Project {
    pub repo: Repo,
    pub releases: Vec<Release>,
    pub releases_error: Option<String>,
    pub readme: Vec<readme::Block>,
    pub readme_error: Option<String>,
    pub signals: Vec<Signal>,
}

// ---------- Direcciones ----------

/// «dueño/nombre» válido, escrito así o como dirección de github.com.
pub fn parse_repo(s: &str) -> Option<String> {
    let s = s.trim();
    let (web, s) = s.strip_prefix("https://").or_else(|| s.strip_prefix("http://")).map_or((false, s), |r| (true, r));
    let s = s.strip_prefix("www.").unwrap_or(s);
    let s = match s.strip_prefix("github.com/") {
        Some(r) => r,
        None if web => return None,
        None => s,
    };
    let mut it = s.split(['/', '?', '#']);
    let (o, r) = (it.next()?, it.next()?);
    let r = r.strip_suffix(".git").unwrap_or(r);
    let ok = |x: &str| !x.is_empty() && x.len() <= 100 && x != "." && x != ".." && x.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
    (ok(o) && ok(r)).then(|| format!("{o}/{r}"))
}

fn encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

// ---------- Respuestas guardadas ----------

fn cache_file(key: &str) -> PathBuf {
    let dir = crate::paths::cache_dir().join("github");
    let _ = std::fs::create_dir_all(&dir);
    dir.join(sha1_smol::Sha1::from(key).digest().to_string())
}

fn cached(key: &str, ttl: u64) -> Option<String> {
    let p = cache_file(key);
    let age = SystemTime::now().duration_since(std::fs::metadata(&p).ok()?.modified().ok()?).unwrap_or(Duration::ZERO);
    (age.as_secs() < ttl).then(|| std::fs::read_to_string(p).ok()).flatten()
}

fn store(key: &str, text: &str) {
    let _ = crate::appimage::write_atomic(&cache_file(key), text.as_bytes(), 0o600);
}

/// Al arrancar: descargas que se quedaron a medias y respuestas viejas.
pub fn prune() {
    let old = |p: &std::path::Path, secs: u64| std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| SystemTime::now().duration_since(t).ok()).is_some_and(|d| d.as_secs() > secs);
    for (dir, secs) in [(crate::paths::cache_dir().join("github"), 7 * 24 * HOUR), (fetch::dir(), 24 * HOUR)] {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| old(&e.path(), secs)) {
            let p = e.path();
            let _ = if p.is_dir() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) };
        }
    }
}

/// ¿Es lo que se ha pedido? Lo que no, ni se usa ni pisa la última copia buena.
fn makes_sense(path: &str, accept: &str, text: &str) -> bool {
    if accept != JSON {
        return !text.trim().is_empty();
    }
    let Ok(v) = serde_json::from_str::<Value>(text) else { return false };
    match path.split('?').next().unwrap_or(path) {
        p if p.ends_with("/releases") => v.as_array().is_some_and(|a| a.iter().all(|r| r["tag_name"].is_string())),
        "/search/repositories" => v["items"].is_array(),
        p if p.ends_with("/languages") => v.is_object(),
        p if p.starts_with("/repos/") && p.matches('/').count() == 3 => v["full_name"].is_string(),
        _ => v.is_object() || v.is_array(),
    }
}

/// GET a la API de GitHub, con caché. Sin cuenta solo admite 60 consultas por
/// hora: al agotarlas vale lo guardado, aunque sea de hace días.
fn api(path: &str, accept: &str, ttl: u64) -> Result<String, String> {
    let url = format!("{API}{path}");
    let key = format!("{accept} {url}");
    if let Some(t) = cached(&key, ttl) {
        return Ok(t);
    }
    let r = http::get_status(&url, accept).and_then(|(code, resp)| {
        let header = |k: &str| resp.header(k).and_then(|v| v.parse::<u64>().ok());
        match code {
            200 => http::body(resp).and_then(|t| if makes_sense(path, accept, &t) { Ok(t) } else { Err(tr!("GitHub ha contestado algo que no se entiende. Suele arreglarse solo: prueba dentro de un rato.")) }),
            403 | 429 if header("x-ratelimit-remaining") == Some(0) || header("retry-after").is_some() || code == 429 => {
                let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
                let secs = header("retry-after").or_else(|| header("x-ratelimit-reset").map(|t| t.saturating_sub(now))).unwrap_or(60);
                Err(tr!("GitHub limita las consultas sin cuenta y ya las has gastado. Vuelve a probar en {n} min.", n = secs.div_ceil(60).max(1)))
            }
            404 => Err(tr!("No existe en GitHub, o es privado.")),
            403 | 451 => Err(tr!("GitHub ha bloqueado el acceso a este proyecto.")),
            _ => Err(tr!("GitHub ha respondido con un error ({code}).", code = code)),
        }
    });
    match r {
        Ok(t) => {
            store(&key, &t);
            Ok(t)
        }
        Err(e) => {
            crate::note!("[github] {url}: {e}");
            cached(&key, 30 * 24 * HOUR).ok_or(e)
        }
    }
}

// ---------- Lectura ----------

/// Texto de una línea, sin caracteres de control.
pub(crate) fn line(v: &Value, max: usize) -> String {
    v.as_str().unwrap_or("").chars().filter(|c| !c.is_control()).take(max).collect::<String>().trim().to_string()
}

pub fn repo_from(v: &Value) -> Option<Repo> {
    let full_name = parse_repo(v["full_name"].as_str()?)?;
    let (owner, name) = full_name.split_once('/')?;
    let opt = |v: &Value| Some(line(v, 200)).filter(|s| !s.is_empty());
    Some(Repo {
        owner: owner.into(),
        name: name.into(),
        description: line(&v["description"], 400),
        avatar: opt(&v["owner"]["avatar_url"]).filter(|u| http::host_allowed(u, &["avatars.githubusercontent.com"])).map(|u| format!("{u}{}s=160", if u.contains('?') { '&' } else { '?' })),
        stars: v["stargazers_count"].as_u64().unwrap_or(0),
        license: opt(&v["license"]["spdx_id"]).map(|l| if l == "NOASSERTION" { line(&v["license"]["name"], 80) } else { l }),
        language: opt(&v["language"]),
        created: line(&v["created_at"], 30),
        pushed: line(&v["pushed_at"], 30),
        archived: v["archived"] == true,
        fork: v["fork"] == true,
        homepage: opt(&v["homepage"]).filter(|u| http::https_host(u).is_some()),
        url: format!("https://github.com/{full_name}"),
        forks: v["forks_count"].as_u64().unwrap_or(0),
        topics: v["topics"].as_array().into_iter().flatten().map(|t| line(t, 50)).filter(|t| !t.is_empty()).take(12).collect(),
        icon: cached(&format!("icono {full_name}"), 30 * 24 * HOUR),
        full_name,
        ..Default::default()
    })
}

/// Las versiones con sus archivos. Anota cada archivo como descargable.
pub fn releases_from(v: &Value, repo: &str, host: Host) -> Vec<Release> {
    let base = format!("https://github.com/{repo}/releases/").to_ascii_lowercase();
    v.as_array()
        .into_iter()
        .flatten()
        .filter(|r| r["draft"] != true)
        .map(|r| {
            let tag = line(&r["tag_name"], 100);
            let date = line(&r["published_at"], 30);
            let prerelease = r["prerelease"] == true;
            let names: Vec<String> = r["assets"].as_array().into_iter().flatten().map(|a| line(&a["name"], 250)).collect();
            let mut assets: Vec<Asset> = r["assets"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|a| {
                    let name = line(&a["name"], 250);
                    let url = a["browser_download_url"].as_str().filter(|u| u.to_ascii_lowercase().starts_with(&base))?.to_string();
                    let kind = assets::shown_kind(&name);
                    if kind == Kind::Side {
                        return None;
                    }
                    let size = a["size"].as_u64().unwrap_or(0);
                    let updated = line(&a["updated_at"], 30);
                    let sha256 = a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit())).map(|h| h.to_ascii_lowercase());
                    let signature = assets::SIGNATURES.iter().map(|e| format!("{name}{e}")).find(|s| names.contains(s));
                    let origin = Origin { repo: repo.into(), tag: tag.clone(), date: date.clone(), prerelease, asset: name.clone(), updated: updated.clone() };
                    fetch::offer(&url, Offer { repo: repo.into(), name: Some(name.clone()), size: Some(size), modified: Some(updated.clone()), sha256, signature: signature.clone(), release: true, from: Some(origin) });
                    let downloads = a["download_count"].as_u64().unwrap_or(0);
                    Some(Asset { why: assets::why_not(kind, assets::arch_of(&name), host), name, url, size, updated, kind, signed: signature.is_some(), downloads })
                })
                .collect();
            assets.sort_by_key(|a| (a.why.is_some(), assets::rank(a.kind, &a.name, assets::arch_of(&a.name), host)));
            let name = line(&r["name"], 120);
            Release {
                name: if name.is_empty() { tag.clone() } else { name },
                date,
                prerelease,
                url: format!("https://github.com/{repo}/releases/tag/{}", encode(&tag)),
                tag,
                assets,
            }
        })
        .collect()
}

/// Las versiones de un proyecto por su nombre. Si se ha mudado, GitHub
/// contesta con las del nombre nuevo.
fn releases(repo: &str, host: Host, ttl: u64) -> Result<Vec<Release>, String> {
    let v: Value = serde_json::from_str(&api(&format!("/repos/{repo}/releases?per_page=10"), JSON, ttl)?).map_err(|e| e.to_string())?;
    let full = v[0]["html_url"].as_str().and_then(parse_repo).unwrap_or_else(|| repo.to_string());
    Ok(releases_from(&v, &full, host))
}

/// Porcentaje de cada lenguaje, de más a menos.
fn languages(repo: &str) -> Vec<(String, f64)> {
    let v: serde_json::Map<String, Value> = api(&format!("/repos/{repo}/languages"), JSON, 24 * HOUR).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let total: f64 = v.values().filter_map(Value::as_f64).sum();
    let mut l: Vec<(String, f64)> = v.iter().filter_map(|(k, n)| Some((k.chars().take(40).collect(), (n.as_f64()? * 1000.0 / total).round() / 10.0))).filter(|x| x.1 >= 1.0).collect();
    l.sort_by(|a, b| b.1.total_cmp(&a.1));
    l.truncate(5);
    l
}

/// Días desde 1970 de una fecha «2026-12-20T…».
fn day(iso: &str) -> Option<i64> {
    let mut p = iso.get(..10)?.split('-').map(|x| x.parse::<i64>().ok());
    let (y, m, d) = (p.next()??, p.next()??, p.next()??);
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    Some(era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468)
}

/// Lo que dicen los propios datos del proyecto. `today`: días desde 1970.
pub fn signals(r: &Repo, releases: &[Release], today: i64) -> Vec<Signal> {
    let mut v = vec![];
    let age = |d: &str| day(d).map(|d| today - d);
    if r.archived {
        v.push(Signal::new("warn", tr!("El autor ha archivado el proyecto: ya no recibe arreglos.")));
    }
    if r.fork {
        v.push(Signal::new("warn", tr!("Es una copia de otro proyecto, no el original.")));
    }
    if age(&r.created).is_some_and(|d| d < 90) {
        v.push(Signal::new("warn", tr!("Es muy nuevo: se creó hace menos de tres meses.")));
    }
    if releases.first().and_then(|x| age(&x.date)).is_some_and(|d| d > 730) {
        v.push(Signal::new("info", tr!("Su última versión tiene más de dos años.")));
    }
    if r.signed {
        v.push(Signal {
            detail: Some(tr!("Sirve para comprobar quién lo publicó. Linux Store avisa de que existe, pero no la comprueba.")),
            ..Signal::new("ok", tr!("Publica una firma o un certificado de origen de sus archivos."))
        });
    }
    v
}

fn today() -> i64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs() as i64 / 86400).unwrap_or(0)
}

// ---------- Servicios que opinan ----------

/// Nota de OpenSSF Scorecard (0 a 10) y fecha, si ha mirado el proyecto.
fn scorecard(repo: &str) -> Result<Option<f64>, String> {
    let url = format!("https://api.scorecard.dev/projects/github.com/{repo}");
    let text = match cached(&url, 24 * HOUR) {
        Some(t) => t,
        None => {
            let (code, resp) = http::get_status(&url, "application/json")?;
            let t = match code {
                200 => http::body(resp).ok().filter(|t| serde_json::from_str::<Value>(t).is_ok_and(|v| v.is_object())).ok_or("?")?,
                404 => "{}".into(),
                _ => return Err(format!("HTTP {code}")),
            };
            store(&url, &t);
            t
        }
    };
    let v: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    Ok(v["score"].as_f64().filter(|s| (0.0..=10.0).contains(s)))
}

/// Con coma en los idiomas que la usan.
fn decimal(n: f64) -> String {
    let s = format!("{n:.1}");
    if matches!(crate::i18n::current(), "en" | "ja" | "ko" | "zh") { s } else { s.replace('.', ",") }
}

/// ¿Esta app de Flathub sale de este proyecto? Lo dice la propia Flathub.
fn flathub_is(id: &str, repo: &str) -> bool {
    let Ok(v) = http::get_json(&format!("https://flathub.org/api/v2/appstream/{id}")) else { return false };
    let want = repo.to_ascii_lowercase();
    v["urls"].as_object().into_iter().flatten().filter_map(|(_, u)| parse_repo(u.as_str().filter(|u| u.contains("github.com/"))?)).any(|r| r.to_ascii_lowercase() == want)
}

// ---------- Comandos ----------

/// Portada, categorías y filtros: del catálogo que lleva la app, sin red.
#[tauri::command]
pub async fn gh_browse(state: St<'_>, filter: catalog::Filter) -> Result<catalog::Page, String> {
    let st = state.inner().clone();
    blocking(move || {
        if filter.hub && st.is_hidden("appimagehub") {
            return Err(tr!("Has quitado esta tienda en Ajustes."));
        }
        let p = catalog::browse(&filter, Host::detect(st.distro.family), today());
        st.allowed_media.hold().extend(p.repos.iter().filter_map(|r| r.icon.clone()));
        Ok(p)
    })
    .await
}

/// Color de cada lenguaje.
#[tauri::command]
pub async fn gh_colors() -> Result<std::collections::HashMap<String, String>, String> {
    blocking(|| Ok(catalog::colors().clone())).await
}

#[derive(Serialize)]
pub struct Found {
    repos: Vec<Repo>,
    total: u64,
    /// Hay más páginas (GitHub enseña como mucho mil resultados).
    more: bool,
}

const PER_PAGE: u64 = 30;

/// Busca en todo GitHub. `sort`: stars | updated | forks, o vacío (lo que más
/// se parece).
#[tauri::command]
pub async fn gh_search(state: St<'_>, query: String, language: Option<String>, sort: String, page: u64, fresh: Option<bool>) -> Result<Found, String> {
    let st = state.inner().clone();
    blocking(move || {
        let host = Host::detect(st.distro.family);
        let text = query.trim().chars().take(200).collect::<String>();
        let mut q = text.clone();
        if let Some(l) = language.as_deref().filter(|l| !l.contains(['"', '\\'])) {
            q.push_str(&format!(" language:\"{l}\""));
        }
        let sort = if ["stars", "updated", "forks"].contains(&sort.as_str()) { format!("&sort={sort}") } else { String::new() };
        let page = page.clamp(1, 1000 / PER_PAGE);
        let path = format!("/search/repositories?q={}{sort}&per_page={PER_PAGE}&page={page}", encode(&q));
        let v: Value = serde_json::from_str(&api(&path, JSON, if fresh == Some(true) { 0 } else { HOUR })?).map_err(|e| e.to_string())?;
        // Primero los que se llaman así y se sabe que se pueden instalar.
        let mut out = if page == 1 && language.is_none() && sort.is_empty() { catalog::named(&text, host, !st.is_hidden("appimagehub"), today()) } else { vec![] };
        for item in v["items"].as_array().into_iter().flatten() {
            if let Some(mut r) = repo_from(item) {
                // Ya vale como respuesta de la ficha: una consulta menos.
                store(&format!("{JSON} {API}/repos/{}", r.full_name), &item.to_string());
                if let Some(e) = catalog::find(&r.full_name) {
                    e.enrich(&mut r, host, today());
                }
                match out.iter_mut().find(|x| x.full_name.eq_ignore_ascii_case(&r.full_name)) {
                    Some(x) => *x = r,
                    None => out.push(r),
                }
            }
        }
        st.allowed_media.hold().extend(out.iter().filter_map(|r| r.icon.clone()));
        let total = v["total_count"].as_u64().unwrap_or(0);
        Ok(Found { more: page * PER_PAGE < total.min(1000), repos: out, total })
    })
    .await
}

#[tauri::command]
pub async fn gh_project(state: St<'_>, repo: String) -> Result<Project, String> {
    let st = state.inner().clone();
    blocking(move || {
        let full = parse_repo(&repo).ok_or_else(|| tr!("No es un proyecto de GitHub."))?;
        let host = Host::detect(st.distro.family);
        let (info, rel, read) = std::thread::scope(|s| {
            let rel = s.spawn(|| api(&format!("/repos/{full}/releases?per_page=10"), JSON, HOUR));
            let read = s.spawn(|| api(&format!("/repos/{full}/readme"), HTML, HOUR));
            let gone = || Err("—".to_string());
            (api(&format!("/repos/{full}"), JSON, HOUR), rel.join().unwrap_or_else(|_| gone()), read.join().unwrap_or_else(|_| gone()))
        });
        let mut repo = serde_json::from_str(&info?).ok().and_then(|v| repo_from(&v)).ok_or_else(|| tr!("No es un proyecto de GitHub."))?;
        // El nombre bueno: GitHub redirige los proyectos que se han mudado.
        let full = repo.full_name.clone();
        let (releases, releases_error) = match rel {
            Ok(t) => (releases_from(&serde_json::from_str(&t).unwrap_or_default(), &full, host), None),
            Err(e) => (vec![], Some(e)),
        };
        let (readme, readme_error) = match read {
            Ok(t) => (readme::blocks(&t, &full), None),
            Err(e) => (vec![], Some(e)),
        };
        match catalog::find(&full) {
            Some(e) => e.enrich(&mut repo, host, today()),
            None => {
                // No está en el catálogo: cuesta una consulta más.
                repo.languages = languages(&full);
                if let Some(u) = readme::logo(&readme, &repo.name) {
                    store(&format!("icono {full}"), &u);
                    repo.icon = Some(u);
                }
            }
        }
        // Lo de ahora manda sobre lo del catálogo.
        let last = releases.iter().map(|r| r.date.as_str()).max().unwrap_or("").max(repo.pushed.as_str()).to_string();
        repo.abandoned = repo.archived || catalog::old(&last, today());
        if let Some(r) = releases.iter().find(|r| !r.prerelease).or(releases.first()) {
            repo.downloads = Some(r.assets.iter().map(|a| a.downloads).sum()).filter(|n| *n > 0);
            repo.signed |= r.assets.iter().any(|a| a.signed);
        }
        st.allowed_media.hold().extend(readme::images(&readme).chain(repo.avatar.clone()).chain(repo.icon.clone()));
        for l in readme::spans(&readme).filter_map(|s| s.link.as_ref()).filter(|l| matches!(l.kind, "file" | "maybe")) {
            fetch::offer(&l.url, Offer { repo: full.clone(), ..Default::default() });
        }
        Ok(Project { signals: signals(&repo, &releases, today()), repo, releases, releases_error, readme, readme_error })
    })
    .await
}

/// Lo que dicen de él otros servicios: más lento, se enseña cuando llega.
#[tauri::command]
pub async fn gh_safety(state: St<'_>, repo: String, flathub: Vec<String>) -> Result<Vec<Signal>, String> {
    let st = state.inner().clone();
    blocking(move || {
        let full = parse_repo(&repo).ok_or_else(|| tr!("No es un proyecto de GitHub."))?;
        let name = full.split('/').nth(1).unwrap_or("").to_lowercase();
        let squash = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
        let mut ids: Vec<String> = {
            let ix = st.index.hold();
            let same = ix.search(&name, &["flatpak".into()], 8).unwrap_or_default().into_iter().filter(|e| squash(&e.name) == squash(&name) || squash(&e.id).ends_with(&squash(&name))).map(|e| e.id);
            flathub.into_iter().filter(|id| ix.get("flatpak", id).is_some()).chain(same).collect()
        };
        ids.dedup();
        ids.truncate(3);
        let (score, id) = std::thread::scope(|s| {
            let score = s.spawn(|| scorecard(&full));
            (score.join().unwrap_or(Err(String::new())), ids.into_iter().find(|id| flathub_is(id, &full)))
        });
        let mut v = vec![];
        if let Some(id) = id {
            v.push(Signal {
                flathub: Some(id),
                detail: Some(tr!("Instálala mejor desde allí: va firmada, aislada y se actualiza sola.")),
                ..Signal::new("ok", tr!("Esta app también está en Flathub."))
            });
        }
        v.push(match score {
            Ok(Some(n)) => Signal {
                detail: Some(tr!("Es una nota automática de cómo se cuida el proyecto (revisiones, dependencias, permisos). No dice si el programa es malicioso.")),
                ..Signal::new("info", tr!("Prácticas de seguridad: {n} de 10, según OpenSSF Scorecard.", n = decimal(n)))
            },
            Ok(None) => Signal::new("info", tr!("OpenSSF Scorecard, que puntúa la seguridad de proyectos, no ha evaluado este.")),
            Err(_) => Signal::new("info", tr!("No se ha podido preguntar a OpenSSF Scorecard.")),
        });
        Ok(v)
    })
    .await
}

/// Qué es un enlace de descarga, antes de bajarlo.
#[tauri::command]
pub async fn gh_look(state: St<'_>, url: String) -> Result<Look, String> {
    let host = Host::detect(state.distro.family);
    blocking(move || fetch::look(&url, host)).await
}

#[derive(Serialize, Clone)]
struct Progress<'a> {
    url: &'a str,
    done: u64,
    total: Option<u64>,
}

/// Descarga y revisa. No instala nada.
#[tauri::command]
pub async fn gh_download(app: AppHandle, state: St<'_>, url: String) -> Result<Report, String> {
    let st = state.inner().clone();
    blocking(move || {
        let host = Host::detect(st.distro.family);
        let mut r = fetch::download(&url, host, |done, total| {
            let _ = app.emit("gh-download", Progress { url: &url, done, total });
        })?;
        // Un paquete con el nombre de uno de la distro ocuparía su lugar.
        if let Some(p) = r.package.as_ref() {
            if let Some(s) = &p.source {
                if st.index.hold().get(s, &p.id).is_some() {
                    r.warnings.push(tr!("Tu distro ya tiene un paquete «{name}» firmado: este ocuparía su lugar.", name = p.id));
                }
            }
        }
        Ok(r)
    })
    .await
}

#[tauri::command]
pub async fn gh_cancel(url: String) -> Result<(), String> {
    fetch::cancel(&url);
    Ok(())
}

/// Instala lo descargado, si sigue siendo el archivo que se revisó. Devuelve
/// el lanzador creado (AppImage) o nada si queda como tarea en cola.
#[tauri::command]
pub async fn gh_install(state: St<'_>, url: String, sha256: String, replace: bool) -> Result<Option<String>, String> {
    let st = state.inner().clone();
    blocking(move || {
        let r = fetch::reviewed(&url, &sha256)?;
        if let Some(e) = r.why {
            return Err(e);
        }
        let Some(p) = r.package else {
            let id = crate::appimage::install(&r.path, &sha256, replace)?;
            // Sin esto solo se pierden los avisos de versiones nuevas.
            if let Some(o) = fetch::origin_of(&url, &sha256) {
                if let Err(e) = track::remember(&id, &o) {
                    crate::note!("github: {e}");
                }
            }
            return Ok(Some(id));
        };
        let src = st.source(p.source.as_deref().unwrap_or("flatpak"))?;
        // Lo que arrastre el paquete sí viene de los repositorios, firmado.
        crate::commands::require_verified(&src)?;
        let steps = crate::localpkg::unsigned_steps(&p)?;
        let id = if p.id.is_empty() { p.name.clone() } else { p.id.clone() };
        st.jobs.enqueue(Job { kind: JobKind::Install, source: src, target: Some(id), name: p.name, steps })?;
        Ok(None)
    })
    .await
}

#[derive(Serialize)]
pub struct GhUpdates {
    updates: Vec<GhUpdate>,
    /// Proyectos que no han contestado.
    notes: Vec<String>,
}

/// Versiones nuevas de los AppImage instalados desde aquí. Se pregunta una vez
/// al día, o cada hora como mucho si se pide a mano.
#[tauri::command]
pub async fn gh_updates(state: St<'_>, now: bool) -> Result<GhUpdates, String> {
    let host = Host::detect(state.distro.family);
    blocking(move || {
        let (updates, notes) = track::check(host, if now { HOUR } else { 24 * HOUR });
        Ok(GhUpdates { updates, notes })
    })
    .await
}

/// Lo deja en la carpeta de descargas, sin instalar. Devuelve dónde.
#[tauri::command]
pub async fn gh_save(url: String, sha256: String) -> Result<String, String> {
    blocking(move || fetch::save(&url, &sha256)).await
}

#[tauri::command]
pub async fn gh_discard(url: String) -> Result<(), String> {
    blocking(move || {
        fetch::discard(&url);
        Ok(())
    })
    .await
}

/// Abre una página en el navegador.
#[tauri::command]
pub async fn open_link(url: String) -> Result<(), String> {
    blocking(move || crate::launch::open_url(&url)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::distro::Family;

    #[test]
    fn nombres_de_proyecto() {
        for s in ["localsend/localsend", "https://github.com/localsend/localsend", "github.com/localsend/localsend.git", "https://github.com/localsend/localsend/releases/tag/v1?x#y"] {
            assert_eq!(parse_repo(s).as_deref(), Some("localsend/localsend"), "{s}");
        }
        for s in ["localsend", "", "a b/c", "../x", "a/..", "https://evil.com/a/b", "a/b\"c"] {
            assert_eq!(parse_repo(s), None, "{s}");
        }
        assert_eq!(encode("a b&c=ñ"), "a%20b%26c%3D%C3%B1");
    }

    #[test]
    fn versiones() {
        let host = Host { family: Family::Arch, arch: "x86_64", flatpak: true };
        let d = format!("sha256:{}", "A".repeat(64));
        let v = serde_json::json!([
            {"tag_name": "v2", "name": "", "published_at": "2026-12-12T13:22:09Z", "prerelease": false, "assets": [
                {"name": "a.exe", "size": 1, "browser_download_url": "https://github.com/o/r/releases/download/v2/a.exe"},
                {"name": "a-arm64.AppImage", "size": 1, "browser_download_url": "https://github.com/o/r/releases/download/v2/a-arm64.AppImage"},
                {"name": "a-x86_64.AppImage", "size": 5, "digest": d, "browser_download_url": "https://github.com/O/R/releases/download/v2/a-x86_64.AppImage"},
                {"name": "a-x86_64.AppImage.sig", "size": 1, "browser_download_url": "https://github.com/o/r/releases/download/v2/a-x86_64.AppImage.sig"},
                {"name": "falso.AppImage", "size": 1, "browser_download_url": "https://evil.example/falso.AppImage"}
            ]},
            {"tag_name": "v3", "draft": true, "assets": []}
        ]);
        let r = releases_from(&v, "o/r", host);
        assert_eq!((r.len(), r[0].name.as_str()), (1, "v2"));
        let a = &r[0].assets;
        assert_eq!(a.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["a-x86_64.AppImage", "a-arm64.AppImage", "a.exe"]);
        assert!(a[0].why.is_none() && a[1].why.is_some() && a[2].why.is_some());
        let o = fetch::offered(&a[0].url).unwrap();
        assert_eq!((o.sha256.unwrap().len(), o.signature.as_deref()), (64, Some("a-x86_64.AppImage.sig")));
    }

    #[test]
    fn avisos_del_proyecto() {
        assert_eq!(day("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(day("2026-12-20"), Some(20807));
        let r = Repo { created: "2026-11-01T00:00:00Z".into(), archived: true, fork: true, ..Default::default() };
        assert_eq!(signals(&r, &[], 20807).len(), 3);
        let r = Repo { created: "2020-11-01T00:00:00Z".into(), ..Default::default() };
        assert!(signals(&r, &[], 20807).is_empty());
    }

    /// Contra los servicios de verdad: cargo test -- --ignored servicios_reales --nocapture
    #[test]
    #[ignore]
    fn servicios_reales() {
        println!("obs {:?}", scorecard("obsproject/obs-studio"));
        println!("localsend {:?}", scorecard("localsend/localsend"));
        assert!(flathub_is("org.localsend.localsend_app", "localsend/localsend"));
        assert!(!flathub_is("org.localsend.localsend_app", "otro/localsend"));
        println!("eicar {:?}", fetch::flagged_by("275a021bbfb6489e54d471899f7db9d1663fc695ec2fe2a2c4538aabf651fd0f"));
        let host = Host::detect(crate::distro::detect().family);
        for repo in ["localsend/localsend", "neovim/neovim", "obsproject/obs-studio"] {
            let r = releases_from(&serde_json::from_str(&api(&format!("/repos/{repo}/releases?per_page=10"), JSON, HOUR).unwrap()).unwrap(), repo, host);
            for x in r.iter().take(1) {
                println!("{repo} {}", x.tag);
                for a in &x.assets {
                    println!("  {:60} {:?} {}", a.name, a.kind, a.why.as_deref().unwrap_or("SÍ"));
                }
            }
            let b = readme::blocks(&api(&format!("/repos/{repo}/readme"), HTML, HOUR).unwrap(), repo);
            println!("  README: {} bloques", b.len());
            for l in readme::spans(&b).filter_map(|s| s.link.as_ref().map(|l| (l, &s.text))).filter(|(l, _)| l.kind != "web") {
                println!("    {} {:?} {}", l.0.kind, l.1, l.0.url);
            }
        }
    }

    #[test]
    fn respuestas_rotas() {
        let host = Host { family: Family::Arch, arch: "x86_64", flatpak: true };
        let repo = r#"{"full_name":"o/r","owner":{"avatar_url":"https://avatars.githubusercontent.com/u/1"},"stargazers_count":5,"license":{"spdx_id":"MIT"},"language":"Rust","created_at":"2026-01-01T00:00:00Z","pushed_at":"2026-01-01T00:00:00Z","archived":false,"topics":["a"]}"#;
        let rel = r#"[{"tag_name":"v1","published_at":"2026-01-01T00:00:00Z","name":"Uno","html_url":"https://github.com/o/r/releases/tag/v1","assets":[{"name":"a-x86_64.AppImage","browser_download_url":"https://github.com/o/r/releases/download/v1/a-x86_64.AppImage","size":5,"updated_at":"2026-01-01T00:00:00Z","digest":"sha256:00","download_count":3}]}]"#;
        let html = r##"<h1 align="center">T</h1><p><img src="a.png" width="20"><a href="#x">y</a></p><ul><li>z</li></ul><table><tr><td>1</td></tr></table><pre><code>x</code></pre>"##;
        let t = std::time::Instant::now();
        for bad in crate::keep::broken(repo).iter().chain(&crate::keep::broken(rel)).chain(&crate::keep::broken(html)) {
            readme::blocks(bad, "o/r");
            let Ok(v) = serde_json::from_str::<Value>(bad) else { continue };
            if let Some(r) = repo_from(&v) {
                assert_eq!(parse_repo(&r.full_name).as_deref(), Some(r.full_name.as_str()));
                signals(&r, &releases_from(&v, "o/r", host), 20_000);
            }
            for a in releases_from(&v, "o/r", host).iter().flat_map(|r| &r.assets) {
                assert!(a.url.starts_with("https://github.com/o/r/releases/"));
            }
        }
        // Lo que no es lo pedido ni se usa ni se guarda encima de lo bueno.
        let (r, l) = ("/repos/o/r", "/repos/o/r/releases?per_page=10");
        assert!(makes_sense(r, JSON, repo) && makes_sense(l, JSON, rel) && makes_sense(l, JSON, "[]") && makes_sense("/search/repositories?q=a", JSON, r#"{"items":[]}"#));
        for (p, bad) in [(r, "{}"), (r, rel), (l, repo), (l, "[{}]"), (l, ""), (l, &rel[..40]), (r, "<html>"), ("/search/repositories?q=a", "{}"), ("/repos/o/r/languages", "[]")] {
            assert!(!makes_sense(p, JSON, bad), "{p} {bad}");
        }
        assert!(!makes_sense("/repos/o/r/readme", HTML, " "));
        assert!(t.elapsed() < Duration::from_secs(60), "{:?}", t.elapsed());
    }
}
