//! La versión web: la página de itch.io de verdad, en una ventana de la app.
//! Es la reserva para cuando el resto falle, así que no usa nada de lo demás: ni
//! las listas, ni butler, ni la cuenta guardada.
//!
//! No es una ventana de Tauri: la página no tiene manera de hablar con la app.
//! No guarda cookies ni historial, no abre más ventanas, solo va por https y lo
//! único que sale de ella son las descargas que pida el usuario, que se quedan en
//! Descargas y se pueden instalar con archivo.rs.

use super::problema::Problem;
use super::{archivo, config, emitter, web};
use gtk::glib;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use tauri::{AppHandle, Manager};
use webkit2gtk::{CacheModel, CookieAcceptPolicy, CookieManagerExt, DownloadExt, NavigationPolicyDecision, NavigationPolicyDecisionExt, PermissionRequestExt, PolicyDecisionExt, PolicyDecisionType, ResponsePolicyDecision, ResponsePolicyDecisionExt, SettingsExt, URIRequestExt, WebContext, WebContextExt, WebView, WebViewExt};

thread_local! {
    /// La que está abierta. Solo se usa en el hilo de la interfaz.
    static OPEN: RefCell<Option<(gtk::Window, WebView)>> = const { RefCell::new(None) };
}

/// A dónde puede ir la ventana.
fn allowed(uri: &str) -> bool {
    ["https://", "about:", "blob:", "data:"].iter().any(|p| uri.starts_with(p)) || config::local(uri)
}

/// La página del juego al que pertenece una dirección: la de la descarga o la de
/// pagar cuelgan de ella.
pub fn game_page(uri: &str) -> Option<String> {
    let u = uri.split(['?', '#']).next()?;
    if !web::is_page(u) {
        return None;
    }
    let mut p = u.splitn(4, '/');
    let (scheme, _, host, path) = (p.next()?, p.next()?, p.next()?, p.next()?);
    let mut parts = path.split('/').filter(|s| !s.is_empty());
    // En la de pruebas, el autor va en la ruta y no en el nombre.
    let page = if config::local(u) {
        format!("{}/{}", parts.next()?, parts.next()?)
    } else {
        if format!("{scheme}//{host}") == config::get().site || host.starts_with("www.") {
            return None;
        }
        parts.next()?.to_string()
    };
    Some(format!("{scheme}//{host}/{page}"))
}

/// Dónde guardarlo, sin pisar nada.
fn free_name(dir: &Path, name: &str) -> PathBuf {
    let name: String = name.chars().filter(|c| !c.is_control() && *c != '/').collect();
    let name = name.trim_start_matches('.').trim();
    let name = if name.is_empty() { "juego" } else { name };
    let (stem, ext) = name.split_once('.').map_or((name, String::new()), |(s, e)| (s, format!(".{e}")));
    (0..).map(|n| dir.join(if n == 0 { name.to_string() } else { format!("{stem} ({n}){ext}") })).find(|p| std::fs::symlink_metadata(p).is_err()).unwrap()
}

/// Abre `url` (una página de itch.io) en la ventana.
pub fn open(app: &AppHandle, url: &str) -> Result<(), Problem> {
    if !web::is_page(url) {
        return Err(Problem::format(url));
    }
    let (a, u) = (app.clone(), url.to_string());
    app.run_on_main_thread(move || {
        let there = OPEN.with(|o| o.borrow().clone());
        let (win, view) = there.unwrap_or_else(|| build(&a));
        view.load_uri(&u);
        win.present();
        OPEN.with(|o| *o.borrow_mut() = Some((win, view)));
    })
    .map_err(|e| e.to_string().into())
}

fn context() -> WebContext {
    let ctx = WebContext::new_ephemeral();
    ctx.set_cache_model(CacheModel::DocumentViewer);
    // El proceso que lee la página, encerrado. Dentro de un AppImage no se puede.
    if crate::appimage::own().is_none() && super::juegos::can_isolate() && crate::exec::system_bin("xdg-dbus-proxy").is_some() {
        ctx.set_sandbox_enabled(true);
    }
    if let Some(c) = ctx.cookie_manager() {
        c.set_accept_policy(CookieAcceptPolicy::NoThirdParty);
    }
    ctx
}

