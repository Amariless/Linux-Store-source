//! Tienda itch.io. Está en su propia carpeta porque es lo que más fácil puede
//! dejar de funcionar: depende de un servicio y de un programa (butler) de
//! otros. Todo lo que hay que saber para arreglarla está en itch/LEEME.md.
//!
//! Con el resto de la app solo se toca en esto: los comandos de aquí abajo, los
//! avisos «job» e «installed-changed», y `STATE.allowed_media` para las
//! imágenes. Ningún fallo de aquí llega a las demás pestañas.

use crate::keep::Hold;
pub mod archivo;
pub mod butler;
pub mod config;
pub mod entrar;
pub mod juegos;
pub mod problema;
pub mod ventana;
pub mod web;

use crate::commands::St;
use crate::jobs::{JobEvent, JobKind};
use crate::meter::Stage;
use juegos::Game;
use problema::{Kind, Problem};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};
use tauri::{AppHandle, Emitter};

type R<T> = Result<T, Problem>;

async fn run<T: Send + 'static>(f: impl FnOnce() -> R<T> + Send + 'static) -> R<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

// ---------- Estado ----------

#[derive(Serialize)]
pub struct Status {
    /// butler en uso, y el que se ha probado con esta versión.
    butler: Option<String>,
    tested: String,
    /// itch.io tiene butler para este procesador.
    supported: bool,
    user: Option<User>,
    /// Se puede entrar desde el navegador (hay aplicación registrada).
    browser: bool,
    purchases_page: String,
    keys_page: String,
    register_page: String,
    isolate: bool,
    orders: Vec<String>,
    prices: Vec<String>,
    platforms: Vec<String>,
    adult_tags: Vec<String>,
}

#[derive(Serialize, Clone, Debug)]
pub struct User {
    id: i64,
    name: String,
    /// El de su dirección (nombre.itch.io).
    username: String,
    url: String,
    /// Su foto.
    cover: Option<String>,
    /// Publica juegos.
    developer: bool,
}

fn user_from(p: &Value) -> Option<User> {
    let u = &p["user"];
    let name = [&u["displayName"], &u["username"]].into_iter().filter_map(|v| v.as_str()).find(|s| !s.is_empty())?;
    let s = |k: &str| u[k].as_str().filter(|s| !s.is_empty()).map(String::from);
    Some(User {
        id: p["id"].as_i64()?,
        name: name.into(),
        username: s("username").unwrap_or_default(),
        url: s("url").filter(|u| web::is_page(&format!("{u}/"))).unwrap_or_default(),
        cover: s("stillCoverUrl").or_else(|| s("coverUrl")).filter(|u| crate::http::https_host(u).is_some()),
        developer: u["developer"].as_bool().unwrap_or(false),
    })
}

/// Quién ha entrado. No pregunta a itch.io: lo tiene guardado butler.
fn user() -> R<Option<User>> {
    static KNOWN: Mutex<Option<(SystemTime, Option<User>)>> = Mutex::new(None);
    // Sin butler no hay sesión; y si sus datos no han cambiado, es el de antes.
    if butler::installed().is_none() {
        return Ok(None);
    }
    let stamp = [butler::db(), butler::db().with_extension("db-wal")].iter().filter_map(|p| std::fs::metadata(p).ok()?.modified().ok()).max();
    let Some(stamp) = stamp else { return Ok(None) };
    if let Some((s, u)) = KNOWN.hold().as_ref() {
        if *s == stamp {
            return Ok(u.clone());
        }
    }
    let v = butler::call("Profile.List", json!({}))?;
    let list = v["profiles"].as_array().ok_or_else(|| Problem::butler("Profile.List"))?;
    let u = list.iter().max_by_key(|p| p["lastConnected"].as_str().unwrap_or("").to_string()).and_then(user_from);
    *KNOWN.hold() = Some((stamp, u.clone()));
    Ok(u)
}

fn profile() -> R<i64> {
    user()?.map(|u| u.id).ok_or_else(Problem::login)
}

#[tauri::command]
pub async fn itch_status(state: St<'_>) -> R<Status> {
    let st = state.inner().clone();
    // Por si hay un arreglo publicado: sin esperarlo.
    std::thread::spawn(|| config::refresh(Duration::from_secs(24 * 3600)));
    run(move || {
        let c = config::get();
        let user = user().unwrap_or_else(|e| {
            crate::note!("[itch] {e}");
            None
        });
        allow(&st, user.iter().filter_map(|u| u.cover.clone()));
        Ok(Status {
            butler: butler::installed(),
            tested: c.butler.version.clone(),
            supported: butler::channel().is_some(),
            user,
            browser: !c.oauth.client_id.is_empty(),
            purchases_page: c.purchases_page.clone(),
            keys_page: c.keys_page.clone(),
            register_page: c.register_page.clone(),
            isolate: juegos::can_isolate(),
            orders: c.orders.clone(),
            prices: c.prices.clone(),
            platforms: c.platforms.iter().map(|p| p.0.clone()).collect(),
            adult_tags: c.adult_tags.clone(),
        })
    })
    .await
}

#[derive(Serialize, Clone)]
struct Progress {
    done: u64,
    total: Option<u64>,
}

fn setup(app: &AppHandle, version: &str) -> R<()> {
    let mut last = Instant::now();
    butler::download(version, |done, total| {
        if last.elapsed() > Duration::from_millis(120) {
            last = Instant::now();
            let _ = app.emit("itch-setup", Progress { done, total });
        }
    })
}

/// Baja butler: el probado, o `version` si se ha pedido otro más nuevo.
#[tauri::command]
pub async fn itch_setup(app: AppHandle, version: Option<String>) -> R<()> {
    run(move || {
        if let Some(v) = version {
            return setup(&app, &v);
        }
        let tested = &config::get().butler.version;
        setup(&app, tested).or_else(|e| {
            // Si ya no está para descargar o no arranca aquí, el último que
            // publiquen, que se comprueba igual antes de usarlo. Si es que el
            // archivo no era el esperado, no se prueba nada más.
            let v = if matches!(e.kind, Kind::Format | Kind::Butler) { butler::latest().ok().filter(|v| v != tested) } else { None };
            v.ok_or(()).and_then(|v| setup(&app, &v).map_err(|_| ())).map_err(|_| e)
        })
    })
    .await
}

