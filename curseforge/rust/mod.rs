//! Tienda CurseForge (mods y añadidos para juegos). PROVISIONAL: viene apagada,
//! sin clave, y solo hace algo si la persona la activa en Ajustes con una clave
//! propia de la API oficial. Todo lo que hay que saber está en
//! curseforge/LEEME.md.
//!
//! Con el resto de la app solo se toca en los comandos de aquí abajo, los avisos
//! «job» e «installed-changed» y `STATE.allowed_media`. Apagada no usa la red.

pub mod api;
pub mod config;
pub mod instalados;
pub mod problema;

use crate::commands::{AppState, St};
use crate::github::readme::{self, Block};
use crate::jobs::{JobEvent, JobKind};
use crate::keep::Hold;
use crate::meter::Stage;
use instalados::{Item, State};
use problema::{Kind, Problem, R};
use serde::Serialize;
use sha2::Digest;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

async fn run<T: Send + 'static>(f: impl FnOnce() -> R<T> + Send + 'static) -> R<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

/// Todo lo que sale a internet pasa por aquí: apagada, no se hace nada.
async fn online<T: Send + 'static>(st: &St<'_>, f: impl FnOnce(&AppState) -> R<T> + Send + 'static) -> R<T> {
    let st = st.inner().clone();
    if !st.settings.hold().curseforge {
        return Err(Problem::off());
    }
    run(move || f(&st)).await
}

/// Se ha enseñado alguna imagen de CurseForge.
static SHOWN: AtomicBool = AtomicBool::new(false);

/// Las imágenes que no se guardan en el equipo: las de CurseForge.
pub fn no_copies(url: &str) -> bool {
    SHOWN.load(Ordering::Relaxed) && api::is_image(url)
}

fn allow(st: &AppState, urls: impl Iterator<Item = String>) {
    SHOWN.store(true, Ordering::Relaxed);
    st.allowed_media.hold().extend(urls);
}

fn pictures(p: &api::Project) -> impl Iterator<Item = String> + '_ {
    p.logo.iter().chain(&p.logo_full).cloned().chain(p.shots.iter().flatten().cloned())
}

// ---------- Activar ----------

#[derive(Serialize)]
pub struct Status {
    key: bool,
    key_page: String,
    terms_page: String,
    site: String,
    sorts: Vec<config::Sort>,
}

/// No sale a internet, salvo a buscar un arreglo publicado si está encendida.
#[tauri::command]
pub async fn cf_status(state: St<'_>) -> R<Status> {
    if state.settings.hold().curseforge {
        std::thread::spawn(|| config::refresh(Duration::from_secs(24 * 3600)));
    }
    run(|| {
        let c = config::get();
        Ok(Status { key: config::key().is_some(), key_page: c.key_page.clone(), terms_page: c.terms_page.clone(), site: c.site.clone(), sorts: c.sorts.clone() })
    })
    .await
}

/// Comprueba la clave con CurseForge y la guarda. Encenderla es otro paso (los
/// ajustes): aquí la persona ya ha pulsado «Activar».
#[tauri::command]
pub async fn cf_set_key(key: String) -> R<()> {
    run(move || {
        let k = key.trim();
        if !config::valid_key(k) {
            return Err(Problem::new(Kind::Key, tr!("Eso no parece una clave de la API de CurseForge.")));
        }
        api::games_with(k)?;
        Ok(config::save_key(k)?)
    })
    .await
}

#[tauri::command]
pub async fn cf_forget_key() -> R<()> {
    run(|| Ok(config::forget_key()?)).await
}

/// Busca un arreglo publicado cuando CurseForge ha cambiado.
#[tauri::command]
pub async fn cf_heal(state: St<'_>) -> R<bool> {
    online(&state, |_| Ok(config::refresh(Duration::from_secs(600)))).await
}

// ---------- Explorar ----------

#[tauri::command]
pub async fn cf_games(state: St<'_>) -> R<Vec<api::Named>> {
    online(&state, |_| api::games()).await
}

