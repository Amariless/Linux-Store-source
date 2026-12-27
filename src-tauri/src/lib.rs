//! Linux Store: tienda de aplicaciones para las fuentes oficiales de cada
//! distro (pacman, APT, DNF, zypper), Flathub y la Snap Store.

// Las fuentes se construyen con new() porque detectan el sistema; Default no aporta.
#![allow(clippy::new_without_default)]

#[macro_use]
pub mod i18n;
pub mod appstream;
pub mod commands;
/// Aparte, en su carpeta: ver curseforge/LEEME.md.
#[path = "../../curseforge/rust/mod.rs"]
pub mod curseforge;
pub mod dep11;
pub mod desktop;
pub mod desktop_colors;
pub mod distro;
pub mod exec;
pub mod fixes;
pub mod github;
pub mod home;
pub mod http;
/// Aparte, en su carpeta: ver itch/LEEME.md.
#[path = "../../itch/rust/mod.rs"]
pub mod itch;
pub mod itchcheck;
pub mod index;
pub mod jobs;
pub mod journal;
pub mod keep;
pub mod appimage;
pub mod launch;
pub mod local;
pub mod localpkg;
pub mod squashfs;
pub mod trash;
pub mod media;
pub mod meter;
pub mod model;
pub mod paths;
pub mod pcgames;
pub mod place;
pub mod perf;
pub mod pgp;
pub mod repair;
pub mod reviews;
pub mod selfupdate;
pub mod settings;
pub mod sources;
pub mod theme;
pub mod titlebar;
pub mod wishlist;
pub mod window;

use keep::Hold;
use commands::AppState;
use distro::Family;
use sources::Source;
use std::sync::{Arc, Mutex, OnceLock};
use tauri::{Emitter, Manager};

/// Elige las fuentes que hay en este sistema: el gestor de la distro, si está
/// instalado, y snap solo si ya se usa. Flathub siempre: si falta Flatpak, la
/// tienda ofrece activarlo.
fn build_sources(family: Family) -> Vec<Arc<dyn Source>> {
    let mut v: Vec<Arc<dyn Source>> = Vec::new();
    match family {
        Family::Arch => v.push(Arc::new(sources::pacman::Pacman::new())),
        Family::Debian => v.push(Arc::new(sources::apt::Apt::new())),
        Family::Fedora => v.push(Arc::new(sources::dnf::Dnf::new())),
        Family::Suse => v.push(Arc::new(sources::zypper::Zypper::new())),
        Family::Other => {}
    }
    v.push(Arc::new(sources::snap::Snap::new()));
    v.retain(|s| s.available());
    v.insert(v.iter().take_while(|s| s.kind().native()).count(), Arc::new(sources::flatpak::Flatpak::new()));
    let elementary = sources::elementary::Elementary::new();
    if matches!(std::env::consts::ARCH, "x86_64" | "aarch64") {
        // Sin mirar si está flatpak: se puede instalar con la tienda abierta.
        v.insert(v.iter().take_while(|s| s.kind() != model::SourceKind::Snap).count(), Arc::new(elementary));
    }
    v
}