/// Intenta arreglarse solo cuando itch.io o butler han cambiado: un arreglo
/// publicado o, si lo que falla es butler, uno más nuevo. true si ha cambiado
/// algo y merece la pena volver a probar.
#[tauri::command]
pub async fn itch_heal(app: AppHandle, butler: bool) -> R<bool> {
    run(move || {
        if config::refresh(Duration::from_secs(600)) {
            return Ok(true);
        }
        if !butler || butler::installed().is_none() {
            return Ok(false);
        }
        let Some(v) = newer()? else { return Ok(false) };
        setup(&app, &v).map(|_| true)
    })
    .await
}

/// La búsqueda de itch.io, en la misma ventana. Su robots.txt pide que no se lea
/// con programas: aquí la ve una persona, como en cualquier navegador.
#[tauri::command]
pub async fn itch_web_search(app: AppHandle, query: String) -> R<()> {
    let q = web::encode(&query.trim().chars().take(100).collect::<String>());
    ventana::open(&app, &format!("{}/search?q={q}", config::get().site))
}

/// La página de itch.io en una ventana de la app (ventana.rs).
#[tauri::command]
pub async fn itch_web(app: AppHandle, url: Option<String>) -> R<()> {
    ventana::open(&app, &url.unwrap_or_else(|| format!("{}/games/platform-linux", config::get().site)))
}

/// Una versión de butler más nueva que la que se usa, por si esa ha dejado de
/// funcionar. None si no la hay o es de otra generación (hay que actualizar la
/// app).
#[tauri::command]
pub async fn itch_newer() -> R<Option<String>> {
    run(newer).await
}

fn newer() -> R<Option<String>> {
    let v = butler::latest()?;
    let n = |v: &str| v.split('.').filter_map(|x| x.parse::<u32>().ok()).collect::<Vec<_>>();
    let now = butler::installed().unwrap_or_else(|| config::get().butler.version.clone());
    Ok((n(&v) > n(&now) && n(&v).first() == n(&now).first()).then_some(v))
}

/// Aparta los datos de butler (hay que volver a entrar).
#[tauri::command]
pub async fn itch_reset() -> R<()> {
    run(butler::reset).await
}

// ---------- Cuenta ----------

#[tauri::command]
pub async fn itch_login_browser() -> R<()> {
    run(|| {
        let c = entrar::browser(crate::launch::open_url)?;
        butler::call("Profile.LoginWithOAuthCode", json!({ "code": c.code, "codeVerifier": c.verifier, "redirectUri": c.redirect, "clientId": config::get().oauth.client_id })).map(|_| ())
    })
    .await
}

#[tauri::command]
pub async fn itch_login_cancel() {
    entrar::cancel();
}

/// Entrar con una clave de API creada en itch.io. No se guarda aquí ni se
/// escribe en ningún registro: pasa a butler y ya está.
#[tauri::command]
pub async fn itch_login_key(key: String) -> R<()> {
    run(move || butler::call("Profile.LoginWithAPIKey", json!({ "apiKey": key.trim() })).map(|_| ())).await
}

/// Pone al día el nombre y la foto: butler guarda los del día en que se entró.
#[tauri::command]
pub async fn itch_me() -> R<()> {
    run(|| butler::call("Profile.UseSavedLogin", json!({ "profileId": profile()? })).map(|_| ())).await
}

#[tauri::command]
pub async fn itch_logout() -> R<()> {
    run(|| {
        if let Some(u) = user()? {
            butler::call("Profile.Forget", json!({ "profileId": u.id }))?;
        }
        Ok(())
    })
    .await
}

// ---------- Explorar ----------

fn allow(st: &crate::commands::AppState, urls: impl Iterator<Item = String>) {
    st.allowed_media.hold().extend(urls);
}

#[tauri::command]
pub async fn itch_list(state: St<'_>, filter: web::Filter, page: u32) -> R<web::List> {
    let st = state.inner().clone();
    run(move || {
        let l = web::list(&filter, page)?;
        allow(&st, l.items.iter().filter_map(|i| i.cover.clone()));
        Ok(l)
    })
    .await
}

/// Todas las etiquetas de itch.io, de más a menos usadas. Da las que haya y, si
/// son de hace tiempo, las pone al día por detrás (avisa con «itch-tags»).
#[tauri::command]
pub async fn itch_tags(app: AppHandle) -> R<Vec<web::Tag>> {
    run(move || {
        std::thread::spawn(move || match web::refresh_tags() {
            Ok(Some(v)) => {
                let _ = app.emit("itch-tags", v);
            }
            Ok(None) => {}
            Err(e) => crate::note!("[itch] etiquetas: {e}"),
        });
        Ok(web::tags())
    })
    .await
}

/// La nota de esos juegos y si son para adultos. Sin `ask` no sale a internet.
#[tauri::command]
pub async fn itch_facts(urls: Vec<String>, ask: bool, tags: bool) -> R<HashMap<String, web::Facts>> {
    run(move || Ok(web::facts(&urls, ask, tags))).await
}