#[tauri::command]
pub async fn cf_classes(state: St<'_>, game: i64) -> R<Vec<api::Named>> {
    online(&state, move |_| api::classes(game)).await
}

#[tauri::command]
pub async fn cf_search(state: St<'_>, game: i64, class: Option<i64>, query: String, author: Option<i64>, sort: u32, page: u32) -> R<api::Found> {
    online(&state, move |st| {
        let f = api::search(game, class, &query, author, sort, page)?;
        allow(st, f.items.iter().filter_map(|i| i.logo.clone()));
        Ok(f)
    })
    .await
}

#[derive(Serialize)]
pub struct Page {
    project: api::Project,
    description: Vec<Block>,
    files: Vec<api::File>,
    more: bool,
    /// Lo que hace falta además, con su nombre.
    needs: Vec<api::Named>,
    /// La carpeta del juego, si se reconoce, y la última que se eligió.
    folder: Option<String>,
    last: Option<String>,
    /// Falta algo (la descripción o los archivos), y por qué.
    partial: Option<Problem>,
}

#[tauri::command]
pub async fn cf_page(state: St<'_>, project: i64) -> R<Page> {
    online(&state, move |st| {
        let (p, text, files) = std::thread::scope(|s| {
            let text = s.spawn(|| api::description(project));
            let files = s.spawn(|| api::files(project, 0));
            let lost = || Problem::new(Kind::Other, "?");
            (api::get(project), text.join().unwrap_or_else(|_| Err(lost())), files.join().unwrap_or_else(|_| Err(lost())))
        });
        let p = p?;
        let mut partial = None;
        let mut keep = |e: Problem| partial = Some(e);
        let description = text.map_err(&mut keep).unwrap_or_default();
        let files = files.map_err(&mut keep).unwrap_or(api::Files { list: vec![], more: false });
        let mut needs: Vec<i64> = files.list.iter().find(|f| f.open).or(files.list.first()).map(|f| f.needs.clone()).unwrap_or_default();
        needs.retain(|n| *n != project);
        let needs = if needs.is_empty() { vec![] } else { api::projects(&needs).unwrap_or_default().into_iter().map(|(p, _)| api::Named { id: p.id, name: p.name }).collect() };
        allow(st, pictures(&p).chain(readme::images(&description)));
        Ok(Page { folder: instalados::game_folder(p.game, p.class), last: instalados::last_folder(p.game, p.class), description, files: files.list, more: files.more, needs, partial, project: p })
    })
    .await
}

/// Los de la lista de deseados, de la que solo se guarda el número: el nombre se
/// pide cada vez. Los que falten es que ya no están.
#[tauri::command]
pub async fn cf_projects(state: St<'_>, ids: Vec<i64>) -> R<Vec<api::Project>> {
    online(&state, move |st| {
        let v: Vec<api::Project> = if ids.is_empty() { vec![] } else { api::projects(&ids)?.into_iter().map(|p| p.0).collect() };
        allow(st, v.iter().flat_map(pictures));
        Ok(v)
    })
    .await
}

#[derive(Serialize)]
pub struct MoreFiles {
    files: Vec<api::File>,
    more: bool,
}

#[tauri::command]
pub async fn cf_files(state: St<'_>, project: i64, page: u32) -> R<MoreFiles> {
    online(&state, move |_| api::files(project, page).map(|f| MoreFiles { files: f.list, more: f.more })).await
}

