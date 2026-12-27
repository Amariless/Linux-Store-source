//! Comandos que expone el backend al frontend. El frontend solo manda
//! (fuente, id, ámbito); todo lo demás se decide aquí.

use crate::keep::Hold;
use crate::distro::DistroInfo;
use crate::exec::CommandSpec;
use crate::index::Index;
use crate::jobs::{Job, JobKind, Jobs};
use crate::model::*;
use crate::settings::Settings;
use crate::sources::flatpak::{flathub_state, Flathub};
use crate::sources::Source;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, State};

#[derive(Serialize, Clone, Debug, Default)]
pub struct CatalogStatus {
    /// idle | loading | ready | error
    pub state: String,
    pub count: i64,
    pub error: Option<String>,
}

pub struct AppState {
    pub distro: DistroInfo,
    pub sources: Vec<Arc<dyn Source>>,
    /// Conexión de lectura: es la que usa la interfaz. Nunca se bloquea
    /// mientras se importa un catálogo (SQLite en modo WAL).
    pub index: Mutex<Index>,
    /// Conexión de escritura. Si hacen falta las dos a la vez, primero ésta.
    pub writer: Mutex<Index>,
    pub jobs: Jobs,
    pub allowed_media: Mutex<HashSet<String>>,
    pub status: Mutex<HashMap<String, CatalogStatus>>,
    pub settings: Mutex<Settings>,
    /// Fichas ya calculadas (uid -> ficha). Se vacía al cambiar lo instalado.
    pub details: Mutex<HashMap<String, AppDetail>>,
    /// Reseñas ya descargadas (uid -> informe).
    pub reviews: Mutex<HashMap<String, ReviewsReport>>,
    /// Hay una recarga del catálogo en marcha.
    pub refreshing: std::sync::atomic::AtomicBool,
    /// Se ha pedido otra recarga mientras había una en marcha.
    pub refresh_again: std::sync::atomic::AtomicBool,
}

/// Error del índice, para enseñarlo.
fn db(e: rusqlite::Error) -> String {
    tr!("No se pudo leer el catálogo guardado: {e}", e = e)
}

impl AppState {
    pub fn source(&self, s: &str) -> Result<Arc<dyn Source>, String> {
        let kind = SourceKind::parse(s).ok_or_else(|| tr!("Fuente desconocida: {s}", s = s))?;
        self.sources
            .iter()
            .find(|x| x.kind() == kind && x.available())
            .cloned()
            .ok_or_else(|| tr!("La fuente {a} no está disponible en este sistema", a = kind.label()))
    }

    fn entry(&self, source: &str, id: &str) -> Result<AppEntry, String> {
        self.index.hold().get(source, id).ok_or_else(|| tr!("«{id}» no está en el catálogo de {source}", id = id, source = source))
    }

    /// Como `entry`, pero un paquete instalado que no está en el catálogo
    /// (del AUR sin lanzador, o de otro remoto de Flatpak) también vale, con
    /// lo que se sabe de él: así su ficha se puede abrir desde Instaladas.
    /// Devuelve también si es uno de esos.
    fn entry_or_installed(&self, src: &Arc<dyn Source>, id: &str) -> Result<(AppEntry, bool), String> {
        let source = src.kind().as_str();
        match self.entry(source, id) {
            Ok(e) => Ok((e, false)),
            Err(err) => {
                let a = src.installed().ok().and_then(|l| l.into_iter().find(|a| a.id == id)).ok_or(err)?;
                let e = AppEntry {
                    source: source.into(),
                    id: a.id,
                    name: a.name,
                    summary: a.summary,
                    version: a.version,
                    repo: Some("local".into()),
                    installed: true,
                    ..Default::default()
                };
                Ok((e, true))
            }
        }
    }

    /// ¿La ha quitado la persona en Ajustes?
    pub fn is_hidden(&self, store: &str) -> bool {
        self.settings.hold().hidden.iter().any(|h| h == store)
    }

    /// Las fuentes que se enseñan, de las que se piden (ninguna = todas).
    /// Nunca devuelve una lista vacía: eso sería no filtrar.
    fn shown(&self, asked: Vec<String>) -> Vec<String> {
        let hidden = self.settings.hold().hidden.clone();
        if hidden.is_empty() {
            return asked;
        }
        let all: Vec<String> = self.sources.iter().map(|s| s.kind().as_str().to_string()).filter(|s| !hidden.contains(s)).collect();
        let some: Vec<String> = asked.into_iter().filter(|s| all.contains(s)).collect();
        match (some.is_empty(), all.is_empty()) {
            (false, _) => some,
            (true, false) => all,
            _ => vec!["-".into()],
        }
    }

    pub fn media_allowed(&self, url: &str) -> bool {
        crate::http::host_allowed(url, crate::http::API_HOSTS)
            || crate::http::host_allowed(url, &["avatars.githubusercontent.com"])
            || self.allowed_media.hold().contains(url)
            || self.index.hold().has_icon(url)
    }
}

pub(crate) type St<'a> = State<'a, Arc<AppState>>;

pub(crate) async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

pub(crate) fn require_verified(src: &Arc<dyn Source>) -> Result<(), String> {
    let r = src.verify();
    if r.ok {
        Ok(())
    } else {
        Err(tr!("No se instala nada desde {a}: la verificación de firmas no está garantizada.\n• {b}", a = src.kind().label(), b = r.problems.join("\n• ")))
    }
}

#[derive(Serialize)]
pub struct SourceInfo {
    kind: SourceKind,
    label: String,
    available: bool,
    status: CatalogStatus,
}

#[derive(Serialize)]
pub struct EnvInfo {
    version: &'static str,
    distro: DistroInfo,
    sources: Vec<SourceInfo>,
    titlebar: crate::titlebar::Layout,
    settings: Settings,
    /// Idioma en uso (el elegido o el del sistema).
    language: &'static str,
    /// El del sistema, para enseñarlo en «Automático».
    system_language: &'static str,
    languages: Vec<crate::i18n::Language>,
    /// Modo ligero activo (elegido o por el equipo).
    light: bool,
    /// Si se pueden instalar apps de Flathub.
    flathub: Flathub,
}

#[tauri::command]
pub async fn get_env(state: St<'_>) -> Result<EnvInfo, String> {
    let st = state.inner().clone();
    blocking(move || {
        let status = st.status.hold().clone();
        // Fuera de la estructura: dos lock() en la misma expresión se bloquean.
        let settings = st.settings.hold().clone();
        Ok(EnvInfo {
            version: env!("CARGO_PKG_VERSION"),
            distro: st.distro.clone(),
            sources: st
                .sources
                .iter()
                .map(|s| SourceInfo {
                    kind: s.kind(),
                    label: s.kind().label(),
                    available: s.available(),
                    status: status.get(s.kind().as_str()).cloned().unwrap_or_default(),
                })
                .collect(),
            titlebar: crate::titlebar::detect(),
            light: crate::perf::light(settings.performance),
            flathub: flathub_state(),
            settings,
            language: crate::i18n::current(),
            system_language: crate::i18n::system_language(),
            languages: crate::i18n::languages(),
        })
    })
    .await
}

#[tauri::command]
pub async fn get_theme(app: AppHandle, state: St<'_>, mode: String, choice: Option<crate::theme::Choice>) -> Result<crate::theme::Theme, String> {
    use crate::{desktop_colors, theme};
    // Con `choice`, la muestra de un tema que aún no se ha elegido.
    let choice = choice.unwrap_or(state.settings.hold().theme);
    blocking(move || {
        let web = mode != "light";
        let name = |dark: bool| if dark { "dark" } else { "light" };
        Ok(match choice {
            theme::Choice::Light => theme::load("light"),
            theme::Choice::Dark => theme::load("dark"),
            theme::Choice::Auto if theme::has_scheme() => theme::load(&mode),
            theme::Choice::Auto => theme::load(name(desktop_colors::dark(web))),
            theme::Choice::System => {
                let dark = desktop_colors::dark(web);
                theme::from_desktop(&desktop_colors::load(&app, dark), dark)
            }
        })
    })
    .await
}