/// Un juego como lo da la API → la misma tarjeta que en las listas. butler
/// escribe los nombres de otra manera (shortText por short_text) y pasa las
/// plataformas de «traits» («p_linux») a su propio apartado.
fn item_from(g: &Value) -> Option<web::Item> {
    let raw = |k: &str| {
        let low: String = k.chars().flat_map(|c| if c.is_ascii_uppercase() { vec!['_', c.to_ascii_lowercase()] } else { vec![c] }).collect();
        g.get(k).or_else(|| g.get(&low)).filter(|v| !v.is_null()).unwrap_or(&Value::Null)
    };
    let s = |k: &str| raw(k).as_str().filter(|s| !s.is_empty()).map(String::from);
    let url = s("url").filter(|u| web::is_page(u))?;
    let author = crate::http::https_host(&url).and_then(|h| h.split('.').next().map(String::from)).unwrap_or_default();
    let was = raw("minPrice").as_i64().unwrap_or(0).max(0);
    let rate = g["sale"]["rate"].as_f64().filter(|r| (0.0..=100.0).contains(r)).unwrap_or(0.0);
    let cents = (was as f64 * (1.0 - rate / 100.0)).round() as i64;
    let money = |c: i64| (c > 0).then(|| format!("${}.{:02}", c / 100, c % 100));
    // Los que se juegan en su página van por su tipo, no como plataforma.
    let web = matches!(g["type"].as_str(), Some("html" | "flash" | "unity" | "java"));
    let traits = |k: &str| g["traits"].as_array().is_some_and(|t| t.iter().any(|x| x.as_str().is_some_and(|x| x.strip_prefix("p_") == Some(k))));
    let on = |k: &str| g["platforms"][k].as_str().is_some_and(|v| !v.is_empty()) || g["platforms"][k] == true || traits(k);
    Some(web::Item {
        title: s("title")?,
        text: s("shortText").unwrap_or_default(),
        cover: s("stillCoverUrl").or_else(|| s("coverUrl")).filter(|u| crate::http::https_host(u).is_some()),
        price: money(cents),
        amount: cents as f64 / 100.0,
        // butler lo da siempre en centavos de dólar.
        currency: "USD".into(),
        full: money(was).filter(|_| cents < was),
        off: if cents < was { rate as u32 } else { 0 },
        updated: None,
        platforms: [("linux", "linux"), ("windows", "windows"), ("osx", "mac")].iter().filter(|p| on(p.0)).map(|p| p.1.to_string()).chain(web.then(|| "web".to_string())).collect(),
        author,
        url,
        ..Default::default()
    })
}

/// Busca por nombre en itch.io, con la sesión del usuario: su página de búsqueda
/// está vetada a los programas y butler solo mira lo que ya conoce (lo de la
/// cuenta y lo que se ha abierto), que es a lo que se recurre si itch.io falla.
#[tauri::command]
pub async fn itch_search(state: St<'_>, query: String, page: u32) -> R<web::List> {
    let st = state.inner().clone();
    run(move || {
        let id = profile()?;
        let found = butler::session_key(id).ok_or_else(Problem::login).and_then(|k| web::search(&query, page, &k)).and_then(|v| {
            // Contesta, pero ya no se entiende nada de lo que trae.
            let g = v["games"].as_array().into_iter().flatten();
            if g.clone().next().is_some() && g.clone().all(|x| item_from(x).is_none()) { Err(Problem::format("search/games")) } else { Ok(v) }
        });
        let read = |v: &Value| v["games"].as_array().into_iter().flatten().filter_map(item_from).collect::<Vec<_>>();
        let mut l = match found {
            Ok(v) => {
                let n = v["games"].as_array().map_or(0, Vec::len);
                let items = read(&v);
                let full = v["per_page"].as_u64().map_or(n >= 10, |p| n as u64 >= p);
                web::List { more: full, items, stale: None }
            }
            Err(e) if page > 1 => return Err(e),
            Err(e) => {
                let v = butler::call("Search.Games", json!({ "profileId": id, "query": query.trim() }))?;
                web::List { items: read(&v), more: false, stale: Some(e) }
            }
        };
        web::known(&mut l.items);
        allow(&st, l.items.iter().filter_map(|i| i.cover.clone()));
        Ok(l)
    })
    .await
}

/// Los juegos de la cuenta: comprados o reclamados.
fn keys() -> R<Vec<Value>> {
    let id = profile()?;
    let (mut out, mut cursor) = (vec![], Value::Null);
    for _ in 0..20 {
        let mut p = json!({ "profileId": id, "limit": 100, "fresh": cursor.is_null() });
        if !cursor.is_null() {
            p["cursor"] = cursor;
        }
        let mut v = butler::call("Fetch.ProfileOwnedKeys", p)?;
        let items = v["items"].as_array_mut().ok_or_else(|| Problem::butler("Fetch.ProfileOwnedKeys"))?;
        out.extend(items.iter_mut().map(|k| k["game"].take()));
        cursor = v["nextCursor"].clone();
        if cursor.as_str().is_none_or(str::is_empty) {
            break;
        }
    }
    Ok(out)
}

/// ¿Es suyo este juego de pago?
#[derive(Serialize, Debug, PartialEq)]
pub struct Own {
    owned: bool,
    /// Hay algo que instalar sin comprarlo.
    demo: bool,
}

fn own(game: i64) -> R<Own> {
    let ups = get_uploads(game)?.1;
    // Quien no lo tiene solo ve las demos.
    let owned = ups.iter().any(|u| !u.0.demo) || keys()?.iter().any(|g| g["id"] == game);
    Ok(Own { owned, demo: ups.iter().any(|u| u.0.demo) })
}

#[tauri::command]
pub async fn itch_own(game: i64) -> R<Own> {
    run(move || own(game)).await
}

/// Lo que ha comprado o reclamado con su cuenta, lo más nuevo arriba.
#[tauri::command]
pub async fn itch_library(state: St<'_>) -> R<Vec<web::Item>> {
    let st = state.inner().clone();
    run(move || {
        let mut out: Vec<web::Item> = keys()?.iter().filter_map(item_from).collect();
        web::known(&mut out);
        allow(&st, out.iter().filter_map(|i| i.cover.clone()));
        Ok(out)
    })
    .await
}

#[tauri::command]
pub async fn itch_page(state: St<'_>, url: String) -> R<web::Page> {
    let st = state.inner().clone();
    run(move || {
        let p = web::page(&url)?;
        allow(&st, web::images(&p));
        Ok(p)
    })
    .await
}

// ---------- Instalar ----------

