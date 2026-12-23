//! Colores y modo (claro u oscuro) del escritorio. KDE los guarda en
//! `kdeglobals`; los demás, en el tema de GTK, en `gtk.css` y en el portal
//! (acento y preferencia). Lo que falte lo pone la paleta de la app.

use crate::sources::parse_ini;
use crate::theme::{hex_to_oklch, norm_hex};
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

/// Colores que se toman del escritorio, en #rrggbb.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Colors {
    pub background: Option<String>,
    /// Fondo del contenido (listas, texto): las tarjetas en modo claro.
    pub view: Option<String>,
    pub text: Option<String>,
    pub dim: Option<String>,
    pub accent: Option<String>,
    pub on_accent: Option<String>,
    pub error: Option<String>,
    pub ok: Option<String>,
}

impl Colors {
    /// Completa lo que falta con otra fuente.
    fn or(self, o: Colors) -> Colors {
        Colors {
            background: self.background.or(o.background),
            view: self.view.or(o.view),
            text: self.text.or(o.text),
            dim: self.dim.or(o.dim),
            accent: self.accent.or(o.accent),
            on_accent: self.on_accent.or(o.on_accent),
            error: self.error.or(o.error),
            ok: self.ok.or(o.ok),
        }
    }

    pub fn dark(&self) -> Option<bool> {
        self.background.as_deref().and_then(hex_to_oklch).map(|c| c.0 < 0.6)
    }
}

pub fn is_kde() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_ascii_uppercase().split(':').any(|d| d == "KDE")
}

// ---------- KDE ----------

/// «32,35,38», «32,35,38,255» o «#202326».
fn kde_color(v: &str) -> Option<String> {
    if v.starts_with('#') {
        return norm_hex(&v[..v.len().min(7)]);
    }
    let n: Vec<u8> = v.split(',').map(|x| x.trim().parse()).collect::<Result<_, _>>().ok()?;
    (n.len() == 3 || n.len() == 4).then(|| format!("#{:02x}{:02x}{:02x}", n[0], n[1], n[2]))
}

/// Un `kdeglobals` o un esquema `.colors` (mismo formato).
pub fn parse_kde(text: &str) -> (Colors, Option<String>) {
    let ini: HashMap<String, HashMap<String, String>> = parse_ini(text).into_iter().collect();
    let get = |s: &str, k: &str| ini.get(s).and_then(|kv| kv.get(k));
    let color = |s: &str, k: &str| get(s, k).and_then(|v| kde_color(v));
    let c = Colors {
        background: color("Colors:Window", "BackgroundNormal"),
        view: color("Colors:View", "BackgroundNormal"),
        text: color("Colors:Window", "ForegroundNormal"),
        dim: color("Colors:Window", "ForegroundInactive"),
        accent: color("General", "AccentColor").or_else(|| color("Colors:Selection", "BackgroundNormal")),
        on_accent: color("Colors:Selection", "ForegroundNormal"),
        error: color("Colors:View", "ForegroundNegative"),
        ok: color("Colors:View", "ForegroundPositive"),
    };
    (c, get("General", "ColorScheme").cloned())
}

/// Los de la persona, los del aspecto global que eligió y los de la distro.
fn kde_files() -> Vec<PathBuf> {
    let home = crate::paths::config_home();
    vec![home.join("kdeglobals"), home.join("kdedefaults/kdeglobals"), "/etc/xdg/kdeglobals".into()]
}