#[tauri::command]
pub async fn search(state: St<'_>, query: String, sources: Vec<String>) -> Result<Vec<AppEntry>, String> {
    let st = state.inner().clone();
    blocking(move || {
        let sources = st.shown(sources);
        st.index.hold().search(&query, &sources, 80).map_err(db)
    })
    .await
}

/// Busca en las tiendas que no dan su catálogo entero (snap) y guarda lo que
/// encuentran. Devuelve si hay algo nuevo que enseñar.
#[tauri::command]
pub async fn search_online(state: St<'_>, query: String, sources: Vec<String>) -> Result<bool, String> {
    let st = state.inner().clone();
    blocking(move || {
        let sources = st.shown(sources);
        for s in st.sources.iter().filter(|s| s.available() && (sources.is_empty() || sources.iter().any(|x| x == s.kind().as_str()))) {
            let Some(found) = s.search_online(&query) else { continue };
            st.writer.hold().add_found(s.kind().as_str(), &found?).map_err(db)?;
        }
        let changed = st.writer.hold().take_dirty();
        Ok(changed)
    })
    .await
}

#[tauri::command]
pub async fn browse(
    state: St<'_>,
    category: Option<String>,
    sources: Vec<String>,
    offset: usize,
    limit: usize,
    order: Option<String>,
) -> Result<Vec<AppEntry>, String> {
    let st = state.inner().clone();
    blocking(move || {
        let sources = st.shown(sources);
        let order = order.as_deref().unwrap_or("popular");
        st.index.hold().browse_sorted(category.as_deref(), &sources, limit.min(120), offset, order).map_err(db)
    })
    .await
}

/// Secciones de la portada. Vacías mientras no se hayan bajado las listas.
#[derive(Serialize)]
pub struct Home {
    day: Option<AppEntry>,
    /// Captura de la app del día si ya se conoce (permitida para media://); si
    /// no, la portada la pide con `home_shot` sin esperar por ella.
    day_shot: Option<String>,
    week: Vec<AppEntry>,
    trending: Vec<AppEntry>,
    fresh: Vec<AppEntry>,
}

#[tauri::command]
pub async fn home(app: AppHandle, state: St<'_>, sources: Vec<String>) -> Result<Home, String> {
    let st = state.inner().clone();
    blocking(move || {
        // Si las listas de hoy aún no han llegado, no se enseñan las de ayer:
        // la app del día aparecería y se cambiaría por otra al llegar la real.
        let sources = st.shown(sources);
        let pending = home_for_today(&app, &st);
        let ix = st.index.hold();
        let l: crate::home::Lists = ix.meta("home").and_then(|m| serde_json::from_str(&m).ok()).unwrap_or_default();
        let day_shot = l.day.first().and_then(|id| saved_shot(&ix, id)).filter(|_| !pending);
        if let Some(u) = &day_shot {
            st.allowed_media.hold().insert(u.clone());
        }
        Ok(Home {
            day: if pending { None } else { ix.by_flathub_ids(&l.day, &sources).into_iter().next() },
            day_shot,
            week: if pending { vec![] } else { ix.by_flathub_ids(&l.week, &sources) },
            // La lista de Flathub mide cuánto suben las instalaciones, no si la app
            // gusta: las mal valoradas no se ponen en el escaparate.
            trending: ix.by_flathub_ids(&l.trending, &sources).into_iter().filter(|a| !crate::index::poorly_rated(a)).collect(),
            fresh: ix.by_flathub_ids(&l.fresh, &sources),
        })
    })
    .await
}

/// Captura de la app del día (su ficha hay que pedirla a Flathub). El id sale
/// de la lista: la tarjeta puede ser la misma app desde la distro, con otro id.
#[tauri::command]
pub async fn home_shot(state: St<'_>) -> Result<Option<String>, String> {
    let st = state.inner().clone();
    blocking(move || {
        let lists: crate::home::Lists = st.index.hold().meta("home").and_then(|m| serde_json::from_str(&m).ok()).unwrap_or_default();
        lists.day.first().map_or(Ok(None), |id| day_shot(&st, id))
    })
    .await
}

/// ¿Hay una versión nueva de Linux Store?
#[tauri::command]
pub async fn app_update_check() -> Result<Option<crate::selfupdate::AppUpdate>, String> {
    blocking(|| {
        Ok(crate::selfupdate::check()?.map(|r| crate::selfupdate::AppUpdate { current: env!("CARGO_PKG_VERSION"), version: r.version, notes: r.notes }))
    })
    .await
}

#[tauri::command]
pub async fn app_update_install() -> Result<crate::selfupdate::Installed, String> {
    blocking(crate::selfupdate::install).await
}

#[tauri::command]
pub fn app_restart(app: AppHandle) {
    // Como AppImage, el archivo puede haberse movido al añadirlo al menú.
    if let Some(p) = crate::appimage::own() {
        let mut c = std::process::Command::new(p);
        crate::launch::without_appimage(&mut c);
        if c.spawn().is_ok() {
            app.exit(0);
            return;
        }
    }
    app.restart();
}

/// Lo que está en marcha o en la cola, en todas las tiendas.
pub fn working(st: &AppState) -> usize {
    st.jobs.count() + crate::itch::working() + crate::curseforge::working()
}

/// Esconde la ventana y cierra cuando acabe lo que está en marcha. Si algo
/// falla, vuelve a salir: el motivo está en el panel.
#[tauri::command]
pub async fn close_later(window: tauri::WebviewWindow, state: St<'_>) -> Result<(), String> {
    use crate::jobs::FAILED;
    use std::sync::atomic::{AtomicBool, Ordering};
    static LEAVING: AtomicBool = AtomicBool::new(false);
    if LEAVING.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    FAILED.store(false, Ordering::SeqCst);
    let st = state.inner().clone();
    window.hide().map_err(|e| e.to_string())?;
    std::thread::spawn(move || {
        // Un momento de calma: una tarea que acaba puede dar paso a otra.
        let mut calm = 0;
        while calm < 3 {
            std::thread::sleep(std::time::Duration::from_millis(400));
            calm = if working(&st) > 0 { 0 } else { calm + 1 };
        }
        LEAVING.store(false, Ordering::SeqCst);
        if FAILED.swap(false, Ordering::SeqCst) {
            let _ = window.show();
            let _ = window.set_focus();
        } else {
            let _ = window.destroy();
        }
    });
    Ok(())
}

/// Archivo con el que se ha abierto la app («Abrir con» del gestor de archivos).
/// Solo se enseña para revisarlo: nada se instala sin confirmar.
#[tauri::command]
pub async fn opened_file() -> Result<Option<String>, String> {
    blocking(|| {
        let arg = std::env::args_os().nth(1).filter(|a| !a.to_string_lossy().starts_with('-'));
        Ok(arg.and_then(|a| std::fs::canonicalize(a).ok()).filter(|p| p.is_file()).map(|p| p.to_string_lossy().into_owned()))
    })
    .await
}

/// Este AppImage, si aún no está en el menú de aplicaciones.
#[tauri::command]
pub async fn own_appimage() -> Result<Option<String>, String> {
    blocking(|| Ok(crate::appimage::own_loose().map(|p| p.to_string_lossy().into_owned()))).await
}