#[derive(Serialize, Clone, Debug)]
pub struct Upload {
    id: i64,
    name: String,
    file: String,
    size: u64,
    demo: bool,
    /// «x86_64», «i386»… vacío si itch.io no lo dice.
    arch: String,
    date: String,
    version: String,
}

/// Los archivos para Linux que esta cuenta puede descargar, el mejor primero.
fn uploads(v: &Value) -> R<Vec<(Upload, Value)>> {
    // Una lista vacía llega a veces como null.
    if v["game"].is_null() {
        return Err(Problem::butler("Install.GetUploads"));
    }
    let other = match std::env::consts::ARCH {
        "x86_64" => "arm64",
        _ => "amd64",
    };
    let mut out: Vec<(Upload, Value)> = v["uploads"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|u| {
            let arch = u["platforms"]["linux"].as_str().filter(|a| !a.is_empty() && *a != other)?;
            let kind = u["type"].as_str().unwrap_or("default");
            if !matches!(kind, "default" | "" | "java" | "other") {
                return None;
            }
            let s = |v: &Value| v.as_str().unwrap_or("").to_string();
            let date = s(&u["updatedAt"]).chars().take(10).collect::<String>();
            let b = &u["build"];
            let version = [s(&b["userVersion"]), b["version"].as_i64().map(|n| format!("#{n}")).unwrap_or_default(), date.clone()].into_iter().find(|v| !v.is_empty()).unwrap_or_default();
            let file = s(&u["filename"]);
            let up = Upload {
                id: u["id"].as_i64()?,
                name: Some(s(&u["displayName"])).filter(|n| !n.is_empty()).unwrap_or_else(|| file.clone()),
                file,
                size: u["size"].as_u64().unwrap_or(0),
                demo: u["demo"].as_bool().unwrap_or(false),
                arch: if arch == "all" { String::new() } else { arch.into() },
                date,
                version,
            };
            Some((up, u.clone()))
        })
        .collect();
    // El juego antes que la demo, y lo último antes que lo viejo.
    out.sort_by(|a, b| a.0.demo.cmp(&b.0.demo).then(b.0.date.cmp(&a.0.date)));
    Ok(out)
}

fn get_uploads(game: i64) -> R<(Value, Vec<(Upload, Value)>)> {
    let v = butler::call("Install.GetUploads", json!({ "gameId": game, "profileId": profile()? }))?;
    let u = uploads(&v)?;
    Ok((v["game"].clone(), u))
}

#[derive(Serialize)]
pub struct Offer {
    uploads: Vec<Upload>,
    /// Cuesta dinero y la cuenta no lo tiene (como mucho, la demo).
    buy: bool,
    free_space: Option<u64>,
}

#[tauri::command]
pub async fn itch_offer(game: i64) -> R<Offer> {
    run(move || {
        let (g, u) = get_uploads(game)?;
        let price = g["minPrice"].as_i64().unwrap_or(0) > 0;
        let buy = price && u.iter().all(|u| u.0.demo) && !keys()?.iter().any(|g| g["id"] == game);
        Ok(Offer { buy, uploads: u.into_iter().map(|u| u.0).collect(), free_space: free_space() })
    })
    .await
}

fn free_space() -> Option<u64> {
    let out = crate::exec::run_capture(&crate::exec::CommandSpec::new(crate::exec::system_bin("df")?, &["-B1", "--output=avail"]).arg(juegos::dir().to_string_lossy().to_string())).ok()?;
    out.1.lines().nth(1)?.trim().parse().ok()
}

/// La carpeta de los juegos, como la conoce butler.
fn location() -> R<String> {
    let want = juegos::dir().to_string_lossy().to_string();
    let v = butler::call("Install.Locations.List", json!({}))?;
    let known = v["installLocations"].as_array().into_iter().flatten().find(|l| l["path"].as_str() == Some(&want)).and_then(|l| l["id"].as_str().map(String::from));
    if let Some(id) = known {
        return Ok(id);
    }
    let v = butler::call("Install.Locations.Add", json!({ "path": want }))?;
    v["installLocation"]["id"].as_str().map(String::from).ok_or_else(|| Problem::butler("Install.Locations.Add"))
}

/// Las tareas de aquí van con las demás en el panel de la app, con números
/// que no chocan con los suyos.
pub const FIRST_JOB: u64 = 1 << 40;

#[derive(Default)]
struct Task {
    cancelled: AtomicBool,
    /// Cómo llama butler a la descarga en marcha.
    install: Mutex<Option<String>>,
}

/// Por número de tarea: el juego y su estado.
type Tasks = Mutex<HashMap<u64, (i64, Arc<Task>)>>;

fn tasks() -> &'static Tasks {
    static T: std::sync::OnceLock<Tasks> = std::sync::OnceLock::new();
    T.get_or_init(Default::default)
}

pub fn working() -> usize {
    tasks().hold().len()
}

type Emit = Arc<dyn Fn(&JobEvent) + Send + Sync>;

struct Reporter {
    emit: Emit,
    ev: JobEvent,
    last: Instant,
}

impl Reporter {
    fn send(&mut self, line: Option<String>) {
        self.last = Instant::now();
        self.ev.line = line;
        (self.emit)(&self.ev);
    }
    /// Lo que cuenta butler mientras trabaja.
    fn note(&mut self, method: &str, p: &Value) {
        match method {
            "Log" => {
                if p["level"] != "debug" {
                    if let Some(m) = p["message"].as_str() {
                        self.send(Some(m.to_string()));
                    }
                }
            }
            "Progress" if self.last.elapsed() > Duration::from_millis(200) => {
                self.ev.progress = p["progress"].as_f64().map(|x| x.clamp(0.0, 1.0) as f32);
                self.ev.speed = p["bps"].as_f64().filter(|b| *b > 0.0).map(|b| b as u64);
                self.ev.eta = p["eta"].as_f64().filter(|b| *b > 0.0).map(|b| b as u64);
                self.send(None);
            }
            "TaskStarted" => {
                // Descarga y descomprime a la vez: para butler es todo «install».
                self.ev.phase = Some(tr!("Descargando e instalando"));
                self.ev.stage = Stage::Download;
                self.send(None);
            }
            _ => {}
        }
    }
}

