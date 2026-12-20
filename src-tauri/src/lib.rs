//! Linux Store: tienda de aplicaciones para las fuentes oficiales de cada
//! distro (pacman, APT, DNF) y Flathub.

// Las fuentes se construyen con new() porque detectan el sistema; Default no aporta.
#![allow(clippy::new_without_default)]

#[macro_use]
pub mod i18n;
pub mod appstream;
pub mod commands;
pub mod dep11;
pub mod desktop;
pub mod distro;
pub mod exec;
pub mod home;
pub mod http;
pub mod index;
pub mod jobs;
pub mod appimage;
pub mod launch;
pub mod local;
pub mod localpkg;
pub mod squashfs;
pub mod trash;
pub mod media;
pub mod model;
pub mod paths;
pub mod pgp;
pub mod reviews;
pub mod selfupdate;
pub mod settings;
pub mod sources;
pub mod theme;
pub mod titlebar;

use commands::AppState;
use distro::Family;
use sources::Source;
use std::sync::{Arc, Mutex, OnceLock};
use tauri::{Emitter, Manager};

/// Elige las fuentes según la familia de la distro. Flathub siempre.
fn build_sources(family: Family) -> Vec<Arc<dyn Source>> {
    let mut v: Vec<Arc<dyn Source>> = Vec::new();
    match family {
        Family::Arch => v.push(Arc::new(sources::pacman::Pacman::new())),
        Family::Debian => v.push(Arc::new(sources::apt::Apt::new())),
        Family::Fedora => v.push(Arc::new(sources::dnf::Dnf::new())),
        Family::Other => {}
    }
    v.push(Arc::new(sources::flatpak::Flatpak::new()));
    v
}

/// WebKitGTK + driver propietario de NVIDIA en Wayland muere con "Error 71
/// (Error de protocolo)". La causa es la sincronización explícita de
/// egl-wayland (ver la misma nota en Sonora): se apaga solo esa. Con
/// LINUX_STORE_SAFE_RENDER=1 se usa el modo más compatible (sin DMA-BUF).
/// Debe ejecutarse antes de crear hilos o el webview.
fn webkit_workarounds() {
    SAFE_RENDER.get_or_init(|| std::env::var("LINUX_STORE_SAFE_RENDER").as_deref() == Ok("1"));
    let mut own = launch::OWN_ENV.lock().unwrap();
    if std::env::var("LINUX_STORE_SAFE_RENDER").as_deref() == Ok("1") {
        if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
            own.push("WEBKIT_DISABLE_DMABUF_RENDERER");
        }
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    } else if std::path::Path::new("/proc/driver/nvidia/version").exists() && std::env::var_os("__NV_DISABLE_EXPLICIT_SYNC").is_none() {
        own.push("__NV_DISABLE_EXPLICIT_SYNC");
        std::env::set_var("__NV_DISABLE_EXPLICIT_SYNC", "1");
    }
}

/// Devuelve al sistema la memoria libre que glibc se guarda tras un trabajo
/// grande (cargar el catálogo deja ~70 MB retenidos si no).
pub fn release_memory() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: malloc_trim solo recorre el montón de glibc; no toca memoria en uso.
    unsafe {
        libc::malloc_trim(0);
    }
}

/// Modo de render compatible (LINUX_STORE_SAFE_RENDER=1).
static SAFE_RENDER: OnceLock<bool> = OnceLock::new();