/// Calcula la ficha (o la saca de la caché). Si la app nativa no trae
/// capturas, o la misma app está en Flathub con capturas redimensionadas
/// (más rápidas), se usan esas; la descripción se toma de Flathub solo si
/// falta. Deja las imágenes permitidas y empieza a precargarlas.
fn compute_detail(st: &AppState, source: &str, id: &str) -> Result<AppDetail, String> {
    let key = crate::index::uid(source, id);
    if let Some(d) = st.details.hold().get(&key) {
        return Ok(d.clone());
    }
    let src = st.source(source)?;
    let (entry, outside) = st.entry_or_installed(&src, id)?;
    let mut d = match src.detail(&entry) {
        Ok(d) => d,
        // Fuera del catálogo, Flathub puede no conocerla: basta con lo local.
        Err(_) if outside => AppDetail {
            installed_version: Some(entry.version.clone()),
            ..crate::sources::native_detail(&entry, &src.kind().label())
        },
        Err(e) => return Err(e),
    };
    d.entry.installed = entry.installed || d.installed_version.is_some();
    if let Some(grp) = &entry.grp {
        let hidden = st.settings.hold().hidden.clone();
        d.alternatives = st.index.hold().alternatives(grp, &key);
        d.alternatives.retain(|a| a.installed || !hidden.contains(&a.source));
    }
    if source != "flatpak" {
        let fp = d.alternatives.iter().find(|a| a.source == "flatpak").cloned();
        if let (Some(fp), Ok(fsrc)) = (fp, st.source("flatpak")) {
            if let Ok(fd) = fsrc.detail(&fp) {
                let mut used = false;
                if !fd.screenshots.is_empty() {
                    d.screenshots = fd.screenshots;
                    used = true;
                }
                if d.description.len() <= 1 && fd.description.len() > 1 {
                    d.description = fd.description;
                    used = true;
                }
                if used {
                    d.borrowed_from = Some("Flathub".into());
                }
                d.icon_big = fd.icon_big;
                d.homepage = d.homepage.or(fd.homepage);
                d.developer = d.developer.or(fd.developer);
            }
        }
    }
    d.can_open = d.entry.installed && launch_target(st, source, id).is_some();
    // Lo que no salió de un repositorio no lleva ninguna firma que se exija.
    d.trust = if d.entry.repo.as_deref() == Some("local") {
        Trust { level: "warn".into(), title: tr!("Sin firma que comprobar"), text: tr!("Se instaló fuera de los repositorios, así que aquí no se sabe quién la hizo."), keys: vec![] }
    } else {
        src.trust()
    };
    // Lo instalado suele traer su icono más grande que el del catálogo.
    if d.entry.installed {
        let names = [d.entry.appstream_id.as_deref(), Some(id)].into_iter().flatten().map(|n| n.trim_end_matches(".desktop"));
        d.icon_big = names.filter_map(crate::desktop::icon_path).find(|p| ["/scalable/", "/512x512/", "/256x256/"].iter().any(|s| p.contains(s))).or(d.icon_big);
    }
    {
        let mut allow = st.allowed_media.hold();
        allow.extend(d.icon_big.iter().filter(|i| i.starts_with("https://")).cloned());
        for s in &d.screenshots {
            allow.insert(s.thumb.clone());
            allow.insert(s.full.clone());
        }
    }
    crate::media::prefetch(d.screenshots.iter().rev().map(|s| s.thumb.clone()).collect());
    st.details.hold().insert(key, d.clone());
    Ok(d)
}

/// El `.desktop` que declara la ficha AppStream guardada.
fn launchable_of(extra: Option<&str>) -> Option<String> {
    serde_json::from_str::<AppstreamExtra>(extra?).ok()?.launchable
}

/// Lanzador de un paquete instalado.
fn launch_target(st: &AppState, source: &str, id: &str) -> Option<crate::launch::Target> {
    let ix = st.index.hold();
    let e = ix.get(source, id)?;
    let launchable = launchable_of(e.extra.as_deref()).or_else(|| ix.link_desktop(source, id));
    drop(ix);
    crate::launch::resolve(source, id, launchable.as_deref())
}

/// Abre una app instalada.
#[tauri::command]
pub async fn launch_app(state: St<'_>, source: String, id: String) -> Result<(), String> {
    let st = state.inner().clone();
    blocking(move || {
        st.source(&source)?;
        if st.index.hold().installed_version(&source, &id).is_none() {
            return Err(tr!("Esta app no está instalada."));
        }
        let t = launch_target(&st, &source, &id).ok_or_else(|| tr!("Esta app no tiene un lanzador que abrir."))?;
        crate::launch::launch(&t)
    })
    .await
}

/// Abre la carpeta en la que está una app instalada.
#[tauri::command]
pub async fn open_app_folder(state: St<'_>, source: String, id: String, scope: Option<String>) -> Result<(), String> {
    let st = state.inner().clone();
    blocking(move || {
        st.source(&source)?;
        if st.index.hold().installed_version(&source, &id).is_none() {
            return Err(tr!("Esta app no está instalada."));
        }
        let t = launch_target(&st, &source, &id).ok_or_else(|| tr!("Esta app no tiene un lanzador que abrir."))?;
        crate::place::show(&crate::place::of(&source, &id, scope.as_deref(), &t).ok_or_else(|| tr!("No se encuentra la carpeta de esta app."))?)
    })
    .await
}

/// ¿Tiene lanzador? (para ofrecer «Abrir» al terminar de instalar).
#[tauri::command]
pub async fn can_launch(state: St<'_>, source: String, id: String) -> Result<bool, String> {
    let st = state.inner().clone();
    blocking(move || {
        st.source(&source)?;
        Ok(launch_target(&st, &source, &id).is_some())
    })
    .await
}

#[tauri::command]
pub async fn app_detail(state: St<'_>, source: String, id: String) -> Result<AppDetail, String> {
    let st = state.inner().clone();
    blocking(move || {
        let mut d = compute_detail(&st, &source, &id)?;
        d.more_by = d.developer.as_deref().map_or(0, |who| st.index.hold().count_by(who));
        Ok(d)
    })
    .await
}

/// Al pasar el ratón por una tarjeta: prepara la ficha y sus capturas para
/// que al abrirla ya esté todo.
#[tauri::command]
pub async fn prefetch_detail(state: St<'_>, source: String, id: String) -> Result<(), String> {
    let st = state.inner().clone();
    blocking(move || compute_detail(&st, &source, &id).map(|_| ())).await
}

/// Valoración de cada paquete de la app (para comparar fuentes) y reseñas
/// del paquete abierto, desde ODRS.
#[tauri::command]
pub async fn app_reviews(state: St<'_>, source: String, id: String) -> Result<ReviewsReport, String> {
    let st = state.inner().clone();
    blocking(move || {
        if !st.settings.hold().reviews {
            return Ok(ReviewsReport::default());
        }
        let key = crate::index::uid(&source, &id);
        if let Some(r) = st.reviews.hold().get(&key) {
            return Ok(r.clone());
        }
        let (entry, _) = st.entry_or_installed(&st.source(&source)?, &id)?;
        let (packages, keys) = {
            let ix = st.index.hold();
            let mut members = vec![entry.clone()];
            if let Some(g) = &entry.grp {
                members.extend(ix.alternatives(g, &key));
            }
            let packages: Vec<PackageRating> = members
                .iter()
                .map(|m| PackageRating {
                    source: m.source.clone(),
                    id: m.id.clone(),
                    current: m.source == source && m.id == id,
                    rating: ix.package_rating(&m.source, &m.id),
                })
                .collect();
            // Reseñas del id del que sale la valoración primero; después, los
            // otros ids posibles de este mismo paquete.
            let link = ix.link_desktop(&entry.source, &entry.id);
            let mut keys = crate::index::rating_keys(&entry.source, &entry.id, entry.appstream_id.as_deref(), launchable_of(entry.extra.as_deref()).as_deref(), link.as_deref());
            if let Some(r) = ix.package_rating(&source, &id) {
                keys.retain(|k| *k != r.key);
                keys.insert(0, r.key);
            }
            (packages, keys)
        };
        let (reviews, error) = match crate::reviews::fetch_reviews(&keys, &st.distro.name) {
            Ok(r) => (r, None),
            Err(e) => (vec![], Some(e)),
        };
        let (installed_version, submit_id) = {
            let ix = st.index.hold();
            (ix.installed_version(&source, &id), submit_id(&ix, &entry))
        };
        let can_review = installed_version.is_some() && !reviews.iter().any(|r| r.mine) && error.is_none();
        let report = ReviewsReport { enabled: true, packages, reviews, error, can_review, installed_version, submit_id: Some(submit_id) };
        if report.error.is_none() {
            st.reviews.hold().insert(key, report.clone());
        }
        Ok(report)
    })
    .await
}