/// WebKitGTK + driver propietario de NVIDIA en Wayland muere con "Error 71
/// (Error de protocolo)". La causa es la sincronización explícita de
/// egl-wayland (ver la misma nota en Sonora): se apaga solo esa.
///
/// El modo más compatible (sin DMA-BUF) es también el más ligero: sin cargar
/// OpenGL, el proceso web ocupa la mitad (233 MB en vez de 481) y, si no hay
/// GPU, el desplazamiento gasta un tercio. Por eso se usa en modo ligero y sin
/// GPU. LINUX_STORE_SAFE_RENDER=1|0 lo fuerza.
/// Debe ejecutarse antes de crear hilos o el webview.
fn webkit_workarounds() {
    let safe = *SAFE_RENDER.get_or_init(|| match std::env::var("LINUX_STORE_SAFE_RENDER").as_deref() {
        Ok("1") => true,
        Ok("0") => false,
        _ => perf::light(settings::load().performance) || !perf::has_gpu(),
    });
    let mut own = launch::OWN_ENV.hold();
    if safe {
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

/// Modo de render compatible (ver webkit_workarounds).
static SAFE_RENDER: OnceLock<bool> = OnceLock::new();

pub fn safe_render() -> bool {
    *SAFE_RENDER.get().unwrap_or(&false)
}

pub fn run() {
    settings::first_run();
    journal::watch();
    webkit_workarounds();
    let distro = distro::detect();
    crate::note!("[linux-store] {} (familia {:?}), escritorio «{}»", distro.name, distro.family, distro.desktop);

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
                    jobs::tell(&h_emit, ev);
                }),
                Arc::new(move |kind, _ok| {
                    if let Some(st) = STATE.get() {
                        // «Actualizar todo» de Flathub alcanza a lo demás de flatpak.
                        for src in st.sources.iter().filter(|s| s.available() && (s.kind() == kind || s.kind().flatpak() && kind.flatpak())) {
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
            // Opaca también si no hay transparencia de verdad: las esquinas
            // saldrían negras.
            let screen = window::screen();
            let opaque = safe || !screen.transparent;
            let light = perf::light(state.settings.hold().performance);
            let mut builder = tauri::WebviewWindowBuilder::from_config(app.handle(), &conf)?.transparent(!opaque);
            if let Some(work) = screen.work {
                let (w, h) = window::initial_size(work);
                builder = builder.inner_size(w, h).center();
            }
            if let Some(least) = screen.least {
                let (w, h) = window::min_size((conf.min_width.unwrap_or(760.0), conf.min_height.unwrap_or(520.0)), least);
                builder = builder.min_inner_size(w, h);
            }
            // Las dos clases, antes del primer fotograma.
            let classes: Vec<&str> = [(opaque, "opaque"), (light, "lite")].iter().filter(|c| c.0).map(|c| c.1).collect();
            if !classes.is_empty() {
                builder = builder.initialization_script(format!("document.documentElement.className += ' {}';", classes.join(" ")));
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
                // Cerrar ahora cortaría lo que se está instalando: se pregunta.
                let (h, st) = (handle.clone(), state.clone());
                win.on_window_event(move |e| {
                    if let tauri::WindowEvent::CloseRequested { api, .. } = e {
                        if commands::working(&st) > 0 {
                            api.prevent_close();
                            let _ = h.emit("close-asked", ());
                        }
                    }
                });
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
                github::prune();
                itch::web::prune();
                let (n, left) = media::prune(400 * 1024 * 1024, 90);
                if n > 0 {
                    crate::note!("[caché] {n} imágenes borradas; quedan {} MB", left / 1024 / 1024);
                }
            });

            // Catálogo en segundo plano: la interfaz arranca al instante.
            let h = handle.clone();
            let st = state.clone();
            std::thread::spawn(move || commands::refresh_all(&h, &st, false));

            // Los colores del escritorio (o de Caelestia) cambian en vivo.
            let h = handle.clone();
            desktop_colors::watch(move || {
                let _ = h.emit("theme-changed", ());
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_env,
            commands::get_theme,
            commands::search,
            commands::search_online,
            commands::browse,
            commands::home,
            commands::home_shot,
            commands::app_update_check,
            commands::app_update_install,
            commands::app_restart,
            commands::close_later,
            commands::own_appimage,
            commands::opened_file,
            commands::app_detail,
            commands::prefetch_detail,
            commands::app_reviews,
            commands::review_submit,
            commands::review_remove,
            commands::plan_install,
            commands::flathub_plan,
            commands::flathub_add,
            commands::install,
            commands::remove,
            commands::update,
            commands::repair_plan,
            commands::repair,
            commands::reset_plan,
            commands::reset_data,
            commands::restore_backup,
            commands::discard_backup,
            commands::list_installed,
            commands::list_local_apps,
            commands::list_pc_games,
            commands::ask_pc_game,
            commands::open_pc_game_folder,
            commands::launch_local,
            commands::open_local_folder,
            commands::local_removal_plan,
            commands::pick_appimage,
            commands::inspect_appimage,
            commands::fuse2_package_cmd,
            commands::install_appimage,
            commands::inspect_package,
            commands::install_package,
            github::gh_browse,
            github::gh_colors,
            github::gh_search,
            github::gh_project,
            github::gh_safety,
            github::gh_look,
            github::gh_download,
            github::gh_cancel,
            github::gh_install,
            github::gh_updates,
            github::gh_save,
            github::gh_discard,
            github::open_link,
            curseforge::cf_status,
            curseforge::cf_set_key,
            curseforge::cf_forget_key,
            curseforge::cf_heal,
            curseforge::cf_games,
            curseforge::cf_classes,
            curseforge::cf_search,
            curseforge::cf_page,
            curseforge::cf_projects,
            curseforge::cf_files,
            curseforge::cf_pick_folder,
            curseforge::cf_install,
            curseforge::cf_installed,
            curseforge::cf_folder,
            curseforge::cf_remove,
            curseforge::cf_updates,
            curseforge::cf_update,
            wishlist::wishes,
            wishlist::wish_add,
            wishlist::wish_remove,
            wishlist::wish_check,
            journal::note_ui,
            journal::open_journal,
            wishlist::wish_folders,
            wishlist::wish_folder,
            wishlist::wish_move,
            itchcheck::itch_check,
            itchcheck::itch_check_stop,
            itch::itch_status,
            itch::itch_fresh,
            itch::itch_setup,
            itch::itch_newer,
            itch::itch_heal,
            itch::itch_web,
            itch::itch_web_search,
            itch::itch_reset,
            itch::itch_login_browser,
            itch::itch_login_cancel,
            itch::itch_login_key,
            itch::itch_me,
            itch::itch_logout,
            itch::itch_list,
            itch::itch_tags,
            itch::itch_search,
            itch::itch_facts,
            itch::itch_library,
            itch::itch_page,
            itch::itch_offer,
            itch::itch_own,
            itch::itch_install,
            itch::itch_installed,
            itch::itch_play,
            itch::itch_options,
            itch::itch_folder,
            itch::itch_remove,
            itch::itch_updates,
            itch::itch_update,
            commands::list_orphans,
            commands::restore_orphan,
            commands::local_remove,
            commands::can_launch,
            commands::list_updates,
            commands::verify_sources,
            commands::refresh_catalog,
            commands::cancel_job,
            commands::launch_app,
            commands::open_app_folder,
            commands::set_settings,
        ])
        .run(tauri::generate_context!())
        .expect("error al iniciar Linux Store");
}