/// Elige una carpeta con el diálogo del sistema.
#[tauri::command]
pub async fn cf_pick_folder(window: tauri::WebviewWindow, start: Option<String>) -> R<Option<String>> {
    use gtk::prelude::*;
    thread_local! {
        // El diálogo vive hasta que responde.
        static PICKER: std::cell::RefCell<Option<gtk::FileChooserNative>> = const { std::cell::RefCell::new(None) };
    }
    let (tx, rx) = std::sync::mpsc::channel::<Option<String>>();
    let w = window.clone();
    window
        .run_on_main_thread(move || {
            let parent = w.gtk_window().ok();
            let (title, accept, cancel) = (tr!("Elige dónde guardarlo"), tr!("Elegir"), tr!("Cancelar"));
            let d = gtk::FileChooserNative::new(Some(&title), parent.as_ref(), gtk::FileChooserAction::SelectFolder, Some(&accept), Some(&cancel));
            d.set_modal(true);
            if let Some(s) = start.filter(|s| Path::new(s).is_dir()) {
                let _ = d.set_current_folder(s);
            }
            d.connect_response(move |dlg, resp| {
                let path = if resp == gtk::ResponseType::Accept { dlg.filename().and_then(|p| p.to_str().map(String::from)) } else { None };
                let _ = tx.send(path);
                PICKER.with(|p| p.borrow_mut().take());
            });
            d.show();
            PICKER.with(|p| *p.borrow_mut() = Some(d));
        })
        .map_err(|e| e.to_string())?;
    run(move || Ok(rx.recv().unwrap_or(None))).await
}

// ---------- Tareas ----------

/// Van con las demás en el panel de la app, con números que no chocan.
pub const FIRST_JOB: u64 = 1 << 41;

type Emit = Arc<dyn Fn(&JobEvent) + Send + Sync>;
/// Por número de tarea: el proyecto y si se ha pedido parar.
type Tasks = Mutex<HashMap<u64, (i64, Arc<AtomicBool>)>>;

fn tasks() -> &'static Tasks {
    static T: std::sync::OnceLock<Tasks> = std::sync::OnceLock::new();
    T.get_or_init(Default::default)
}

pub fn working() -> usize {
    tasks().hold().len()
}

struct Task {
    stop: Arc<AtomicBool>,
    emit: Emit,
    ev: JobEvent,
}

impl Task {
    fn send(&self) {
        (self.emit)(&self.ev);
    }
    fn stopped(&self) -> R<()> {
        if self.stop.load(Ordering::SeqCst) { Err(Problem::new(Kind::Cancelled, "")) } else { Ok(()) }
    }
    fn stage(&mut self, stage: Stage, phase: String) {
        (self.ev.stage, self.ev.phase) = (stage, Some(phase));
        self.send();
    }
}

fn enqueue(emit: Emit, kind: JobKind, project: i64, name: String, work: impl FnOnce(&mut Task) -> R<()> + Send + 'static) -> R<u64> {
    static NEXT: AtomicU64 = AtomicU64::new(FIRST_JOB);
    static ONE: Mutex<()> = Mutex::new(());
    let stop = Arc::new(AtomicBool::new(false));
    let id = {
        let mut t = tasks().hold();
        if t.values().any(|t| t.0 == project) {
            return Err(tr!("«{a}» ya está en la cola.", a = name).into());
        }
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        t.insert(id, (project, stop.clone()));
        id
    };
    let ev = JobEvent { id, kind, source: "curseforge".into(), target: Some(project.to_string()), name, state: "queued".into(), progress: None, phase: None, stage: Stage::Prepare, speed: None, eta: None, finished: vec![], line: None, error: None, cancellable: true };
    let mut t = Task { stop, emit, ev };
    t.send();
    std::thread::spawn(move || {
        let _one = ONE.hold();
        let res = t.stopped().and_then(|_| {
            t.ev.state = "running".into();
            t.stage(Stage::Prepare, tr!("Preparando"));
            // Un fallo inesperado no puede dejar la tarea en marcha para siempre.
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&mut t))).unwrap_or_else(|_| Err(Problem::new(Kind::Other, tr!("Ha fallado algo inesperado. No se ha cambiado ningún archivo que no sea de Linux Store."))))
        });
        tasks().hold().remove(&id);
        t.ev.cancellable = false;
        (t.ev.speed, t.ev.eta) = (None, None);
        match res {
            Ok(()) => (t.ev.state, t.ev.progress, t.ev.phase) = ("done".into(), Some(1.0), Some(tr!("Completado"))),
            Err(e) if e.kind == Kind::Cancelled => t.ev.state = "cancelled".into(),
            Err(e) => {
                t.ev.state = "failed".into();
                t.ev.error = Some(e.detail.map_or(e.text.clone(), |d| format!("{}\n\n{d}", e.text)));
            }
        }
        t.send();
    });
    Ok(id)
}