/// Id de ODRS con el que se publica una reseña de este paquete: el que ya
/// tiene sus votos; si no tiene ninguno, el app-id de Flatpak o el .desktop
/// del paquete de la distro (para no mezclarse con el de Flatpak).
fn submit_id(ix: &Index, e: &AppEntry) -> String {
    if let Some(r) = ix.package_rating(&e.source, &e.id) {
        return r.key;
    }
    let link = ix.link_desktop(&e.source, &e.id);
    let keys = crate::index::rating_keys(&e.source, &e.id, e.appstream_id.as_deref(), launchable_of(e.extra.as_deref()).as_deref(), link.as_deref());
    match e.source.as_str() {
        "flatpak" | "elementary" => return e.id.clone(),
        "snap" => return keys.into_iter().next().unwrap_or_else(|| e.id.clone()),
        _ => {}
    }
    keys.into_iter().find(|k| k.ends_with(".desktop") && Some(k.trim_end_matches(".desktop")) != e.appstream_id.as_deref()).unwrap_or_else(|| format!("{}.desktop", e.id))
}

/// Publica una reseña del paquete abierto (debe estar instalado).
#[tauri::command]
pub async fn review_submit(
    state: St<'_>,
    source: String,
    id: String,
    stars: u8,
    summary: String,
    description: String,
    user_display: String,
) -> Result<i64, String> {
    let st = state.inner().clone();
    blocking(move || {
        if !st.settings.hold().reviews {
            return Err(tr!("Las reseñas están desactivadas en los ajustes."));
        }
        let (entry, _) = st.entry_or_installed(&st.source(&source)?, &id)?;
        let (version, app_id) = {
            let ix = st.index.hold();
            let v = ix.installed_version(&source, &id).ok_or_else(|| tr!("Solo se pueden reseñar apps instaladas."))?;
            (v, submit_id(&ix, &entry))
        };
        let r = crate::reviews::submit(&crate::reviews::NewReview {
            app_id: &app_id,
            stars,
            summary: &summary,
            description: &description,
            user_display: &user_display,
            version: &version,
            distro: &st.distro.name,
        })?;
        st.reviews.hold().clear();
        Ok(r)
    })
    .await
}