fn data_dirs() -> Vec<PathBuf> {
    let sys = std::env::var("XDG_DATA_DIRS").ok().filter(|v| !v.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    std::iter::once(crate::paths::data_home()).chain(sys.split(':').map(PathBuf::from)).collect()
}

fn kde() -> Colors {
    let (mut c, mut scheme) = (Colors::default(), None);
    for f in kde_files() {
        let Ok(text) = std::fs::read_to_string(f) else { continue };
        let (more, name) = parse_kde(&text);
        // Un archivo que nombra otro esquema no completa los colores de este.
        if c.background.is_none() {
            c = c.or(more);
        }
        scheme = scheme.or(name);
    }
    if c.background.is_none() || c.text.is_none() {
        let name = scheme.unwrap_or_else(|| "BreezeLight".into());
        if !name.contains('/') {
            let file = format!("color-schemes/{name}.colors");
            if let Some(t) = data_dirs().iter().find_map(|d| std::fs::read_to_string(d.join(&file)).ok()) {
                c = c.or(parse_kde(&t).0);
            }
        }
    }
    c
}

// ---------- GTK ----------

/// Los `@define-color nombre valor;` de un `gtk.css`, con las referencias a
/// otros nombres resueltas. Las expresiones (`mix(…)`) se dejan sin definir.
pub fn parse_gtk_css(css: &str) -> HashMap<String, String> {
    let mut raw: HashMap<&str, &str> = HashMap::new();
    for part in css.split("@define-color").skip(1) {
        let Some((name, value)) = part.split(';').next().and_then(|d| d.trim().split_once(char::is_whitespace)) else { continue };
        raw.insert(name, value.trim());
    }
    raw.iter().filter_map(|(k, v)| Some((k.to_string(), resolve(&raw, v)?))).collect()
}

fn resolve<'a>(raw: &HashMap<&'a str, &'a str>, mut v: &'a str) -> Option<String> {
    for _ in 0..8 {
        match v.strip_prefix('@') {
            Some(n) => v = raw.get(n.trim())?,
            None => return css_color(v),
        }
    }
    None
}

fn css_color(v: &str) -> Option<String> {
    let rgba: gtk::gdk::RGBA = v.parse().ok()?;
    (rgba.alpha() > 0.95).then(|| rgba_hex(&rgba))
}

fn rgba_hex(c: &gtk::gdk::RGBA) -> String {
    let b = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", b(c.red()), b(c.green()), b(c.blue()))
}

/// Busca los nombres que usan GTK 4 (libadwaita) y GTK 3.
fn from_names(get: impl Fn(&str) -> Option<String>) -> Colors {
    let first = |names: &[&str]| names.iter().find_map(|n| get(n));
    Colors {
        background: first(&["window_bg_color", "theme_bg_color"]),
        view: first(&["view_bg_color", "theme_base_color"]),
        text: first(&["window_fg_color", "theme_fg_color"]),
        dim: None,
        accent: first(&["accent_bg_color", "theme_selected_bg_color"]),
        on_accent: first(&["accent_fg_color", "theme_selected_fg_color"]),
        error: first(&["error_color"]),
        ok: first(&["success_color"]),
    }
}

/// Los de GNOME cuando se usa su tema de siempre: los de libadwaita, que son
/// los que se ven en sus apps (el tema «Adwaita» de GTK 3 es otro más viejo).
fn adwaita(dark: bool) -> Colors {
    let c = |s: &str| Some(s.to_string());
    if dark {
        Colors { background: c("#222226"), view: c("#1d1d20"), text: c("#ffffff"), dim: None, accent: c("#3584e4"), on_accent: c("#ffffff"), error: c("#ff938c"), ok: c("#78e9ab") }
    } else {
        Colors { background: c("#fafafb"), view: c("#ffffff"), text: c("#323237"), dim: None, accent: c("#3584e4"), on_accent: c("#ffffff"), error: c("#c30000"), ok: c("#007c3d") }
    }
}

#[derive(Clone, Default)]
struct Gtk {
    theme: String,
    prefer_dark: bool,
}

/// Lo último que dijo GTK. Solo se le puede preguntar desde el hilo principal.
static GTK: Mutex<Option<Gtk>> = Mutex::new(None);

fn read_gtk() {
    let s = gtk::Settings::default();
    *GTK.lock().unwrap() = s.map(|s| Gtk { theme: s.gtk_theme_name().map(|n| n.to_string()).unwrap_or_default(), prefer_dark: s.is_gtk_application_prefer_dark_theme() });
}