pub fn cancel(id: u64) -> Result<(), String> {
    let t = tasks().hold();
    let (_, stop) = t.get(&id).ok_or_else(|| tr!("Esa tarea ya no está en la cola."))?;
    stop.store(true, Ordering::SeqCst);
    Ok(())
}

/// Borra lo descargado a medias pase lo que pase.
struct Part(PathBuf);
impl Drop for Part {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Descarga un archivo junto a donde va a ir y comprueba que es el que dice
/// CurseForge: tamaño y SHA-1. Devuelve también su SHA-256.
fn fetch(t: &mut Task, f: &api::File, dir: &Path) -> R<(Part, String)> {
    let want = f.sha1.clone().filter(|_| f.open).ok_or_else(Problem::page)?;
    t.stage(Stage::Download, tr!("Descargando"));
    let mut from = api::open(f)?.into_reader().take(f.size + 1);
    let part = Part(dir.join(format!(".{}-{}.linux-store-part", f.project, f.id)));
    let _ = std::fs::remove_file(&part.0);
    let bad = |e: std::io::Error| if e.kind() == std::io::ErrorKind::StorageFull { Problem::new(Kind::Other, tr!("No hay espacio suficiente en el disco.")) } else { Problem::from(format!("{}: {e}", dir.display())) };
    let mut to = std::fs::File::options().write(true).create_new(true).open(&part.0).map_err(bad)?;
    let (mut sha1, mut sha256, mut buf) = (sha1_smol::Sha1::new(), sha2::Sha256::new(), vec![0; 128 * 1024]);
    let (mut done, start, mut last) = (0u64, Instant::now(), Instant::now());
    loop {
        t.stopped()?;
        let n = from.read(&mut buf).map_err(Problem::net)?;
        if n == 0 {
            break;
        }
        to.write_all(&buf[..n]).map_err(bad)?;
        sha1.update(&buf[..n]);
        sha256.update(&buf[..n]);
        done += n as u64;
        if last.elapsed() > Duration::from_millis(200) {
            last = Instant::now();
            let bps = (done as f64 / start.elapsed().as_secs_f64().max(0.1)) as u64;
            t.ev.progress = Some((done as f32 / f.size as f32).min(1.0));
            t.ev.speed = Some(bps);
            t.ev.eta = Some(f.size.saturating_sub(done) / bps.max(1));
            t.send();
        }
    }
    to.sync_all().map_err(bad)?;
    if done != f.size || sha1.digest().to_string() != want {
        return Err(Problem::new(Kind::Other, tr!("El archivo descargado no es el que dice CurseForge: no se ha guardado. Vuelve a probar.")).with(format!("SHA-1 {want}, {done}/{}", f.size)));
    }
    t.stopped()?;
    t.ev.cancellable = false;
    t.stage(Stage::Install, tr!("Guardando"));
    Ok((part, instalados::hex(sha256)))
}

/// Los datos se vuelven a pedir justo antes: el autor puede haber cambiado de
/// idea o quitado el archivo.
fn allowed(project: i64, file: i64) -> R<(api::Project, api::File)> {
    let p = api::get(project)?;
    let f = api::one_file(project, file)?;
    if p.open && f.open { Ok((p, f)) } else { Err(Problem::page()) }
}

fn install(emit: Emit, project: i64, file: i64, name: String, folder: String) -> R<u64> {
    let dir = PathBuf::from(&folder);
    if !dir.is_absolute() || folder.contains('\n') {
        return Err(tr!("Ruta no válida").into());
    }
    enqueue(emit, JobKind::Install, project, name, move |t| {
        let (p, f) = allowed(project, file)?;
        if !dir.is_dir() {
            // La del juego puede no existir todavía («mods»): solo esa se crea.
            if instalados::game_folder(p.game, p.class).as_deref() != Some(&folder) {
                return Err(Problem::from(tr!("Esa carpeta ya no existe.")).with(&folder));
            }
            std::fs::create_dir(&dir).map_err(|e| format!("{folder}: {e}"))?;
        }
        let dest = dir.join(&f.file);
        if dest.symlink_metadata().is_ok() {
            return Err(if instalados::at(&dest.to_string_lossy()).is_some() { Problem::from(tr!("Ya lo tienes en esa carpeta.")) } else { instalados::exists(&dest) });
        }
        let (part, sha256) = fetch(t, &f, &dir)?;
        instalados::put(&part.0, &dest)?;
        instalados::add(Item { game: p.game, class: p.class, project, file, path: dest.to_string_lossy().into(), size: f.size, sha256, mtime: 0 })?;
        instalados::remember_folder(p.game, p.class, &folder);
        Ok(())
    })
}

fn emitter(app: &AppHandle) -> Emit {
    let app = app.clone();
    Arc::new(move |e: &JobEvent| {
        if matches!(e.state.as_str(), "done" | "failed" | "cancelled") {
            let _ = app.emit("installed-changed", "curseforge");
        }
        crate::jobs::tell(&app, e);
    })
}

#[tauri::command]
pub async fn cf_install(app: AppHandle, state: St<'_>, project: i64, file: i64, name: String, folder: String) -> R<u64> {
    online(&state, move |_| install(emitter(&app), project, file, name, folder)).await
}

// ---------- Instalados (funcionan también apagada y sin internet) ----------

#[derive(Serialize)]
pub struct Installed {
    #[serde(flatten)]
    item: Item,
    state: State,
}

#[tauri::command]
pub async fn cf_installed() -> R<Vec<Installed>> {
    run(|| {
        let mut v: Vec<_> = instalados::all().into_iter().map(|item| Installed { state: instalados::glance(&item), item }).collect();
        v.sort_by_key(|i| i.item.path.to_lowercase());
        Ok(v)
    })
    .await
}

#[tauri::command]
pub async fn cf_folder(path: String) -> R<()> {
    run(move || {
        // Solo carpetas donde la app ha puesto algo.
        let i = instalados::at(&path).ok_or_else(|| Problem::from(tr!("Ese archivo ya no está en la lista.")))?;
        crate::itch::show_folder(Path::new(&i.path).parent().unwrap_or(Path::new("/"))).map_err(|e| e.text.into())
    })
    .await
}

/// true si se ha quitado el archivo; false si ya no era el que puso la app y
/// solo ha dejado de salir en la lista.
#[tauri::command]
pub async fn cf_remove(app: AppHandle, path: String) -> R<bool> {
    run(move || {
        let r = instalados::remove(&path);
        let _ = app.emit("installed-changed", "curseforge");
        r
    })
    .await
}

// ---------- Actualizaciones ----------

#[derive(Serialize, Clone, Debug)]
pub struct Update {
    path: String,
    project: i64,
    name: String,
    file: i64,
    new: String,
    size: u64,
    date: String,
}

#[derive(Serialize, Clone, Default, Debug)]
pub struct Updates {
    list: Vec<Update>,
    /// Nombre de cada proyecto instalado (no se guarda en disco).
    names: HashMap<i64, String>,
}

/// El archivo más nuevo que sirve para lo mismo: al menos las mismas versiones
/// del juego y los mismos cargadores, e igual de estable. Ante la duda, ninguno:
/// uno para otra versión rompería la partida.
fn newer<'a>(have: &api::File, files: &'a [api::File]) -> Option<&'a api::File> {
    files.iter().filter(|f| f.open && f.id != have.id && f.date > have.date && f.release <= have.release && !have.versions.is_empty() && have.versions.iter().all(|v| f.versions.contains(v))).max_by(|a, b| a.date.cmp(&b.date))
}