/// Borra una reseña tuya publicada desde Linux Store.
#[tauri::command]
pub async fn review_remove(state: St<'_>, review_id: i64) -> Result<(), String> {
    let st = state.inner().clone();
    blocking(move || {
        crate::reviews::remove(review_id)?;
        st.reviews.hold().clear();
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn plan_install(state: St<'_>, source: String, id: String, scope: Option<FlatpakScope>) -> Result<InstallPlan, String> {
    let st = state.inner().clone();
    blocking(move || {
        let src = st.source(&source)?;
        require_verified(&src)?;
        let entry = st.entry(&source, &id)?;
        src.plan_install(&entry, &ActionOptions { scope })
    })
    .await
}

/// Lo que haría «Activar Flathub»: instalar flatpak desde la distro si falta y
/// añadir el repositorio para este usuario.
#[derive(Serialize)]
pub struct FlathubPlan {
    package: Option<InstallPlan>,
    url: &'static str,
    key: String,
    command: Vec<String>,
}

#[tauri::command]
pub async fn flathub_plan(state: St<'_>) -> Result<FlathubPlan, String> {
    let st = state.inner().clone();
    blocking(move || {
        use crate::sources::flatpak as fp;
        let package = if flathub_state() == Flathub::NoFlatpak {
            let src = st.sources.iter().find(|s| s.kind().native() && s.available()).cloned();
            let src = src.ok_or_else(|| tr!("Instala flatpak con el gestor de paquetes de tu distribución y vuelve a abrir Linux Store."))?;
            require_verified(&src)?;
            let entry = st.entry(src.kind().as_str(), "flatpak")?;
            Some(src.plan_install(&entry, &ActionOptions { scope: None })?)
        } else {
            None
        };
        Ok(FlathubPlan { package, url: fp::FLATHUB.urls[0], key: crate::pgp::pretty(fp::FLATHUB.key), command: fp::build_remote_add("flatpak", &fp::FLATHUB, fp::FLATHUB.repo_file).argv() })
    })
    .await
}

/// Añade Flathub para este usuario y lo deja como instalación predeterminada.
#[tauri::command]
pub async fn flathub_add(state: St<'_>) -> Result<(), String> {
    let st = state.inner().clone();
    blocking(move || {
        crate::sources::flatpak::add_remote(&crate::sources::flatpak::FLATHUB, None)?;
        let mut s = st.settings.hold();
        s.flatpak_scope = FlatpakScope::User;
        crate::settings::save(&s)
    })
    .await
}

#[tauri::command]
pub async fn install(state: St<'_>, source: String, id: String, scope: Option<FlatpakScope>) -> Result<u64, String> {
    let st = state.inner().clone();
    blocking(move || {
        let src = st.source(&source)?;
        // Se vuelve a verificar justo antes de instalar: la config pudo cambiar.
        require_verified(&src)?;
        // Sin ámbito explícito, el predeterminado de los ajustes.
        let scope = if source == "flatpak" { Some(scope.unwrap_or(st.settings.hold().flatpak_scope)) } else { None };
        let opts = ActionOptions { scope };
        if let Some(sc) = scope {
            crate::sources::flatpak::Flatpak::new().verify_scope(sc)?;
        }
        let entry = st.entry(&source, &id)?;
        src.prepare()?;
        let steps = src.install_steps(&entry, &opts)?;
        st.jobs.enqueue(Job { kind: JobKind::Install, source: src, target: Some(id), name: entry.name, steps })
    })
    .await
}

#[tauri::command]
pub async fn remove(state: St<'_>, source: String, id: String, scope: Option<FlatpakScope>) -> Result<u64, String> {
    let st = state.inner().clone();
    blocking(move || {
        let src = st.source(&source)?;
        let installed = src.installed()?;
        let Some(app) = installed.into_iter().find(|a| a.id == id) else {
            return Err(tr!("«{id}» no figura como instalado.", id = id));
        };
        let scope = scope.or_else(|| app.scope.as_deref().and_then(FlatpakScope::parse));
        let steps = src.remove_steps(&id, &ActionOptions { scope })?;
        let name = st.index.hold().display(&source, &id).map(|d| d.0).unwrap_or(app.name);
        st.jobs.enqueue(Job { kind: JobKind::Remove, source: src, target: Some(id), name, steps })
    })
    .await
}

#[tauri::command]
pub async fn update(state: St<'_>, source: String, id: Option<String>, scope: Option<FlatpakScope>) -> Result<u64, String> {
    let st = state.inner().clone();
    blocking(move || {
        let src = st.source(&source)?;
        require_verified(&src)?;
        let steps = src.update_steps(id.as_deref(), &ActionOptions { scope })?;
        let name = match &id {
            Some(i) => st.index.hold().display(&source, i).map(|d| d.0).unwrap_or_else(|| i.clone()),
            None => tr!("Todo ({source})", source = src.kind().label()),
        };
        st.jobs.enqueue(Job { kind: JobKind::Update, source: src, target: id, name, steps })
    })
    .await
}

/// Qué haría «Reparar» (no cambia nada).
#[derive(Serialize)]
pub struct RepairPlan {
    commands: Vec<Vec<String>>,
    needs_root: bool,
    /// Parte del programa que vive en tu carpeta personal (Steam).
    home: Option<crate::repair::HomeParts>,
    running: bool,
}

/// Comprueba que está instalada y prepara los pasos para reinstalarla.
fn repair_steps(st: &AppState, source: &str, id: &str, scope: Option<FlatpakScope>) -> Result<(Arc<dyn Source>, String, Vec<CommandSpec>), String> {
    let src = st.source(source)?;
    require_verified(&src)?;
    let (entry, _) = st.entry_or_installed(&src, id)?;
    let steps = src.repair_steps(id, &ActionOptions { scope })?;
    Ok((src, entry.name, steps))
}

#[tauri::command]
pub async fn repair_plan(state: St<'_>, source: String, id: String, scope: Option<FlatpakScope>) -> Result<RepairPlan, String> {
    let st = state.inner().clone();
    blocking(move || {
        let (_, _, steps) = repair_steps(&st, &source, &id, scope)?;
        Ok(RepairPlan {
            needs_root: steps.iter().any(|s| s.privileged) || is_flatpak(&source) && steps.iter().any(|s| s.args.iter().any(|a| a == "--system")),
            commands: steps.iter().map(|s| s.argv()).collect(),
            home: crate::repair::home_parts(&source, &id),
            running: crate::repair::is_running(&source, &id),
        })
    })
    .await
}

/// `home`: también la parte del programa que está en tu carpeta (a la papelera,
/// para que su lanzador la descargue de nuevo).
#[tauri::command]
pub async fn repair(state: St<'_>, source: String, id: String, scope: Option<FlatpakScope>, home: bool) -> Result<u64, String> {
    let st = state.inner().clone();
    blocking(move || {
        let (src, name, steps) = repair_steps(&st, &source, &id, scope)?;
        if crate::repair::is_running(&source, &id) {
            return Err(tr!("Está abierta: ciérrala y vuelve a intentarlo."));
        }
        if home {
            crate::repair::clear_home_parts(&source, &id)?;
        }
        st.jobs.enqueue(Job { kind: JobKind::Repair, source: src, target: Some(id), name, steps })
    })
    .await
}

fn data_plan(st: &AppState, source: &str, id: &str) -> Result<crate::repair::ResetPlan, String> {
    let src = st.source(source)?;
    let (entry, _) = st.entry_or_installed(&src, id)?;
    let launchable = {
        let ix = st.index.hold();
        launchable_of(entry.extra.as_deref()).or_else(|| ix.link_desktop(source, id))
    };
    let desktop = match crate::launch::resolve(source, id, launchable.as_deref()) {
        Some(crate::launch::Target::Desktop(p)) => Some(p),
        Some(crate::launch::Target::Flatpak(_)) => None,
        None => return Err(tr!("No es una app con ventana: no se sabe qué datos son suyos.")),
    };
    crate::repair::reset_plan(source, id, &entry.name, desktop.as_deref())
}

/// Datos de la app que se apartarían, y copias que ya hay.
#[tauri::command]
pub async fn reset_plan(state: St<'_>, source: String, id: String) -> Result<crate::repair::ResetPlan, String> {
    let st = state.inner().clone();
    blocking(move || data_plan(&st, &source, &id)).await
}

#[tauri::command]
pub async fn reset_data(state: St<'_>, source: String, id: String, paths: Vec<String>) -> Result<crate::repair::Backup, String> {
    let st = state.inner().clone();
    blocking(move || crate::repair::reset(&source, &id, &data_plan(&st, &source, &id)?, &paths)).await
}

#[tauri::command]
pub async fn restore_backup(state: St<'_>, source: String, id: String, backup: String) -> Result<(), String> {
    let st = state.inner().clone();
    blocking(move || {
        st.source(&source)?;
        crate::repair::restore(&source, &id, &backup)
    })
    .await
}

#[tauri::command]
pub async fn discard_backup(state: St<'_>, source: String, id: String, backup: String) -> Result<(), String> {
    let st = state.inner().clone();
    blocking(move || {
        st.source(&source)?;
        crate::repair::discard(&source, &id, &backup)
    })
    .await
}

/// Lo instalado de una fuente. Se pide fuente a fuente: una que tarda o que
/// falla no esconde las demás.
#[tauri::command]
pub async fn list_installed(state: St<'_>, source: String) -> Result<Vec<InstalledApp>, String> {
    let st = state.inner().clone();
    blocking(move || {
        let mut all = st.source(&source)?.installed()?;
        let desktops: Vec<Option<String>> = {
            let ix = st.index.hold();
            all.iter_mut()
                .map(|a| {
                    let e = ix.get(&source, &a.id);
                    let launchable = e.as_ref().and_then(|e| launchable_of(e.extra.as_deref())).or_else(|| ix.link_desktop(&source, &a.id));
                    if let Some(e) = e {
                        a.name = e.name;
                        a.icon = e.icon;
                        if a.summary.is_empty() {
                            a.summary = e.summary;
                        }
                    }
                    launchable
                })
                .collect()
        };
        // Mirar los lanzadores lee el disco: ya sin el índice ocupado.
        for (a, d) in all.iter_mut().zip(desktops) {
            // Una app retirada de la tienda ya no está en el catálogo, pero su
            // icono sigue en el disco.
            if a.icon.is_none() && crate::model::is_flatpak(&source) {
                a.icon = crate::desktop::flatpak_icon(&a.id);
                crate::media::allow_files(a.icon.clone().into_iter());
            }
            a.can_open = crate::launch::resolve(&source, &a.id, d.as_deref()).is_some();
        }
        Ok(all)
    })
    .await
}

/// Tus propias apps (AppImages, programas en tu carpeta). Sus iconos quedan
/// permitidos para media://.
#[tauri::command]
pub async fn list_local_apps() -> Result<Vec<crate::local::LocalApp>, String> {
    blocking(|| {
        let apps = crate::local::scan();
        crate::media::allow_files(apps.iter().filter_map(|a| a.icon.clone()));
        Ok(apps)
    })
    .await
}

/// Lo instalado con Steam y con Epic Games.
#[tauri::command]
pub async fn list_pc_games() -> Result<Vec<crate::pcgames::PcGame>, String> {
    blocking(|| {
        let games = crate::pcgames::scan();
        crate::media::allow_files(games.iter().filter_map(|g| g.icon.clone()));
        Ok(games)
    })
    .await
}

/// Pide a su tienda que abra un juego o que lo desinstale.
#[tauri::command]
pub async fn ask_pc_game(store: String, id: String, uninstall: bool) -> Result<(), String> {
    blocking(move || crate::pcgames::ask(&store, &id, uninstall)).await
}

#[tauri::command]
pub async fn open_pc_game_folder(store: String, id: String) -> Result<(), String> {
    blocking(move || crate::launch::open_folder(&crate::pcgames::folder(&store, &id)?)).await
}

/// Selector de archivos del sistema para elegir un AppImage (en KDE, el de
/// KDE a través del portal). None si se cancela.
#[tauri::command]
pub async fn pick_appimage(window: tauri::WebviewWindow) -> Result<Option<String>, String> {
    #[cfg(target_os = "linux")]
    {
        thread_local! {
            // El diálogo vive hasta que responde.
            static PICKER: std::cell::RefCell<Option<gtk::FileChooserNative>> = const { std::cell::RefCell::new(None) };
        }
        let (tx, rx) = std::sync::mpsc::channel::<Option<String>>();
        let w = window.clone();
        // Tipos que se ofrecen: los que esta distro puede instalar.
        let mut patterns = vec!["*.AppImage", "*.appimage", "*.flatpakref"];
        if crate::exec::system_bin("pacman").is_some() {
            patterns.extend(["*.pkg.tar.zst", "*.pkg.tar.xz"]);
        }
        if crate::exec::system_bin("rpm").is_some() {
            patterns.push("*.rpm");
        }
        window
            .run_on_main_thread(move || {
                use gtk::prelude::*;
                let parent = w.gtk_window().ok();
                let (title, accept, cancel) = (tr!("Elige una app para instalar"), tr!("Elegir"), tr!("Cancelar"));
        let d = gtk::FileChooserNative::new(Some(&title), parent.as_ref(), gtk::FileChooserAction::Open, Some(&accept), Some(&cancel));
                let f = gtk::FileFilter::new();
                f.set_name(Some(&tr!("Apps y paquetes")));
                for p in &patterns {
                    f.add_pattern(p);
                }
                d.add_filter(f);
                d.set_modal(true);
                if let Some(dl) = gtk::glib::user_special_dir(gtk::glib::UserDirectory::Downloads) {
                    let _ = d.set_current_folder(dl);
                }
                d.connect_response(move |dlg, resp| {
                    let path = if resp == gtk::ResponseType::Accept { dlg.filename().map(|p| p.to_string_lossy().into_owned()) } else { None };
                    let _ = tx.send(path);
                    PICKER.with(|p| p.borrow_mut().take());
                });
                d.show();
                PICKER.with(|p| *p.borrow_mut() = Some(d));
            })
            .map_err(|e| e.to_string())?;
        blocking(move || Ok(rx.recv().unwrap_or(None))).await
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = window;
        Ok(None)
    }
}

/// Revisa un AppImage antes de instalarlo: nombre, versión, origen, firma,
/// tamaño y SHA-256 (no cambia nada).
#[tauri::command]
pub async fn inspect_appimage(state: St<'_>, path: String) -> Result<crate::appimage::AppImageInfo, String> {
    let st = state.inner().clone();
    blocking(move || {
        let mut info = crate::appimage::inspect(&path)?;
        if info.fuse2.is_some() {
            info.fuse2 = Some(fuse2_package(&st).unwrap_or_default());
        }
        Ok(info)
    })
    .await
}

/// El paquete de FUSE 2 de esta distro, si está en el catálogo.
fn fuse2_package(st: &AppState) -> Option<(String, String)> {
    let ix = st.index.hold();
    crate::appimage::FUSE2_PACKAGES.iter().find(|(s, id)| ix.get(s, id).is_some()).map(|(s, id)| (s.to_string(), id.to_string()))
}

/// Paquete con el que instalar FUSE 2 (para los AppImages que lo piden).
#[tauri::command]
pub async fn fuse2_package_cmd(state: St<'_>) -> Result<Option<(String, String)>, String> {
    let st = state.inner().clone();
    blocking(move || Ok(fuse2_package(&st))).await
}

/// Revisa un paquete descargado (.flatpakref, .pkg.tar.zst, .rpm…).
#[tauri::command]
pub async fn inspect_package(state: St<'_>, path: String) -> Result<crate::localpkg::LocalPackage, String> {
    let st = state.inner().clone();
    blocking(move || crate::localpkg::inspect(&path, |id| st.index.hold().get("flatpak", id).is_some())).await
}

/// Instala un paquete descargado con el gestor de la distro, como una tarea
/// más (con su progreso y su registro).
#[tauri::command]
pub async fn install_package(state: St<'_>, path: String, scope: Option<FlatpakScope>) -> Result<u64, String> {
    let st = state.inner().clone();
    blocking(move || {
        // Se revisa otra vez justo antes: el archivo pudo cambiar.
        let p = crate::localpkg::inspect(&path, |_| false)?;
        let source = p.source.clone().ok_or_else(|| tr!("Este paquete no se puede instalar."))?;
        let src = st.source(&source)?;
        require_verified(&src)?;
        let scope = scope.unwrap_or(st.settings.hold().flatpak_scope);
        if p.kind == "flatpakref" {
            crate::sources::flatpak::Flatpak::new().verify_scope(scope)?;
        }
        let steps = crate::localpkg::install_steps(&p, scope)?;
        st.jobs.enqueue(Job { kind: JobKind::Install, source: src, target: Some(p.id.clone()), name: p.name.clone(), steps })
    })
    .await
}

/// Instala el AppImage revisado (solo si sigue siendo el mismo archivo).
#[tauri::command]
pub async fn install_appimage(path: String, sha256: String, replace: bool) -> Result<String, String> {
    blocking(move || crate::appimage::install(&path, &sha256, replace)).await
}

/// Restos de AppImages que ya no están (lanzadores que apuntan a nada).
#[tauri::command]
pub async fn list_orphans() -> Result<Vec<crate::local::Orphan>, String> {
    blocking(|| Ok(crate::local::orphans())).await
}

/// Devuelve a su sitio un AppImage que está en la papelera.
#[tauri::command]
pub async fn restore_orphan(desktop_id: String) -> Result<String, String> {
    blocking(move || crate::local::restore(&desktop_id)).await
}

/// Qué se iría al eliminar una de tus AppImages (nada se borra aún).
#[tauri::command]
pub async fn local_removal_plan(desktop_id: String) -> Result<crate::local::RemovalPlan, String> {
    blocking(move || crate::local::removal_plan(&desktop_id)).await
}

/// La elimina: a la papelera, lo obligatorio y lo marcado.
#[tauri::command]
pub async fn local_remove(desktop_id: String, paths: Vec<String>) -> Result<crate::local::RemovalReport, String> {
    blocking(move || crate::local::remove(&desktop_id, &paths)).await
}

#[tauri::command]
pub async fn launch_local(desktop_id: String) -> Result<(), String> {
    blocking(move || {
        let t = crate::local::target(&desktop_id).ok_or_else(|| tr!("Esa app ya no está en tu carpeta de lanzadores."))?;
        crate::launch::launch(&t)
    })
    .await
}

/// Enseña en su carpeta el programa de una de tus apps.
#[tauri::command]
pub async fn open_local_folder(desktop_id: String) -> Result<(), String> {
    blocking(move || {
        let p = crate::local::program(&desktop_id).ok_or_else(|| tr!("Esa app ya no está en tu carpeta de lanzadores."))?;
        crate::place::show(&p)
    })
    .await
}

/// Actualizaciones de una fuente (ver `list_installed`).
#[tauri::command]
pub async fn list_updates(state: St<'_>, source: String) -> Result<UpdatesReport, String> {
    let st = state.inner().clone();
    blocking(move || {
        let src = st.source(&source)?;
        let (updates, notes, total) = src.updates_sized()?;
        let mut rep = UpdatesReport { updates, notes, all_only: vec![], download: HashMap::new(), restart: src.kind().native() && crate::distro::restart_needed() };
        if src.update_all_only() {
            rep.all_only.push(source.clone());
        }
        if let Some(t) = total {
            rep.download.insert(source, t);
        }
        // Las apps (con ficha en el catálogo) se ven con su nombre e icono.
        let ix = st.index.hold();
        for u in rep.updates.iter_mut() {
            if let Some(e) = ix.get(&u.source, &u.id).filter(|e| e.desktop) {
                u.app = true;
                u.name = e.name;
                u.icon = e.icon;
            }
        }
        Ok(rep)
    })
    .await
}

#[tauri::command]
pub async fn verify_sources(state: St<'_>) -> Result<HashMap<String, VerifyReport>, String> {
    let st = state.inner().clone();
    blocking(move || Ok(st.sources.iter().filter(|s| s.available()).map(|s| (s.kind().as_str().to_string(), s.verify())).collect())).await
}

#[tauri::command]
pub async fn refresh_catalog(app: AppHandle, state: St<'_>, force: bool) -> Result<(), String> {
    let st = state.inner().clone();
    std::thread::spawn(move || refresh_all(&app, &st, force));
    Ok(())
}

#[tauri::command]
pub async fn cancel_job(state: St<'_>, id: u64) -> Result<(), String> {
    let st = state.inner().clone();
    // Parar pacman pide la contraseña y espera la respuesta.
    blocking(move || if id >= crate::curseforge::FIRST_JOB { crate::curseforge::cancel(id) } else if id >= crate::itch::FIRST_JOB { crate::itch::cancel(id) } else { st.jobs.cancel(id) }).await
}

#[tauri::command]
pub async fn set_settings(app: AppHandle, state: St<'_>, settings: Settings) -> Result<Applied, String> {
    crate::settings::save(&settings)?;
    let language = crate::i18n::set(settings.language.as_deref()).to_string();
    // Las fichas en caché llevan textos en el idioma anterior.
    state.details.hold().clear();
    let (turned_on, back) = {
        let old = state.settings.hold();
        (settings.reviews && !old.reviews, old.hidden.iter().any(|h| !settings.hidden.contains(h)))
    };
    let light = crate::perf::light(settings.performance);
    *state.settings.hold() = settings;
    if back {
        // Una tienda que vuelve: mientras no se veía no se actualizaba.
        let (st, app) = (state.inner().clone(), app.clone());
        std::thread::spawn(move || refresh_all(&app, &st, false));
    }
    if turned_on {
        // Al activar las reseñas, las valoraciones se descargan ya.
        let st = state.inner().clone();
        std::thread::spawn(move || {
            refresh_ratings(&st, false);
            crate::release_memory();
            let _ = app.emit("catalog-done", true);
        });
    }
    Ok(Applied { language, light })
}

/// Lo que queda en uso tras guardar los ajustes.
#[derive(Serialize)]
pub struct Applied {
    language: String,
    light: bool,
}

// ---------------------------------------------------------------------------
// Carga del catálogo en segundo plano
// ---------------------------------------------------------------------------

const FLATHUB_TTL_SECS: u64 = 24 * 3600;

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn set_status(app: &AppHandle, st: &AppState, src: &str, s: CatalogStatus) {
    st.status.hold().insert(src.into(), s.clone());
    let _ = app.emit("catalog", serde_json::json!({ "source": src, "status": s }));
}

/// Vuelve a leer lo instalado de una fuente. Avisa a la interfaz solo si hay
/// cambios, salvo que se pida (`always`: acaba de terminar una tarea).
pub fn refresh_installed(app: &AppHandle, st: &AppState, src: &Arc<dyn Source>, always: bool) -> Result<(), String> {
    let name = src.kind().as_str();
    let list = src.installed()?;
    let linked = !src.kind().flatpak() && link_desktop_apps(&st.index, &st.writer, src.as_ref(), &list)?;
    let items: Vec<(String, String)> = list.into_iter().map(|a| (a.id, a.version)).collect();
    let changed = {
        let mut w = st.writer.hold();
        w.replace_installed(name, &items).map_err(|e| e.to_string())?;
        w.take_dirty()
    };
    if changed || linked || always {
        st.details.hold().clear();
        let _ = app.emit("installed-changed", name);
    }
    Ok(())
}

/// Reconoce apps instaladas que no traen AppStream por sus `.desktop`:
/// paquetes de repos de terceros (`brave-bin`) se unen a su app de Flathub, y
/// los instalados fuera de los repositorios (AUR) se añaden al índice como
/// instalados, para que la tienda sepa que ya los tienes.
pub fn link_desktop_apps(index: &Mutex<Index>, writer: &Mutex<Index>, src: &dyn Source, list: &[InstalledApp]) -> Result<bool, String> {
    let name = src.kind().as_str();
    // Qué paquetes hay que mirar (sin tener el índice bloqueado mientras se
    // leen archivos): los que no tienen AppStream o no están en el catálogo.
    let todo: Vec<(&InstalledApp, bool)> = {
        let ix = index.hold();
        list.iter()
            .filter_map(|a| match ix.get(name, &a.id) {
                None => Some((a, true)),
                Some(e) if e.repo.as_deref() == Some("local") => Some((a, true)),
                Some(e) if e.appstream_id.is_none() => Some((a, false)),
                Some(_) => None,
            })
            .collect()
    };
    let ids: Vec<String> = todo.iter().map(|(a, _)| a.id.clone()).collect();
    let files = src.desktop_files(&ids);
    let mut local = vec![];
    // (enlace, rango)
    let mut found: Vec<(crate::index::Link, u8)> = vec![];
    {
        let flathub = if files.is_empty() { vec![] } else { index.hold().flathub_apps() };
        for (a, outside) in todo {
            let Some(paths) = files.get(&a.id) else { continue };
            let apps: Vec<_> = paths.iter().filter_map(|p| crate::desktop::read(p)).collect();
            let Some(main) = apps.first() else { continue };
            let m = Index::flathub_match(&flathub, &a.id, &apps);
            let icon = main.icon.as_deref().and_then(crate::desktop::icon_path);
            if outside {
                local.push(AppEntry {
                    source: name.into(),
                    id: a.id.clone(),
                    name: main.name.clone(),
                    summary: if main.comment.is_empty() { a.summary.clone() } else { main.comment.clone() },
                    version: a.version.clone(),
                    icon: icon.clone(),
                    ..Default::default()
                });
            }
            let (grp, rank) = m.map(|(g, r)| (Some(g), r)).unwrap_or((None, u8::MAX));
            found.push((crate::index::Link { id: a.id.clone(), grp, desktop_id: main.id.clone(), name: main.name.clone(), icon }, rank));
        }
    }
    // Una app de Flathub, un paquete: si dos se parecen (brave-bin y
    // brave-origin-bin), se queda la coincidencia más fuerte.
    let mut best: HashMap<String, u8> = HashMap::new();
    for (l, r) in &found {
        if let Some(g) = &l.grp {
            let e = best.entry(g.clone()).or_insert(*r);
            *e = (*e).min(*r);
        }
    }
    let links: Vec<crate::index::Link> = found
        .into_iter()
        .map(|(mut l, r)| {
            l.grp = l.grp.filter(|g| best.get(g) == Some(&r));
            l
        })
        .collect();
    let mut w = writer.hold();
    w.replace_links(name, &local, &links).map_err(|e| e.to_string())?;
    Ok(w.take_dirty())
}

/// Si las listas guardadas son de otro día, la portada abriría con la app del
/// día de ayer y cambiaría al llegar la de hoy. Se piden ya y se espera (la
/// pantalla de carga lo tapa); todas las llamadas simultáneas esperan a la
/// misma descarga. Devuelve `true` si, pasado el plazo, siguen siendo las de
/// ayer (la portada no las enseña); sin red, se usan las guardadas.
fn home_for_today(app: &AppHandle, st: &Arc<AppState>) -> bool {
    use std::sync::Condvar;
    use std::time::Duration;
    static GATE: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());
    let is_fresh = || {
        let today = crate::home::date(now());
        st.index.hold().meta("fetched:home").is_some_and(|s| s.starts_with(&format!("{today}/")))
    };
    if is_fresh() || !st.sources.iter().any(|s| s.kind() == SourceKind::Flatpak && s.available()) {
        return false;
    }
    let (lock, cv) = &GATE;
    let mut busy = lock.hold();
    if !*busy {
        *busy = true;
        let (app, st) = (app.clone(), st.clone());
        std::thread::spawn(move || {
            refresh_home(&app, &st, true);
            *GATE.0.hold() = false;
            GATE.1.notify_all();
        });
    }
    let (busy, _) = cv.wait_timeout_while(busy, Duration::from_secs(6), |b| *b).unwrap();
    // Aún descargando: lo guardado es de otro día. Si terminó sin conseguirlo
    // (sin red), vale lo guardado.
    *busy
}

fn saved_shot(ix: &Index, id: &str) -> Option<String> {
    ix.meta("home_shot")?.split_once('\t').filter(|(sid, _)| *sid == id).map(|(_, url)| url.to_string())
}

/// Primera captura de la app del día. Se guarda con el id de la app para no
/// pedir la ficha cada vez que se abre, y se deja permitida para media://.
fn day_shot(st: &AppState, id: &str) -> Result<Option<String>, String> {
    let saved = saved_shot(&st.index.hold(), id);
    let url = match saved {
        Some(url) => url,
        None => {
            let d = compute_detail(st, "flatpak", id)?;
            // La miniatura (~752 px) llena su hueco de sobra: la grande ocupa
            // ocho megas en memoria una vez descomprimida.
            let Some(url) = d.screenshots.first().map(|s| s.thumb.clone()) else { return Ok(None) };
            st.writer.hold().set_meta("home_shot", &format!("{id}\t{url}"));
            url
        }
    };
    st.allowed_media.hold().insert(url.clone());
    Ok(Some(url))
}

/// Listas de la portada (Flathub), cada 6 horas o al cambiar de día.
fn refresh_home(app: &AppHandle, st: &AppState, force: bool) {
    const TTL: u64 = 6 * 3600;
    let today = crate::home::date(now());
    let stamp = format!("{today}/{}", now() / TTL);
    if !force && st.index.hold().meta("fetched:home").as_deref() == Some(stamp.as_str()) {
        return;
    }
    match crate::home::fetch(&today) {
        Ok(l) => {
            let text = serde_json::to_string(&l).unwrap_or_default();
            let changed = st.index.hold().meta("home").as_deref() != Some(text.as_str());
            let w = st.writer.hold();
            w.set_meta("home", &text);
            w.set_meta("fetched:home", &stamp);
            drop(w);
            if changed {
                let _ = app.emit("home-changed", ());
            }
        }
        // Sin red la portada sigue con las listas guardadas; el catálogo ya
        // avisa de que Flathub no responde.
        Err(e) => crate::note!("[portada] {e}"),
    }
}

/// Valoraciones de ODRS, como mucho una vez al día.
fn refresh_ratings(st: &AppState, force: bool) {
    if !st.settings.hold().reviews {
        return;
    }
    let fetched = st.index.hold().meta("fetched:odrs").and_then(|v| v.parse::<u64>().ok());
    if !force && fetched.is_some_and(|t| now().saturating_sub(t) < FLATHUB_TTL_SECS) {
        return;
    }
    match crate::reviews::fetch_ratings() {
        Ok(items) => {
            let mut ix = st.writer.hold();
            if ix.replace_ratings(&items).is_ok() {
                ix.set_meta("fetched:odrs", &now().to_string());
                crate::note!("[catálogo] odrs: {} valoraciones", items.len());
            }
        }
        Err(e) => crate::note!("[catálogo] odrs: {e}"),
    }
}

pub fn refresh_all(app: &AppHandle, st: &Arc<AppState>, force: bool) {
    use std::sync::atomic::Ordering::SeqCst;
    // Una sola recarga a la vez. Si se pide otra mientras tanto (el botón
    // «Reintentar»), se hace al terminar: nunca se pierde.
    if st.refreshing.swap(true, SeqCst) {
        if force {
            st.refresh_again.store(true, SeqCst);
        }
        return;
    }
    // Se suelta también si algo falla a medias: si no, no se podría volver a recargar.
    struct Release<'a>(&'a std::sync::atomic::AtomicBool);
    impl Drop for Release<'_> {
        fn drop(&mut self) {
            self.0.store(false, SeqCst);
        }
    }
    let release = Release(&st.refreshing);
    refresh_all_inner(app, st, force);
    crate::release_memory();
    drop(release);
    if st.refresh_again.swap(false, SeqCst) {
        refresh_all(app, st, true);
    }
}