fn build(app: &AppHandle) -> (gtk::Window, WebView) {
    let ctx = context();
    let view = WebView::with_context(&ctx);
    if let Some(s) = WebViewExt::settings(&view) {
        s.set_enable_developer_extras(false);
        s.set_javascript_can_open_windows_automatically(false);
        if crate::safe_render() {
            s.set_hardware_acceleration_policy(webkit2gtk::HardwareAccelerationPolicy::Never);
        }
    }

    let win = gtk::Window::new(gtk::WindowType::Toplevel);
    let (w, h) = crate::window::screen().work.map_or((1160.0, 780.0), crate::window::initial_size);
    win.set_default_size(w as i32, h as i32);
    win.set_icon_name(Some("linux-store"));
    let bar = gtk::HeaderBar::new();
    bar.set_show_close_button(true);
    bar.set_title(Some(&tr!("itch.io: versión web")));
    let button = |icon: &str, tip: String| {
        let b = gtk::Button::from_icon_name(Some(icon), gtk::IconSize::Button);
        b.set_tooltip_text(Some(&tip));
        bar.pack_start(&b);
        b
    };
    let back = button("go-previous-symbolic", tr!("Atrás"));
    let next = button("go-next-symbolic", tr!("Adelante"));
    let again = button("view-refresh-symbolic", tr!("Recargar"));
    win.set_titlebar(Some(&bar));

    // Abajo, lo que pasa con la descarga.
    let foot = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    foot.set_margin(10);
    let label = gtk::Label::new(None);
    label.set_xalign(0.0);
    label.set_line_wrap(true);
    label.set_selectable(true);
    let folder = gtk::Button::with_label(&tr!("Abrir la carpeta"));
    let install = gtk::Button::with_label(&tr!("Instalar"));
    install.style_context().add_class("suggested-action");
    foot.pack_start(&label, true, true, 0);
    foot.pack_end(&install, false, false, 0);
    foot.pack_end(&folder, false, false, 0);
    let all = gtk::Box::new(gtk::Orientation::Vertical, 0);
    all.pack_start(&view, true, true, 0);
    all.pack_end(&foot, false, false, 0);
    win.add(&all);
    all.show_all();
    bar.show_all();
    foot.hide();

    back.connect_clicked(glib::clone!(@weak view => move |_| view.go_back()));
    next.connect_clicked(glib::clone!(@weak view => move |_| view.go_forward()));
    again.connect_clicked(glib::clone!(@weak view => move |_| view.reload()));

    // La dirección, siempre a la vista: aquí se puede escribir una contraseña.
    let page = Rc::new(RefCell::new(None::<String>));
    view.connect_uri_notify(glib::clone!(@weak bar, @weak back, @weak next, @strong page => move |v| {
        let uri = v.uri().unwrap_or_default();
        bar.set_subtitle(Some(&uri));
        back.set_sensitive(v.can_go_back());
        next.set_sensitive(v.can_go_forward());
        if let Some(p) = game_page(&uri) {
            *page.borrow_mut() = Some(p);
        }
    }));
    view.connect_decide_policy(|_, d, kind| {
        match kind {
            PolicyDecisionType::Response => {
                let Some(r) = d.downcast_ref::<ResponsePolicyDecision>() else { return false };
                if r.is_mime_type_supported() {
                    return false;
                }
                d.download();
                true
            }
            _ => {
                let uri = d.downcast_ref::<NavigationPolicyDecision>().and_then(|n| n.navigation_action()).and_then(|a| a.request()).and_then(|r| r.uri());
                if uri.is_some_and(|u| allowed(&u)) {
                    return false;
                }
                d.ignore();
                true
            }
        }
    });
    // Lo que quiera abrir en otra ventana, en esta.
    view.connect_create(|v, a| {
        if let Some(u) = a.request().and_then(|r| r.uri()).filter(|u| allowed(u)) {
            v.load_uri(&u);
        }
        None
    });
    view.connect_permission_request(|_, r| {
        r.deny();
        true
    });
    view.connect_web_process_terminated(glib::clone!(@weak label, @weak foot, @weak folder, @weak install => move |_, _| {
        label.set_text(&tr!("La página se ha cerrado por un fallo. Pulsa Recargar."));
        folder.hide();
        install.hide();
        foot.show();
    }));

    // Lo último descargado: el archivo y la página del juego.
    let got = Rc::new(RefCell::new(None::<(PathBuf, Option<String>)>));
    let turn = Rc::new(Cell::new(0u32));
    ctx.connect_download_started(glib::clone!(@weak label, @weak foot, @weak folder, @weak install, @strong got, @strong page, @strong turn => move |_, d| {
        turn.set(turn.get() + 1);
        // Si empieza otra, la de antes ya no escribe aquí.
        let (mine, from) = (turn.get(), page.borrow().clone());
        let current = { let turn = turn.clone(); move || turn.get() == mine };
        let file = Rc::new(RefCell::new(PathBuf::new()));
        folder.hide();
        install.hide();
        label.set_text(&tr!("Descargando…"));
        foot.show();
        d.connect_decide_destination(glib::clone!(@strong file => move |d, name| {
            let dir = glib::user_special_dir(glib::UserDirectory::Downloads).filter(|p| p.is_dir()).unwrap_or_else(glib::home_dir);
            let path = free_name(&dir, name);
            let Ok(uri) = glib::filename_to_uri(&path, None) else { return false };
            d.set_destination(&uri);
            *file.borrow_mut() = path;
            true
        }));
        let name = |f: &PathBuf| f.file_name().unwrap_or_default().to_string_lossy().to_string();
        d.connect_estimated_progress_notify(glib::clone!(@weak label, @strong file, @strong current => move |d| {
            if current() {
                label.set_text(&tr!("Descargando {name}: {n} %", name = name(&file.borrow()), n = (d.estimated_progress() * 100.0) as u32));
            }
        }));
        let failed = Rc::new(Cell::new(false));
        d.connect_failed(glib::clone!(@weak label, @strong failed, @strong current => move |_, e| {
            failed.set(true);
            if current() {
                label.set_text(&tr!("No se ha podido descargar: {e}", e = e.message()));
            }
        }));
        d.connect_finished(glib::clone!(@weak label, @weak folder, @weak install, @strong got, @strong file => move |_| {
            // «finished» llega también después de un fallo.
            if failed.get() || !current() {
                return;
            }
            let path = file.borrow().clone();
            let can = from.is_some() && archivo::pack(&path).is_some();
            let n = name(&path);
            label.set_text(&if !can {
                tr!("{name} está en Descargas. No es un juego para Linux que se pueda instalar desde aquí.", name = n)
            } else if super::juegos::can_isolate() {
                tr!("{name} está en Descargas. No lleva firma: instálalo solo si confías en el autor. Se abrirá aislado, sin ver tus archivos.", name = n)
            } else {
                tr!("{name} está en Descargas. No lleva firma: instálalo solo si confías en el autor.", name = n)
            });
            folder.show();
            install.set_visible(can);
            install.set_sensitive(true);
            *got.borrow_mut() = Some((path, from.clone()));
        }));
    }));
    folder.connect_clicked(glib::clone!(@strong got => move |_| {
        if let Some(dir) = got.borrow().as_ref().and_then(|g| g.0.parent().map(Path::to_path_buf)) {
            let _ = super::show_folder(&dir);
        }
    }));
    let a = app.clone();
    install.connect_clicked(glib::clone!(@weak label, @strong got => move |b| {
        let Some((path, Some(url))) = got.borrow().clone() else { return };
        b.set_sensitive(false);
        let (tx, rx) = std::sync::mpsc::channel();
        let (emit, done) = emitter(&a);
        // Puede preguntar a itch.io cómo se llama el juego: fuera de este hilo.
        std::thread::spawn(move || {
            let _ = tx.send(archivo::install(emit, done, path, &url));
        });
        let a = a.clone();
        glib::timeout_add_local(std::time::Duration::from_millis(100), glib::clone!(@weak label, @weak b => @default-return glib::ControlFlow::Break, move || {
            match rx.try_recv() {
                Err(std::sync::mpsc::TryRecvError::Empty) => return glib::ControlFlow::Continue,
                Ok(Ok(name)) => {
                    label.set_text(&tr!("Instalando «{name}» en Linux Store. Cuando acabe, estará en Instaladas.", name = name));
                    b.hide();
                    if let Some(w) = a.get_webview_window("main") {
                        let _ = w.set_focus();
                    }
                }
                Ok(Err(e)) => {
                    label.set_text(&e.text);
                    b.set_sensitive(true);
                }
                Err(_) => {}
            }
            glib::ControlFlow::Break
        }));
    }));

    win.connect_destroy(|_| {
        OPEN.with(|o| o.borrow_mut().take());
    });
    (win, view)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn de_que_juego_es() {
        for u in ["https://autora.itch.io/juego", "https://autora.itch.io/juego/download/abc?x=1", "https://autora.itch.io/juego/purchase"] {
            assert_eq!(game_page(u).as_deref(), Some("https://autora.itch.io/juego"), "{u}");
        }
        for u in ["https://itch.io/games/platform-linux", "https://autora.itch.io/", "https://autora.itch.io", "https://evil.com/juego", "http://autora.itch.io/juego", "about:blank", ""] {
            assert_eq!(game_page(u), None, "{u}");
        }
    }

    #[test]
    fn solo_https() {
        assert!(allowed("https://itch.io/") && allowed("about:blank"));
        assert!(!allowed("http://itch.io/") && !allowed("file:///etc/passwd") && !allowed("itch://x") && !allowed("javascript:1"));
    }

    #[test]
    fn nombres_de_descarga() {
        let d = std::env::temp_dir().join(format!("ls-desc-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(free_name(&d, "../../a.tar.gz"), d.join("a.tar.gz"));
        std::fs::write(d.join("a.tar.gz"), "").unwrap();
        assert_eq!(free_name(&d, "a.tar.gz"), d.join("a (1).tar.gz"));
        assert_eq!(free_name(&d, ".."), d.join("juego"));
        std::fs::remove_dir_all(d).unwrap();
    }
}