fn check_updates() -> R<Updates> {
    let mine: Vec<Item> = instalados::all().into_iter().filter(|i| instalados::glance(i) == State::Ok).collect();
    if mine.is_empty() {
        return Ok(Updates::default());
    }
    let have: HashMap<i64, api::File> = api::files_by_id(&mine.iter().map(|i| i.file).collect::<Vec<_>>())?.into_iter().map(|f| (f.id, f)).collect();
    // Cada consulta, de un solo juego.
    let mut by_game: HashMap<i64, Vec<i64>> = HashMap::new();
    for i in &mine {
        let v = by_game.entry(i.game).or_default();
        if !v.contains(&i.project) {
            v.push(i.project);
        }
    }
    let mut out = Updates::default();
    let mut last = HashMap::new();
    for ids in by_game.values() {
        for (p, files) in api::projects(ids)? {
            out.names.insert(p.id, p.name.clone());
            last.insert(p.id, (p, files));
        }
    }
    for i in mine {
        let (Some(h), Some((p, files))) = (have.get(&i.file), last.get(&i.project)) else { continue };
        if let Some(f) = newer(h, files).filter(|_| p.open) {
            out.list.push(Update { path: i.path, project: p.id, name: p.name.clone(), file: f.id, new: f.name.clone(), size: f.size, date: f.date.chars().take(10).collect() });
        }
    }
    Ok(out)
}