/// Pone una tarea en la cola: una a la vez.
fn enqueue(emit: Emit, kind: JobKind, game: i64, name: String, work: impl FnOnce(&Task, &mut Reporter) -> R<()> + Send + 'static, done: impl FnOnce() + Send + 'static) -> R<u64> {
    static NEXT: AtomicU64 = AtomicU64::new(FIRST_JOB);
    static ONE: Mutex<()> = Mutex::new(());
    let task = Arc::new(Task::default());
    let id = {
        let mut t = tasks().hold();
        if t.values().any(|t| t.0 == game) {
            return Err(tr!("«{a}» ya está en la cola.", a = name).into());
        }
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        t.insert(id, (game, task.clone()));
        id
    };
    let ev = JobEvent { id, kind, source: "itch".into(), target: Some(game.to_string()), name, state: "queued".into(), progress: None, phase: None, stage: Stage::Prepare, speed: None, eta: None, finished: vec![], line: None, error: None, cancellable: true };
    let mut r = Reporter { emit, ev, last: Instant::now() };
    r.send(None);
    std::thread::spawn(move || {
        let _one = ONE.hold();
        let res = if task.cancelled.load(Ordering::SeqCst) {
            Err(Problem::new(Kind::Cancelled, String::new()))
        } else {
            r.ev.state = "running".into();
            r.ev.phase = Some(tr!("Preparando"));
            r.send(None);
            // Un fallo inesperado no puede dejar la tarea en marcha para siempre.
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&task, &mut r)))
                .unwrap_or_else(|_| Err(Problem::new(Kind::Other, tr!("Ha fallado algo inesperado. No se ha cambiado ningún archivo que no sea de Linux Store."))))
        };
        tasks().hold().remove(&id);
        r.ev.cancellable = false;
        (r.ev.speed, r.ev.eta) = (None, None);
        match res {
            Ok(()) => {
                (r.ev.state, r.ev.progress, r.ev.phase) = ("done".into(), Some(1.0), Some(tr!("Completado")));
            }
            Err(e) if e.kind == Kind::Cancelled || task.cancelled.load(Ordering::SeqCst) => r.ev.state = "cancelled".into(),
            Err(e) => {
                r.ev.state = "failed".into();
                r.ev.error = Some(e.detail.map_or(e.text.clone(), |d| format!("{}\n\n{d}", e.text)));
            }
        }
        done();
        r.send(None);
    });
    Ok(id)
}