/// Los colores del tema de GTK. En el hilo principal.
fn gtk_theme(theme: &str, dark: bool) -> Colors {
    if theme.is_empty() || theme.starts_with("Adwaita") || theme.starts_with("adw-gtk3") {
        return adwaita(dark);
    }
    // Se carga aparte: dentro del AppImage, el tema de la app es otro.
    let Some(provider) = gtk::CssProvider::named(theme, dark.then_some("dark")) else { return adwaita(dark) };
    let ctx = gtk::StyleContext::new();
    ctx.add_provider(&provider, gtk::STYLE_PROVIDER_PRIORITY_USER + 1);
    from_names(|n| ctx.lookup_color(n).filter(|c| c.alpha() > 0.95).map(|c| rgba_hex(&c)))
}

fn user_css() -> Colors {
    ["gtk-4.0/gtk.css", "gtk-3.0/gtk.css"]
        .iter()
        .filter_map(|f| std::fs::read_to_string(crate::paths::config_home().join(f)).ok())
        .map(|t| {
            let m = parse_gtk_css(&t);
            from_names(|n| m.get(n).cloned())
        })
        .fold(Colors::default(), Colors::or)
}

// ---------- Portal ----------

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const PORTAL_IFACE: &str = "org.freedesktop.portal.Settings";
const APPEARANCE: &str = "org.freedesktop.appearance";

fn portal(key: &str) -> Option<glib::Variant> {
    let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).ok()?;
    let args = (APPEARANCE, key).to_variant();
    let r = bus.call_sync(Some(PORTAL), PORTAL_PATH, PORTAL_IFACE, "Read", Some(&args), None, gio::DBusCallFlags::NONE, 1000, gio::Cancellable::NONE).ok()?;
    // «Read» envuelve el valor dos veces.
    let mut v = r.try_child_value(0)?;
    while let Some(inner) = v.as_variant() {
        v = inner;
    }
    Some(v)
}

/// El acento elegido. Fuera de 0..1 significa «ninguno».
fn portal_accent() -> Option<String> {
    let (r, g, b) = portal("accent-color")?.get::<(f64, f64, f64)>()?;
    [r, g, b].iter().all(|v| (0.0..=1.0).contains(v)).then(|| rgba_hex(&gtk::gdk::RGBA::new(r, g, b, 1.0)))
}

// ---------- Lo que se usa ----------

/// ¿El escritorio está en oscuro? `web` es lo que cree el motor web, que solo
/// mira si el nombre del tema acaba en «-dark» (Mint-Y-Dark-Aqua no acaba así).
pub fn dark(web: bool) -> bool {
    if is_kde() {
        if let Some(d) = kde().dark() {
            return d;
        }
    }
    let g = GTK.lock().unwrap().clone().unwrap_or_default();
    web || g.prefer_dark || g.theme.to_ascii_lowercase().contains("dark") || portal("color-scheme").and_then(|v| v.get::<u32>()) == Some(1)
}

/// Los colores del escritorio. No se llama desde el hilo principal.
pub fn load(app: &tauri::AppHandle, dark: bool) -> Colors {
    if is_kde() {
        return kde();
    }
    let theme = GTK.lock().unwrap().clone().unwrap_or_default().theme;
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = app.run_on_main_thread(move || {
        let _ = tx.send(gtk_theme(&theme, dark));
    });
    let base = rx.recv_timeout(std::time::Duration::from_secs(3)).unwrap_or_default();
    let mut c = user_css().or(Colors { accent: portal_accent(), ..Default::default() });
    // El blanco del tema puede no leerse sobre otro acento: se vuelve a elegir.
    if c.accent.is_some() && c.accent != base.accent && c.on_accent.is_none() {
        c.on_accent = Some("#ffffff".into());
    }
    c.or(base)
}