#[tauri::command]
pub async fn cf_updates(state: St<'_>) -> R<Updates> {
    online(&state, |_| check_updates()).await
}

fn update(emit: Emit, path: String, file: i64, name: String) -> R<u64> {
    let i = instalados::at(&path).ok_or_else(|| Problem::from(tr!("Ese archivo ya no está en la lista.")))?;
    enqueue(emit, JobKind::Update, i.project, name, move |t| {
        let untouched = |i: &Item| {
            if instalados::check(i) == State::Ok {
                return Ok(());
            }
            Err(Problem::new(Kind::Other, tr!("El archivo ha cambiado desde que lo puso Linux Store: no se toca. Si quieres la versión nueva, descárgala desde su ficha.")).with(&i.path))
        };
        untouched(&i)?;
        let (p, f) = allowed(i.project, file)?;
        let old = PathBuf::from(&i.path);
        let dir = old.parent().ok_or_else(|| tr!("Ruta no válida"))?;
        let dest = dir.join(&f.file);
        if dest != old && dest.symlink_metadata().is_ok() {
            return Err(instalados::exists(&dest));
        }
        let (part, sha256) = fetch(t, &f, dir)?;
        let item = Item { game: p.game, class: p.class, project: i.project, file, path: dest.to_string_lossy().into(), size: f.size, sha256, mtime: 0 };
        // Otra vez, por si ha cambiado durante la descarga.
        untouched(&i)?;
        if dest == old {
            std::fs::rename(&part.0, &dest).map_err(|e| format!("{}: {e}", dest.display()))?;
            return instalados::add(item);
        }
        // Primero queda la nueva y después se va la vieja: si se corta en
        // medio, están las dos y las dos en la lista.
        instalados::put(&part.0, &dest)?;
        instalados::add(item)?;
        instalados::remove(&i.path).map(|_| ())
    })
}