fn refresh_all_inner(app: &AppHandle, st: &Arc<AppState>, force: bool) {
    let sources: Vec<Arc<dyn Source>> = st.sources.iter().filter(|s| s.available()).cloned().collect();
    let lang = crate::paths::lang().unwrap_or_default();
    // Primero se marca todo lo que se va a cargar, y después se empieza: la
    // interfaz no puede creer que ya ha terminado entre una fuente y otra.
    let todo: Vec<(Arc<dyn Source>, Option<String>, bool)> = {
        let ix = st.index.hold();
        sources
            .iter()
            .map(|src| {
                let name = src.kind().as_str();
                let stamp = src.catalog_stamp();
                let saved = |k: &str| ix.meta(&format!("{k}:{name}"));
                // Una tienda quitada no se descarga; lo guardado sigue dando
                // nombre e icono a lo que tenga instalado.
                let fresh = !src.kind().native() && st.is_hidden(name) || !force
                    && ix.count(name) > 0
                    && saved("lang").unwrap_or_default() == lang
                    && match &stamp {
                        Some(s) => saved("stamp").as_ref() == Some(s),
                        None => saved("fetched").and_then(|v| v.parse::<u64>().ok()).is_some_and(|t| now().saturating_sub(t) < FLATHUB_TTL_SECS),
                    };
                (src.clone(), stamp, fresh)
            })
            .collect()
    };
    for (src, _, fresh) in &todo {
        let name = src.kind().as_str();
        let count = st.index.hold().count(name);
        set_status(app, st, name, CatalogStatus { state: if *fresh { "ready" } else { "loading" }.into(), count, error: None });
    }
    st.writer.hold().take_dirty();
    // Cada fuente en su hilo: la red no espera al disco ni al revés.
    let changed: Vec<bool> = std::thread::scope(|s| {
        let running: Vec<_> = todo
            .iter()
            .map(|(src, stamp, fresh)| {
                let lang = &lang;
                s.spawn(move || {
                    let loaded = !fresh && load_source(app, st, src, stamp.as_deref(), lang);
                    if let Err(e) = refresh_installed(app, st, src, false) {
                        note_error(app, st, src.kind().as_str(), e);
                    }
                    loaded
                })
            })
            .collect();
        running.into_iter().map(|h| h.join().unwrap_or(false)).collect()
    });
    // Si la última vez se cerró a medias, quedó pendiente agrupar.
    const PENDING: &str = "groups:pending";
    if changed.contains(&true) || st.index.hold().meta(PENDING).as_deref() == Some("1") {
        // Con Flathub recién cargado (p. ej. la primera vez) se vuelven a
        // buscar las apps de Flathub de los paquetes reconocidos por .desktop.
        for n in sources.iter().filter(|s| !s.kind().flatpak()) {
            if let Err(e) = n.installed().and_then(|l| link_desktop_apps(&st.index, &st.writer, n.as_ref(), &l)) {
                note_error(app, st, n.kind().as_str(), e);
            }
        }
        {
            let w = st.writer.hold();
            w.compute_groups();
            w.set_meta(PENDING, "0");
        }
        st.details.hold().clear();
        let _ = app.emit("catalog-done", true);
    }
    refresh_ratings(st, force);
    let more = st.writer.hold().take_dirty();
    if more {
        st.details.hold().clear();
    }
    let _ = app.emit("catalog-done", more);
    if sources.iter().any(|s| s.kind() == SourceKind::Flatpak) && !st.is_hidden(SourceKind::Flatpak.as_str()) {
        refresh_home(app, st, force);
    }
    // Iconos de las apps más populares a la caché, para que la portada
    // aparezca completa al instante la próxima vez.
    if crate::perf::light(st.settings.hold().performance) {
        return;
    }
    let icons = st.index.hold().browse(None, &[], 48, 0).unwrap_or_default();
    crate::media::prefetch(icons.into_iter().rev().filter_map(|e| e.icon).filter(|i| i.starts_with("https://")).collect());
}