/// Lo para, si es de aquí. Lo descargado a medias se borra.
pub fn cancel(id: u64) -> Result<(), String> {
    let Some((_, t)) = tasks().hold().get(&id).cloned() else { return Err(tr!("Esa tarea ya no está en la cola.")) };
    t.cancelled.store(true, Ordering::SeqCst);
    let install = t.install.hold().clone();
    if let Some(i) = install {
        butler::call("Install.Cancel", json!({ "id": i })).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Descarga e instala un archivo. `old`: el juego que ya estaba, si se actualiza.
#[allow(clippy::too_many_arguments)]
fn perform(task: &Task, r: &mut Reporter, game: &Value, upload: &Value, build: &Value, info: &Upload, old: Option<Game>, cover: Option<String>) -> R<()> {
    let id = game["id"].as_i64().ok_or_else(|| Problem::butler("game"))?;
    let mut p = json!({ "reason": if old.is_some() { "update" } else { "install" }, "game": game, "upload": upload, "installLocationId": location()?, "profileId": profile()? });
    if !build.is_null() {
        p["build"] = build.clone();
    }
    if let Some(o) = &old {
        p["caveId"] = o.cave.clone().into();
    }
    let mut on = |m: &str, p: &Value| r.note(m, p);
    let q = butler::call_with("Install.Queue", p, Duration::from_secs(120), &mut on)?;
    let s = |k: &str| q[k].as_str().map(String::from).ok_or_else(|| Problem::butler(format!("Install.Queue: {k}")));
    let (task_id, staging, folder, cave) = (s("id")?, PathBuf::from(s("stagingFolder")?), PathBuf::from(s("installFolder")?), s("caveId")?);
    let mark = juegos::Mark::start(id, &folder, &staging, &cave)?;
    mark.touch()?;
    *task.install.hold() = Some(task_id.clone());
    let res = if task.cancelled.load(Ordering::SeqCst) {
        Err(Problem::new(Kind::Cancelled, String::new()))
    } else {
        // Puede pasar un buen rato callado mientras descomprime.
        butler::call_with("Install.Perform", json!({ "id": task_id, "stagingFolder": staging }), Duration::from_secs(1800), &mut on)
    };
    *task.install.hold() = None;
    if staging.starts_with(juegos::dir().join("downloads")) {
        let _ = std::fs::remove_dir_all(&staging);
    }
    if let Err(e) = res {
        // Una actualización a medias la arregla volver a actualizar.
        if old.is_none() {
            let _ = butler::call("Uninstall.Perform", json!({ "caveId": cave }));
            if juegos::delete_folder(&folder).is_ok() {
                mark.done();
            }
        }
        return Err(e);
    }
    let found = butler::call("Launch.GetTargets", json!({ "caveId": cave })).map(|v| juegos::targets(&v, &folder)).unwrap_or_default();
    let url = game["url"].as_str().unwrap_or("").to_string();
    let was = old.as_ref().and_then(|o| o.targets.get(o.target)).cloned();
    let o = old.unwrap_or(Game { isolated: juegos::can_isolate(), network: true, ..Default::default() });
    juegos::save(Game {
        id,
        title: game["title"].as_str().unwrap_or("?").into(),
        author: if o.author.is_empty() { item_from(game).map(|i| i.author).unwrap_or_default() } else { o.author },
        cover: cover.and_then(|c| juegos::save_cover(id, &c)).or(o.cover),
        size: juegos::folder_size(&folder),
        folder: folder.to_string_lossy().into(),
        // Lo que se eligió, si sigue estando.
        target: was.and_then(|w| found.iter().position(|t| t.name == w.name)).unwrap_or(0),
        targets: found,
        version: info.version.clone(),
        file: info.file.clone(),
        isolated: o.isolated,
        network: o.network,
        cave,
        url,
    })?;
    mark.done();
    Ok(())
}

fn emitter(app: &AppHandle) -> (Emit, impl FnOnce() + Send + 'static) {
    let (a, b) = (app.clone(), app.clone());
    let emit: Emit = Arc::new(move |e: &JobEvent| {
        crate::jobs::tell(&a, e);
    });
    (emit, move || {
        let _ = b.emit("installed-changed", "itch");
    })
}

fn install(emit: Emit, done: impl FnOnce() + Send + 'static, game: i64, upload: i64, name: String, cover: Option<String>) -> R<u64> {
    if juegos::get(game).is_some() {
        return Err(tr!("«{name}» ya está instalado.", name = name).into());
    }
    enqueue(
        emit,
        JobKind::Install,
        game,
        name,
        move |t, r| {
            let (g, ups) = get_uploads(game)?;
            let (info, raw) = ups.into_iter().find(|u| u.0.id == upload).ok_or_else(|| Problem::new(Kind::Game, tr!("El autor ha cambiado o quitado ese archivo. Vuelve a abrir la ficha.")))?;
            let build = raw["build"].clone();
            perform(t, r, &g, &raw, &build, &info, None, cover)
        },
        done,
    )
}

#[tauri::command]
pub async fn itch_install(app: AppHandle, game: i64, upload: i64, name: String, cover: Option<String>) -> R<u64> {
    run(move || {
        let (e, d) = emitter(&app);
        install(e, d, game, upload, name, cover)
    })
    .await
}

// ---------- Instalados ----------

#[derive(Serialize)]
pub struct Installed {
    #[serde(flatten)]
    game: Game,
    running: bool,
    /// Su última actualización se cortó.
    half: bool,
    /// Tiene partidas o ajustes guardados.
    data: u64,
}

#[tauri::command]
pub async fn itch_installed() -> R<Vec<Installed>> {
    run(|| {
        // Lo que quedara de una instalación cortada (un apagón, un cierre).
        static TIDY: std::sync::Once = std::sync::Once::new();
        TIDY.call_once(|| {
            juegos::tidy(true);
            std::thread::spawn(|| juegos::tidy(false));
        });
        let v: Vec<Game> = juegos::all();
        crate::media::allow_files(v.iter().filter_map(|g| g.cover.clone()));
        Ok(v.into_iter().map(|game| Installed { running: juegos::running(game.id), half: juegos::half(game.id), data: juegos::folder_size(&juegos::data_dir(game.id)), game }).collect())
    })
    .await
}

#[tauri::command]
pub async fn itch_play(game: i64) -> R<()> {
    run(move || juegos::play(game)).await
}

/// Cómo se abre: aislado, con internet y qué programa.
#[tauri::command]
pub async fn itch_options(app: AppHandle, game: i64, isolated: bool, network: bool, target: usize) -> R<()> {
    run(move || {
        let g = juegos::get(game).ok_or_else(|| tr!("Ese juego ya no está instalado."))?;
        let target = target.min(g.targets.len().saturating_sub(1));
        juegos::save(Game { isolated, network, target, ..g })?;
        let _ = app.emit("installed-changed", "itch");
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn itch_folder(game: i64) -> R<()> {
    run(move || {
        let g = juegos::get(game).ok_or_else(|| tr!("Ese juego ya no está instalado."))?;
        show_folder(std::path::Path::new(&g.folder))
    })
    .await
}

pub fn show_folder(p: &std::path::Path) -> R<()> {
    let bin = crate::exec::system_bin("xdg-open").ok_or_else(|| tr!("No se encontró xdg-open para abrir el navegador."))?;
    let mut c = std::process::Command::new(bin);
    c.arg(p);
    crate::launch::without_appimage(&mut c);
    let mut child = c.spawn().map_err(|e| e.to_string())?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

fn remove(emit: Emit, done: impl FnOnce() + Send + 'static, game: i64, data: bool) -> R<u64> {
    let g = juegos::get(game).ok_or_else(|| tr!("Ese juego ya no está instalado."))?;
    enqueue(
        emit,
        JobKind::Remove,
        game,
        g.title,
        move |_, r| {
            r.ev.cancellable = false;
            r.send(None);
            juegos::remove(game, data)
        },
        done,
    )
}

#[tauri::command]
pub async fn itch_remove(app: AppHandle, game: i64, data: bool) -> R<u64> {
    run(move || {
        let (e, d) = emitter(&app);
        remove(e, d, game, data)
    })
    .await
}

// ---------- Actualizaciones ----------

#[derive(Serialize, Clone, Debug)]
pub struct Update {
    id: i64,
    title: String,
    author: String,
    cover: Option<String>,
    current: String,
    new: String,
    size: u64,
}

/// Lo último que dijo itch.io: cuándo y, de cada juego, qué archivo poner.
type Checked = (Instant, HashMap<i64, Value>);
static UPDATES: Mutex<Option<Checked>> = Mutex::new(None);

fn check_updates(now: bool) -> R<Vec<Update>> {
    let mine = juegos::all();
    // Sin juegos o sin sesión no se molesta a nadie.
    if mine.is_empty() || user()?.is_none() {
        return Ok(vec![]);
    }
    let every = Duration::from_secs(if now { 60 } else { 6 * 3600 });
    let fresh = UPDATES.hold().as_ref().is_some_and(|u| u.0.elapsed() < every);
    if !fresh {
        // Los instalados desde la versión web no los conoce butler.
        let caves: Vec<&str> = mine.iter().map(|g| g.cave.as_str()).filter(|c| !c.is_empty()).collect();
        if caves.is_empty() {
            return Ok(vec![]);
        }
        let v = butler::call_with("CheckUpdate", json!({ "caveIds": caves }), Duration::from_secs(90), &mut |_, _| {})?;
        let found = v["updates"].as_array().into_iter().flatten().filter_map(|u| Some((u["game"]["id"].as_i64()?, u.clone()))).collect();
        *UPDATES.hold() = Some((Instant::now(), found));
    }
    let g = UPDATES.hold();
    let found = &g.as_ref().unwrap().1;
    Ok(mine
        .into_iter()
        .filter_map(|g| {
            let (up, _) = choice(found.get(&g.id)?)?;
            Some(Update { id: g.id, title: g.title, author: g.author, cover: g.cover, current: g.version, new: up.version, size: up.size })
        })
        .collect())
}

/// El archivo al que pasar: solo si butler está bastante seguro de que es el
/// mismo juego y no otra cosa que ha subido el autor.
fn choice(u: &Value) -> Option<(Upload, Value)> {
    let best = u["choices"].as_array()?.iter().max_by(|a, b| a["confidence"].as_f64().unwrap_or(0.0).total_cmp(&b["confidence"].as_f64().unwrap_or(0.0)))?;
    if best["confidence"].as_f64().unwrap_or(0.0) < 0.5 {
        return None;
    }
    let mut up = best["upload"].clone();
    if !best["build"].is_null() {
        up["build"] = best["build"].clone();
    }
    uploads(&json!({ "game": u["game"], "uploads": [up] })).ok()?.into_iter().next()
}

#[tauri::command]
pub async fn itch_updates(now: bool) -> R<Vec<Update>> {
    run(move || check_updates(now)).await
}

fn update(emit: Emit, done: impl FnOnce() + Send + 'static, game: i64) -> R<u64> {
    let g = juegos::get(game).ok_or_else(|| tr!("Ese juego ya no está instalado."))?;
    if juegos::running(game) {
        return Err(tr!("«{name}» está abierto: ciérralo antes.", name = g.title).into());
    }
    let u = UPDATES.hold().as_ref().and_then(|u| u.1.get(&game).cloned()).ok_or_else(|| tr!("No hay nada que hacer."))?;
    enqueue(
        emit,
        JobKind::Update,
        game,
        g.title.clone(),
        move |t, r| {
            let (info, raw) = choice(&u).ok_or_else(|| Problem::butler("CheckUpdate"))?;
            let build = raw["build"].clone();
            perform(t, r, &u["game"], &raw, &build, &info, Some(g), None)?;
            if let Some(u) = UPDATES.hold().as_mut() {
                u.1.remove(&game);
            }
            Ok(())
        },
        done,
    )
}

#[tauri::command]
pub async fn itch_update(app: AppHandle, game: i64) -> R<u64> {
    run(move || {
        let (e, d) = emitter(&app);
        update(e, d, game)
    })
    .await
}

/// Lanzadores de estos juegos: ya salen en su apartado, no en «Tus apps».
pub fn is_launcher(desktop_id: &str) -> bool {
    desktop_id.starts_with(juegos::LAUNCHER)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn archivos_que_valen() {
        let other = if cfg!(target_arch = "x86_64") { "arm64" } else { "amd64" };
        let u = |id: i64, linux: &str, kind: &str, demo: bool, date: &str| json!({"id": id, "filename": format!("{id}.zip"), "type": kind, "demo": demo, "platforms": {"linux": linux}, "updatedAt": date, "size": 5});
        let v = json!({"game": {"id": 1}, "uploads": [u(1, "all", "default", true, "2026-05-01T"), u(2, "all", "default", false, "2026-01-01T"), u(3, "all", "default", false, "2026-02-01T"), u(4, "", "default", false, ""), u(5, "all", "soundtrack", false, ""), u(6, other, "default", false, ""), {"raro": true}]});
        assert_eq!(uploads(&v).unwrap().iter().map(|u| u.0.id).collect::<Vec<_>>(), [3, 2, 1]);
        assert_eq!(uploads(&json!({"game": {"id": 1}, "uploads": null})).unwrap().len(), 0);
        assert_eq!(uploads(&json!({"otra": 1})).unwrap_err().kind, Kind::Butler);
    }

    #[test]
    fn a_que_se_actualiza() {
        let up = |c: f64| json!({"game": {"id": 1}, "choices": [{"confidence": 0.1, "upload": {}}, {"confidence": c, "upload": {"id": 9, "filename": "a.zip", "platforms": {"linux": "all"}}, "build": {"version": 7}}]});
        assert_eq!(choice(&up(0.9)).unwrap().0.version, "#7");
        assert!(choice(&up(0.2)).is_none());
        assert!(choice(&json!({})).is_none());
    }

    /// El recorrido entero contra el itch.io de mentira: ver itch/pruebas/probar.sh.
    #[test]
    #[ignore]
    fn itch_completo() {
        let site = &config::get().site;
        assert!(config::local(site), "usa itch/pruebas/probar.sh");
        let hit = |p: &str| ureq::get(&format!("{site}{p}")).call().unwrap();
        // Listas y ficha, sin cuenta.
        let l = web::list(&web::Filter::default(), 1).unwrap();
        let named = |n: &str| web::page(&l.items.iter().find(|i| i.title == n).unwrap().url).unwrap();
        let (free, paid) = (named("Juego Gratis"), named("Juego de Pago"));
        assert_eq!((free.id, paid.price.as_deref()), (101, Some("$4.99")));
        // butler de verdad, con su SHA-256.
        butler::download(&config::get().butler.version, |_, _| {}).unwrap();
        assert_eq!(butler::installed().as_deref(), Some(config::get().butler.version.as_str()));
        assert_eq!(get_uploads(101).unwrap_err().kind, Kind::Login);
        assert_eq!(butler::call("Profile.LoginWithAPIKey", json!({"apiKey": "mala"})).unwrap_err().kind, Kind::Login);
        butler::call("Profile.LoginWithAPIKey", json!({"apiKey": "prueba"})).unwrap();
        assert_eq!(user().unwrap().unwrap().name, "Jugadora de Prueba");
        assert!(get_uploads(102).unwrap().1.iter().all(|u| u.0.demo), "sin comprar, solo la demo");
        assert_eq!(location().unwrap(), location().unwrap());

        let last = Arc::new(Mutex::new(vec![]));
        let wait = |f: &dyn Fn(Emit, Box<dyn FnOnce() + Send>) -> R<u64>| -> JobEvent {
            let (tx, rx) = std::sync::mpsc::channel();
            let l2 = last.clone();
            let emit: Emit = Arc::new(move |e: &JobEvent| {
                l2.hold().push(e.state.clone());
                if matches!(e.state.as_str(), "done" | "failed" | "cancelled") {
                    let _ = tx.send(e.clone());
                }
            });
            f(emit, Box::new(|| {})).unwrap();
            rx.recv_timeout(Duration::from_secs(60)).unwrap()
        };
        let up = get_uploads(101).unwrap().1[0].0.id;
        let e = wait(&|e, d| install(e, d, 101, up, "Juego Gratis".into(), None));
        assert_eq!(e.state, "done", "{:?}", e.error);
        assert_eq!(e.id & FIRST_JOB, FIRST_JOB);
        assert!(install(Arc::new(|_| {}), || {}, 101, up, "x".into(), None).is_err(), "ya está");
        let g = juegos::get(101).unwrap();
        assert!(g.isolated && g.targets.len() == 1 && g.size > 1_000_000 && juegos::launcher_path(101).is_file(), "{g:?}");

        // Se abre con el lanzador fijo, sin butler, aislado.
        butler::stop();
        let secret = crate::paths::config_dir().join("itch.json");
        std::env::set_var("SECRETO_FUERA", &secret);
        juegos::play(101).unwrap();
        let seen = || std::fs::read_to_string(juegos::data_dir(101).join("visto.txt")).unwrap();
        let s = seen();
        assert!(s.contains("version=1") && s.contains("secreto=\n") && s.contains("dbus=\n"), "{s}");
        let save = Path::new(&g.targets[0].program).parent().unwrap().join("partida.sav");
        assert!(save.is_file());

        // Sin internet también se abre; y sin aislar ve la carpeta de verdad.
        juegos::save(Game { network: false, ..g.clone() }).unwrap();
        juegos::play(101).unwrap();
        juegos::save(Game { isolated: false, ..g.clone() }).unwrap();
        juegos::play(101).unwrap();
        let home = std::env::var("HOME").unwrap();
        assert!(std::fs::read_to_string(Path::new(&home).join("visto.txt")).unwrap().contains("home="));
        juegos::save(g.clone()).unwrap();

        // Versión nueva: se detecta, se pone y no se pierde la partida.
        assert!(check_updates(true).unwrap().is_empty());
        hit("/@control/actualizar");
        *UPDATES.hold() = None;
        let ups = check_updates(true).unwrap();
        assert_eq!(ups.len(), 1);
        let e = wait(&|e, d| update(e, d, 101));
        assert_eq!(e.state, "done", "{:?}", e.error);
        assert!(check_updates(true).unwrap().is_empty());
        juegos::play(101).unwrap();
        assert!(seen().contains("version=2"));
        println!("la partida dentro de la carpeta del juego {}", if save.is_file() { "sigue" } else { "se pierde" });

        // itch.io cambia todo: lo instalado se abre, y la lista es la de antes.
        hit("/@control/romper");
        let e = web::list(&web::Filter { tools: true, ..Default::default() }, 1).unwrap_err();
        assert_eq!(e.kind, Kind::Format);
        assert_eq!(web::list(&web::Filter::default(), 1).unwrap().items.len(), l.items.len());
        juegos::play(101).unwrap();

        // Lo que dejó una instalación cortada se quita; de un juego que ya estaba
        // solo se dice, y no mientras dura.
        let junk = juegos::dir().join("cortado");
        std::fs::create_dir_all(junk.join("solo-lectura")).unwrap();
        std::fs::write(junk.join("solo-lectura/a"), "x").unwrap();
        let lock = |p: &Path| std::fs::set_permissions(p, std::os::unix::fs::PermissionsExt::from_mode(0o555)).unwrap();
        lock(&junk.join("solo-lectura"));
        let staging = juegos::dir().join("downloads/cortado");
        std::fs::create_dir_all(&staging).unwrap();
        let mark = |id: i64, f: &Path| {
            let m = juegos::Mark::start(id, f, &staging, "").unwrap();
            m.touch().unwrap();
            m
        };
        let busy = mark(999, &junk);
        (juegos::tidy(true), juegos::tidy(false));
        assert!(junk.exists() && staging.exists() && !juegos::half(999), "aún se está instalando");
        drop(busy);
        (juegos::tidy(true), juegos::tidy(false));
        assert!(!junk.exists() && !staging.exists());
        drop(mark(101, Path::new(&g.folder)));
        (juegos::tidy(true), juegos::tidy(false));
        assert!(juegos::half(101) && Path::new(&g.targets[0].program).is_file());
        drop(juegos::Mark::start(101, Path::new(&g.folder), &staging, "").unwrap());
        (juegos::tidy(true), juegos::tidy(false));
        assert!(!juegos::half(101), "no se había tocado nada");
        // Hay juegos con carpetas de solo lectura: también se quitan.
        std::fs::create_dir_all(Path::new(&g.folder).join("fijo/dentro")).unwrap();
        lock(&Path::new(&g.folder).join("fijo"));

        let e = wait(&|e, d| remove(e, d, 101, false));
        assert_eq!(e.state, "done", "{:?}", e.error);
        assert!(juegos::all().is_empty() && !Path::new(&g.folder).exists() && !juegos::launcher_path(101).exists());
        assert!(juegos::data_dir(101).join("visto.txt").is_file(), "las partidas se quedan");
        butler::reset().unwrap();
        assert!(user().unwrap().is_none());
        butler::stop();
        println!("BIEN {:?}", last.hold());
    }
}