#[tauri::command]
pub async fn cf_update(app: AppHandle, state: St<'_>, path: String, file: i64, name: String) -> R<u64> {
    online(&state, move |_| update(emitter(&app), path, file, name)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn que_archivo_es_mas_nuevo() {
        let f = |id: i64, date: &str, release: i64, versions: &[&str]| api::File { id, project: 1, name: "x".into(), file: "x.jar".into(), size: 1, date: date.into(), release, versions: versions.iter().map(|v| v.to_string()).collect(), open: true, needs: vec![], url: None, sha1: None };
        let have = f(1, "2026-01-01", 1, &["1.20.1", "Fabric"]);
        let all = [f(2, "2026-02-01", 1, &["1.20.1", "Fabric", "1.20"]), f(3, "2026-03-01", 1, &["1.21", "Fabric"]), f(4, "2026-03-02", 1, &["1.20.1", "Forge"]), f(5, "2026-03-03", 2, &["1.20.1", "Fabric"]), f(6, "2025-01-01", 1, &["1.20.1", "Fabric"])];
        assert_eq!(newer(&have, &all).map(|f| f.id), Some(2));
        assert!(newer(&f(1, "2026-01-01", 1, &[]), &all).is_none(), "sin saber para qué es, nada");
        assert!(newer(&have, &[api::File { open: false, ..all[0].clone() }]).is_none());
    }

    /// El recorrido entero contra el CurseForge de mentira: ver
    /// curseforge/pruebas/probar.sh.
    #[test]
    #[ignore]
    fn curseforge_completo() {
        let site = &config::get().api;
        assert!(crate::fixes::local(site), "usa curseforge/pruebas/probar.sh");
        let hit = |p: &str| ureq::get(&format!("{site}/@control/{p}")).call().unwrap();
        let kind = |r: R<()>| r.unwrap_err().kind;
        assert_eq!(kind(api::games().map(|_| ())), Kind::Off, "sin clave no se pregunta nada");
        assert_eq!(kind(api::games_with("clave-mala-1").map(|_| ())), Kind::Key);
        config::save_key("clave-de-prueba").unwrap();
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(crate::paths::config_dir().join("curseforge.clave")).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(api::games().unwrap().len(), 2);
        assert_eq!(api::classes(432).unwrap().iter().map(|c| c.id).collect::<Vec<_>>(), [6, 12]);
        let l = api::search(432, Some(6), "", None, 2, 0).unwrap();
        assert!(l.items.len() == 30 && l.more && l.total == 65);
        assert!(!api::search(432, Some(6), "", None, 2, 2).unwrap().more);
        assert_eq!(api::search(432, None, "prueba & más", None, 2, 0).unwrap().items.len(), 1);

        let home = PathBuf::from(std::env::var("HOME").unwrap());
        let mc = home.join(".minecraft");
        assert_eq!(instalados::game_folder(432, 6), None);
        std::fs::create_dir_all(&mc).unwrap();
        std::fs::write(mc.join("launcher_profiles.json"), "{}").unwrap();
        let mods = instalados::game_folder(432, 6).unwrap();
        assert_eq!(Path::new(&mods), mc.join("mods"));

        let wait = |f: &dyn Fn(Emit) -> R<u64>| -> JobEvent {
            let (tx, rx) = std::sync::mpsc::channel();
            let tx = Mutex::new(tx);
            f(Arc::new(move |e: &JobEvent| {
                if matches!(e.state.as_str(), "done" | "failed" | "cancelled") {
                    let _ = tx.hold().send(e.clone());
                }
            }))
            .unwrap();
            rx.recv_timeout(Duration::from_secs(60)).unwrap()
        };
        let add = |project: i64, file: i64, dir: &str| wait(&|e| install(e, project, file, "x".into(), dir.into()));
        let files = || {
            let mut v: Vec<String> = std::fs::read_dir(&mods).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
            v.sort();
            v
        };
        // El autor no deja: ni se intenta.
        let e = add(2, 2001, &mods);
        assert!(e.state == "failed" && e.error.unwrap().contains("autor"));
        // Una carpeta que no existe y no es la del juego no se crea.
        assert_eq!(add(1, 1001, &home.join("otra").to_string_lossy()).state, "failed");
        assert!(!home.join("otra").exists());
        let e = add(1, 1001, &mods);
        assert_eq!(e.state, "done", "{:?}", e.error);
        assert_eq!(files(), ["prueba-1.0.jar"]);
        assert_eq!(instalados::last_folder(432, 6).as_deref(), Some(mods.as_str()));
        assert_eq!(add(1, 1001, &mods).state, "failed", "ya está");
        // Lo del usuario no se pisa.
        std::fs::write(Path::new(&mods).join("prueba-1.1.jar"), "mío").unwrap();
        assert_eq!(add(1, 1002, &mods).state, "failed");
        assert_eq!(std::fs::read_to_string(Path::new(&mods).join("prueba-1.1.jar")).unwrap(), "mío");

        // Descargas malas: cambiada, cortada, más larga, a otro servidor.
        for bad in ["archivo-cambiado", "archivo-cortado", "archivo-largo", "archivo-fuera", "archivo-500"] {
            hit(bad);
            let e = add(3, 3001, &mods);
            assert_eq!(e.state, "failed", "{bad}");
            assert_eq!(files(), ["prueba-1.0.jar", "prueba-1.1.jar"], "{bad} deja restos");
        }
        hit("arreglar");

        // Actualizar: el nombre está ocupado por lo del usuario, así que no.
        let u = check_updates().unwrap();
        assert_eq!((u.list.len(), u.names[&1].as_str()), (1, "Mod de prueba"));
        let (path, file) = (u.list[0].path.clone(), u.list[0].file);
        assert_eq!(wait(&|e| update(e, path.clone(), file, "x".into())).state, "failed");
        std::fs::remove_file(Path::new(&mods).join("prueba-1.1.jar")).unwrap();
        let e = wait(&|e| update(e, path.clone(), file, "x".into()));
        assert_eq!(e.state, "done", "{:?}", e.error);
        assert_eq!(files(), ["prueba-1.1.jar"]);
        assert!(check_updates().unwrap().list.is_empty());

        // CurseForge falla de todas las maneras: se dice qué pasa y no se
        // pierde nada de lo instalado.
        for (how, want) in [("romper", Kind::Format), ("vacio", Kind::Format), ("cortar", Kind::Format), ("html", Kind::Format), ("tipos", Kind::Format), ("gigante", Kind::Format), ("redirigir", Kind::Format), ("500", Kind::Server), ("403", Kind::Key), ("colgar", Kind::Net), ("cerrar", Kind::Net)] {
            hit(how);
            let t = Instant::now();
            let ask: [fn() -> R<()>; 4] = [|| api::games().map(|_| ()), || api::search(432, None, "", None, 2, 0).map(|_| ()), || api::get(1).map(|_| ()), || check_updates().map(|_| ())];
            for r in ask {
                let k = r().unwrap_err().kind;
                assert!(k == want || how == "cortar" && k == Kind::Net, "{how}: {k:?}");
                if how == "colgar" {
                    break;
                }
            }
            println!("{how}: {:?} en {:?}", want, t.elapsed());
            assert!(t.elapsed() < Duration::from_secs(40), "{how}");
            assert_eq!(instalados::all().len(), 1, "{how}");
        }
        // Pide calma: no se le vuelve a preguntar hasta que pase.
        hit("429");
        assert_eq!(kind(api::games().map(|_| ())), Kind::Server);
        hit("arreglar");
        assert_eq!(kind(api::games().map(|_| ())), Kind::Server);
        std::thread::sleep(Duration::from_millis(2100));
        assert_eq!(api::games().unwrap().len(), 2);

        // Cambiado por el usuario: no se borra, solo sale de la lista.
        let i = instalados::all().remove(0);
        std::fs::write(&i.path, "retocado").unwrap();
        assert!(!instalados::remove(&i.path).unwrap() && Path::new(&i.path).exists() && instalados::all().is_empty());
        std::fs::remove_file(&i.path).unwrap();
        assert_eq!(add(1, 1002, &mods).state, "done");
        assert!(instalados::remove(&i.path).unwrap() && !Path::new(&i.path).exists());
        assert!(home.join(".local/share/Trash/files/prueba-1.1.jar").exists(), "a la papelera");

        // Nada de CurseForge queda guardado, ni la clave fuera de su archivo.
        let out = std::process::Command::new("grep").args(["-rlE", "Mod de prueba|clave-de-prueba"]).arg(&home).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), home.join(".config/linux-store/curseforge.clave").to_string_lossy());
        config::forget_key().unwrap();
        assert_eq!(kind(api::games().map(|_| ())), Kind::Off);
        println!("BIEN");
    }
}