/// Avisa cuando cambian los colores: los archivos que se leen, el tema de GTK
/// y el portal. Nada se consulta cada cierto tiempo. En el hilo principal.
pub fn watch(changed: impl Fn() + 'static) {
    use std::cell::Cell;
    use std::rc::Rc;
    read_gtk();
    // Un cambio de tema toca varios archivos a la vez: se avisa una vez.
    let waiting = Rc::new(Cell::new(false));
    let changed = Rc::new(changed);
    let fire = move || {
        if waiting.replace(true) {
            return;
        }
        let (waiting, changed) = (waiting.clone(), changed.clone());
        glib::timeout_add_local_once(std::time::Duration::from_millis(200), move || {
            waiting.set(false);
            changed();
        });
    };
    let config = crate::paths::config_home();
    let files = kde_files().into_iter().chain(["gtk-4.0/gtk.css", "gtk-3.0/gtk.css"].map(|f| config.join(f))).chain(crate::theme::scheme_paths());
    // Sin su carpeta, GIO volvería a buscarla cada pocos segundos.
    for f in files.filter(|f| f.parent().is_some_and(|d| d.is_dir())) {
        if let Ok(m) = gio::File::for_path(&f).monitor_file(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE) {
            let fire = fire.clone();
            m.connect_changed(move |_, _, _, _| fire());
            // Vive lo que la app.
            std::mem::forget(m);
        }
    }
    if let Some(s) = gtk::Settings::default() {
        for prop in ["gtk-theme-name", "gtk-application-prefer-dark-theme"] {
            let fire = fire.clone();
            s.connect_notify_local(Some(prop), move |_, _| {
                read_gtk();
                fire();
            });
        }
    }
    gio::bus_get(gio::BusType::Session, gio::Cancellable::NONE, move |bus| {
        let Ok(bus) = bus else { return };
        // El filtro por espacio de nombres lo hace el propio bus.
        bus.signal_subscribe(Some(PORTAL), Some(PORTAL_IFACE), Some("SettingChanged"), Some(PORTAL_PATH), Some(APPEARANCE), gio::DBusSignalFlags::NONE, move |_, _, _, _, _, _| fire());
        std::mem::forget(bus);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kdeglobals() {
        let t = "[Colors:Selection]\nBackgroundNormal=61,174,233\nForegroundNormal=252,252,252\n[Colors:View]\nBackgroundNormal=20,22,24\nForegroundNegative=218,68,83\n[Colors:Window]\nBackgroundNormal=32,35,38\nForegroundNormal=252,252,252\nForegroundInactive=161,169,177\n[General]\nAccentColor=233,61,88\nColorScheme=BreezeDark\n";
        let (c, name) = parse_kde(t);
        assert_eq!(c.background.as_deref(), Some("#202326"));
        assert_eq!(c.accent.as_deref(), Some("#e93d58"), "el acento elegido manda sobre la selección");
        assert_eq!((c.dark(), name.as_deref()), (Some(true), Some("BreezeDark")));
        assert_eq!(kde_color("#FFeeDD"), Some("#ffeedd".into()));
        assert_eq!(kde_color("300,1,1"), None);
        assert_eq!(kde_color(""), None);
        assert_eq!(parse_kde("").0, Colors::default());
    }

    #[test]
    fn gtk_css() {
        let m = parse_gtk_css("@define-color accent_bg_color #ff0000;\n@define-color x @accent_bg_color;\n@define-color window_bg_color rgb(30, 30, 46);\n@define-color a @b;\n@define-color b @a;\n@define-color m mix(@x, #000, 0.5);\nwindow { color: red; }");
        assert_eq!(m["x"], "#ff0000");
        assert_eq!(m["window_bg_color"], "#1e1e2e");
        assert!(!m.contains_key("a") && !m.contains_key("m"), "ni círculos ni expresiones");
        let c = from_names(|n| m.get(n).cloned());
        assert_eq!((c.accent.as_deref(), c.dark()), (Some("#ff0000"), Some(true)));
    }
}