pub fn run() {
    webkit_workarounds();
    let distro = distro::detect();
    eprintln!("[linux-store] {} (familia {:?}), escritorio «{}»", distro.name, distro.family, distro.desktop);

    // El estado se crea en setup (necesita el AppHandle para emitir eventos);
    // el protocolo media:// lo consulta a través de esta celda.
    static STATE: OnceLock<Arc<AppState>> = OnceLock::new();

    tauri::Builder::default()
        .register_asynchronous_uri_scheme_protocol("media", |_ctx, req, responder| {
            let path = req.uri().path().to_string();
            std::thread::spawn(move || {
                let allowed = |u: &str| STATE.get().is_some_and(|s| s.media_allowed(u));
                let resp = match media::serve(&path, allowed) {
                    Some((body, ct)) => tauri::http::Response::builder()
                        .header("Content-Type", ct)
                        .header("Cache-Control", "max-age=604800")
                        .header("X-Content-Type-Options", "nosniff")
                        .body(body),
                    None => tauri::http::Response::builder().status(404).body(Vec::new()),
                };
                responder.respond(resp.unwrap());
            });
        })
        .setup(move |app| {
            let handle = app.handle().clone();
            let index_path = paths::cache_dir().join("index.sqlite");
            let index = index::Index::open(&index_path)
                .or_else(|_| {
                    // Índice corrupto: se reconstruye (es solo una caché).
                    let _ = std::fs::remove_file(&index_path);
                    index::Index::open(&index_path)
                })
                .map_err(|e| tr!("No se pudo abrir el índice: {e}", e = e))?;
            let writer = index::Index::open(&index_path).map_err(|e| tr!("No se pudo abrir el índice: {e}", e = e))?;

            let h_emit = handle.clone();
            let h_done = handle.clone();
            let jobs = jobs::Jobs::new(
                Arc::new(move |ev| {
                    let _ = h_emit.emit("job", ev);
                }),
                Arc::new(move |kind, _ok| {
                    if let Some(st) = STATE.get() {
                        if let Some(src) = st.sources.iter().find(|s| s.kind() == kind) {
                            if let Err(e) = commands::refresh_installed(&h_done, st, src, true) {
                                commands::note_error(&h_done, st, kind.as_str(), e);
                            }
                        }
                    }
                }),
            );

            let state = Arc::new(AppState {
                sources: build_sources(distro.family),
                distro: distro.clone(),
                index: Mutex::new(index),
                writer: Mutex::new(writer),
                jobs,
                allowed_media: Mutex::new(Default::default()),
                status: Mutex::new(Default::default()),
                settings: Mutex::new({
                    let s = settings::load();
                    i18n::set(s.language.as_deref());
                    s
                }),
                details: Mutex::new(Default::default()),
                reviews: Mutex::new(Default::default()),
                refreshing: Default::default(),
                refresh_again: Default::default(),
            });
            let _ = STATE.set(state.clone());
            app.manage(state.clone());

            // La ventana se crea aquí (no desde la configuración) para poder
            // elegir la transparencia: sin DMA-BUF, WebKitGTK 2.54 solo
            // repinta lo que cambia si la ventana es transparente, así que en
            // el modo compatible es opaca (y sin esquinas redondeadas).
            let safe = *SAFE_RENDER.get().unwrap_or(&false);
            let conf = app.config().app.windows.iter().find(|w| w.label == "main").cloned().ok_or_else(|| tr!("falta la ventana main"))?;
            let mut builder = tauri::WebviewWindowBuilder::from_config(app.handle(), &conf)?.transparent(!safe);
            if safe {
                builder = builder.initialization_script("document.documentElement.classList.add('opaque');");
            }
            if let Ok(win) = builder.build() {
                // Una app, no un navegador: sin caché de páginas para «atrás»
                // ni cachés grandes de recursos en memoria (las imágenes ya
                // tienen su caché en disco, en media.rs).
                #[cfg(target_os = "linux")]
                let _ = win.with_webview(|wv| {
                    use webkit2gtk::{WebContextExt, WebViewExt};
                    if let Some(ctx) = wv.inner().context() {
                        ctx.set_cache_model(webkit2gtk::CacheModel::DocumentViewer);
                    }
                });
                // Se muestra al instante: es transparente hasta que el webview
                // pinta la pantalla de carga de index.html, así que no hay
                // destello blanco. (Mostrarla desde el frontend no sirve:
                // WebKit no da fotogramas a una ventana oculta.)
                let _ = win.show();
                // WebKitGTK a veces no se entera de que el ratón ha salido de la
                // ventana (si sale rápido) y el :hover se queda puesto. GTK sí
                // lo sabe: se avisa al frontend.
                #[cfg(target_os = "linux")]
                if let Ok(gw) = win.gtk_window() {
                    use gtk::prelude::*;
                    let h = handle.clone();
                    gw.connect_leave_notify_event(move |_, ev| {
                        if ev.detail() != gtk::gdk::NotifyType::Inferior {
                            let _ = h.emit("pointer-left", ());
                        }
                        gtk::glib::Propagation::Proceed
                    });
                }
            }

            // Caché de imágenes acotada (90 días sin usar o 400 MB como mucho).
            std::thread::spawn(|| {
                std::thread::sleep(std::time::Duration::from_secs(20));
                let (n, left) = media::prune(400 * 1024 * 1024, 90);
                if n > 0 {
                    eprintln!("[caché] {n} imágenes borradas; quedan {} MB", left / 1024 / 1024);
                }
            });

            // Catálogo en segundo plano: la interfaz arranca al instante.
            let h = handle.clone();
            let st = state.clone();
            std::thread::spawn(move || commands::refresh_all(&h, &st, false));

            // Vigila el esquema de Caelestia para cambiar la paleta en vivo.
            let h = handle.clone();
            std::thread::spawn(move || {
                let mut last = theme::scheme_mtime();
                loop {
                    std::thread::sleep(std::time::Duration::from_secs(2));
                    let m = theme::scheme_mtime();
                    if m != last {
                        last = m;
                        let _ = h.emit("theme-changed", ());
                    }
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_env,
            commands::get_theme,
            commands::search,
            commands::browse,
            commands::home,
            commands::home_shot,
            commands::app_update_check,
            commands::app_update_install,
            commands::app_restart,
            commands::app_detail,
            commands::prefetch_detail,
            commands::app_reviews,
            commands::review_submit,
            commands::review_remove,
            commands::plan_install,
            commands::install,
            commands::remove,
            commands::update,
            commands::list_installed,
            commands::list_local_apps,
            commands::launch_local,
            commands::local_removal_plan,
            commands::pick_appimage,
            commands::inspect_appimage,
            commands::fuse2_package_cmd,
            commands::install_appimage,
            commands::inspect_package,
            commands::install_package,
            commands::list_orphans,
            commands::local_remove,
            commands::can_launch,
            commands::list_updates,
            commands::verify_sources,
            commands::refresh_catalog,
            commands::cancel_job,
            commands::launch_app,
            commands::set_settings,
        ])
        .run(tauri::generate_context!())
        .expect("error al iniciar Linux Store");
}