/// Deja un error a la vista (Ajustes, Explorar) sin quitar lo que ya funciona.
pub fn note_error(app: &AppHandle, st: &AppState, name: &str, e: String) {
    crate::note!("[{name}] {e}");
    let mut s = st.status.hold().get(name).cloned().unwrap_or_default();
    s.error = Some(e);
    set_status(app, st, name, s);
}

fn shrunk(before: i64, now: usize) -> bool {
    before >= 100 && (now as i64) < before / 4
}

/// Carga el catálogo de una fuente y lo guarda por tandas. Devuelve si ha
/// cambiado algo. Si falla a medias, lo que ya había (y lo que llegó) se queda.
fn load_source(app: &AppHandle, st: &AppState, src: &Arc<dyn Source>, stamp: Option<&str>, lang: &str) -> bool {
    let name = src.kind().as_str();
    let before = st.index.hold().count(name);
    let t0 = std::time::Instant::now();
    let mut total = 0;
    let mut changed = false;
    let mut save = || -> Result<(), String> {
        let err = |e: rusqlite::Error| tr!("No se pudo guardar el catálogo: {e}", e = e);
        st.writer.hold().begin_import(name).map_err(err)?;
        src.load_batches(&mut |batch| {
            let apps = batch.iter().any(|e| e.desktop);
            let mut w = st.writer.hold();
            w.import_batch(name, &batch).map_err(err)?;
            if w.take_dirty() && !std::mem::replace(&mut changed, true) {
                w.set_meta("groups:pending", "1");
            }
            drop(w);
            // La primera vez se avisa en cuanto hay algo que enseñar.
            if total == 0 && before == 0 && apps {
                crate::note!("[catálogo] {name}: primeras {} entradas en {:?}", batch.len(), t0.elapsed());
                set_status(app, st, name, CatalogStatus { state: "loading".into(), count: batch.len() as i64, error: None });
            }
            total += batch.len();
            Ok(())
        })?;
        // Una tienda de internet no pierde de golpe casi todo lo que tenía: es
        // que ha contestado a medias. Se queda lo de antes.
        if !src.kind().native() && shrunk(before, total) {
            return Err(tr!("La lista ha llegado casi vacía: se mantiene la anterior."));
        }
        let mut w = st.writer.hold();
        w.finish_import(name).map_err(err)?;
        changed |= w.take_dirty();
        if let Some(s) = stamp {
            w.set_meta(&format!("stamp:{name}"), s);
        }
        w.set_meta(&format!("fetched:{name}"), &now().to_string());
        w.set_meta(&format!("lang:{name}"), lang);
        Ok(())
    };
    let error = save().err();
    let count = st.index.hold().count(name);
    match &error {
        None => crate::note!("[catálogo] {name}: {count} entradas en {:?}{}", t0.elapsed(), if changed { "" } else { " (sin cambios)" }),
        Some(e) => crate::note!("[catálogo] {name}: {e}"),
    }
    set_status(app, st, name, CatalogStatus { state: if count > 0 { "ready" } else { "error" }.into(), count, error });
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn una_lista_casi_vacia_no_borra_la_buena() {
        assert!(shrunk(2500, 3) && shrunk(100, 0));
        assert!(!shrunk(0, 0) && !shrunk(12, 1) && !shrunk(2500, 2400) && !shrunk(2500, 9000));
    }
}
