//! Tus propias apps: lanzadores de `~/.local/share/applications` que no
//! vienen de ningún gestor de paquetes (AppImages, programas que compilas o
//! descargas a tu carpeta). Se listan, se abren y, si se sabe qué archivos
//! son suyos, se pueden eliminar. La tienda nunca los cambia por su cuenta.

use crate::desktop::DesktopApp;
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct LocalApp {
    /// Archivo .desktop (p. ej. `storyspec.desktop`).
    pub desktop_id: String,
    pub name: String,
    pub summary: String,
    pub icon: Option<String>,
    /// Programa que abre.
    pub path: String,
    /// «appimage» o «program».
    pub kind: &'static str,
    /// Tamaño del AppImage (de un programa suelto no se sabe qué más usa).
    pub size: Option<u64>,
    /// AppImage que necesita FUSE 2 para abrirse y el sistema no lo tiene.
    pub needs_fuse2: bool,
    /// Se sabe qué archivos son suyos: la tienda puede eliminarla.
    pub removable: bool,
}

fn apps_dir() -> PathBuf {
    crate::paths::data_home().join("applications")
}

/// Programa de una línea Exec: el primer argumento, saltando `env VAR=x`.
/// Solo para saber qué abre: nunca se ejecuta la línea.
pub fn exec_program(exec: &str) -> Option<String> {
    exec_words(exec).into_iter().next()
}

/// La línea Exec en palabras, sin el `env VAR=x` de delante.
pub(crate) fn exec_words(exec: &str) -> Vec<String> {
    let mut toks = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    for c in exec.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !cur.is_empty() {
                    toks.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        toks.push(cur);
    }
    let mut it = toks.into_iter().peekable();
    if it.peek().is_some_and(|t| t == "env" || t.ends_with("/env")) {
        it.next();
        while it.peek().is_some_and(|t| t.contains('=') && !t.starts_with('/')) {
            it.next();
        }
    }
    it.collect()
}

/// ¿Es una app tuya? Su programa está en tu carpeta personal (no en el
/// sistema, ni es un juego de Steam o una app de Flatpak) y existe.
pub fn classify(d: &DesktopApp, home: &Path) -> Option<LocalApp> {
    let prog = exec_program(d.exec.as_deref()?)?;
    let p = Path::new(&prog);
    if !p.is_absolute() || !p.starts_with(home) || p.starts_with(home.join(".local/share/flatpak")) || in_steam(p) || !p.is_file() {
        return None;
    }
    let appimage = prog.to_ascii_lowercase().ends_with(".appimage");
    Some(LocalApp {
        desktop_id: d.id.clone(),
        name: d.name.clone(),
        summary: d.comment.clone(),
        icon: d.icon.as_deref().and_then(icon_file),
        size: if appimage { std::fs::metadata(p).ok().map(|m| m.len()) } else { None },
        kind: if appimage { "appimage" } else { "program" },
        needs_fuse2: appimage && crate::appimage::fuse2_missing(p),
        removable: appimage || owned(p, home, &data_names(&[], std::slice::from_ref(&d.id), &d.name)).is_some(),
        path: prog,
    })
}

/// Lo que está en una biblioteca de Steam lo lleva Steam (ver `pcgames`).
fn in_steam(p: &Path) -> bool {
    p.to_string_lossy().contains("/steamapps/common/")
}

/// Carpetas donde cada programa tiene la suya: lo que cuelga de ellas es de
/// un solo programa.
const PROGRAM_DIRS: &[&str] = &[".local/opt", "opt", "Applications", "Aplicaciones", "Programas", "Documentos/Programas"];

/// Lo que es de un programa suelto: su carpeta, o su archivo con la carpeta
/// que abre si es un guion. None si no está claro: entonces no se ofrece
/// eliminarlo.
#[derive(Debug, PartialEq)]
struct Owned {
    /// El programa entero está aquí dentro.
    home: Option<PathBuf>,
    /// Carpetas a las que lleva el guion; puede haber datos tuyos en ellas.
    behind: Vec<PathBuf>,
}

fn own_folder(p: &Path, home: &Path, names: &[(String, bool)]) -> Option<PathBuf> {
    let tops: Vec<PathBuf> = PROGRAM_DIRS.iter().map(|d| home.join(d)).collect();
    let shared = |d: &Path| tops.iter().any(|t| t.starts_with(d)) || home.starts_with(d);
    p.ancestors()
        .skip(1)
        .take_while(|d| !shared(d))
        .find(|d| {
            let n = d.file_name().and_then(|n| n.to_str()).unwrap_or("");
            // En ~/.local/share y compañía solo vale la carpeta con su nombre.
            d.parent().is_some_and(|up| tops.iter().any(|t| t == up) || ((up == home.join(".local/share") || up == home.join(".local/lib")) && names.iter().any(|(x, _)| x.eq_ignore_ascii_case(n))))
        })
        .map(Path::to_path_buf)
}

fn owned(p: &Path, home: &Path, names: &[(String, bool)]) -> Option<Owned> {
    if let Some(d) = own_folder(p, home, names) {
        return Some(Owned { home: Some(d), behind: vec![] });
    }
    // Un archivo suelto solo donde se dejan los programas sueltos.
    let dir = p.parent()?;
    if ![".local/bin", "bin"].iter().chain(PROGRAM_DIRS).any(|d| dir == home.join(d)) {
        return None;
    }
    let mut behind: Vec<PathBuf> = vec![];
    if std::fs::metadata(p).ok()?.len() < 64 * 1024 {
        let text = std::fs::read(p).ok().and_then(|b| String::from_utf8(b).ok()).filter(|t| t.starts_with("#!")).unwrap_or_default();
        let start = format!("{}/", home.display());
        for line in text.lines().filter(|l| !l.trim_start().starts_with('#')) {
            let line = line.replace("$HOME/", &start).replace("${HOME}/", &start);
            for part in line.split(['"', '\'', '=', ';']).flat_map(|x| if x.starts_with(&start) { vec![x] } else { x.split_whitespace().collect() }) {
                let f = Path::new(part);
                if f.starts_with(home) && f.exists() && !part.contains("/../") {
                    // La propia carpeta («ROOT=…/emojify») o algo de dentro.
                    if let Some(d) = own_folder(&f.join("x"), home, names).filter(|d| !behind.contains(d)) {
                        behind.push(d);
                    }
                }
            }
        }
    }
    Some(Owned { home: None, behind })
}

/// Icono: del tema (sistema o usuario) o un archivo de imagen por ruta.
fn icon_file(icon: &str) -> Option<String> {
    if icon.starts_with('/') {
        let p = Path::new(icon);
        let img = p.extension().and_then(|e| e.to_str()).is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "png" | "svg" | "jpg" | "jpeg" | "webp" | "xpm"));
        return (img && p.is_file()).then(|| icon.to_string());
    }
    crate::desktop::icon_path(icon)
}

/// Tus apps, por nombre.
pub fn scan() -> Vec<LocalApp> {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    if !home.is_absolute() || home == Path::new("/") {
        return vec![];
    }
    let Ok(rd) = std::fs::read_dir(apps_dir()) else { return vec![] };
    let mut v: Vec<LocalApp> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "desktop"))
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(crate::launch::valid_desktop_id))
        .filter_map(|p| crate::desktop::read(&p))
        .filter(|d| !crate::itch::is_launcher(&d.id))
        .filter_map(|d| classify(&d, &home))
        .collect();
    v.sort_by_key(|a| a.name.to_lowercase());
    v
}

/// Lanzador de una de tus apps (solo si sigue en la lista).
pub fn target(desktop_id: &str) -> Option<crate::launch::Target> {
    scan().into_iter().find(|a| a.desktop_id == desktop_id).map(|a| crate::launch::Target::Desktop(apps_dir().join(a.desktop_id)))
}

/// Programa de una de tus apps, para enseñarlo en su carpeta.
pub fn program(desktop_id: &str) -> Option<PathBuf> {
    scan().into_iter().find(|a| a.desktop_id == desktop_id).map(|a| PathBuf::from(a.path))
}

// ---------- Eliminar un AppImage con lo suyo ----------

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct RemovalItem {
    pub path: String,
    /// «program», «folder», «launcher», «icon», o para los datos: «config»,
    /// «cache», «state» o «data».
    pub kind: &'static str,
    pub size: u64,
    /// Va siempre con la app (no se puede desmarcar).
    pub required: bool,
    /// Marcado de entrada.
    pub checked: bool,
    pub note: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
pub struct RemovalPlan {
    pub name: String,
    pub items: Vec<RemovalItem>,
    /// La app está abierta: hay que cerrarla antes.
    pub running: bool,
}

#[derive(Serialize, Clone, Debug)]
pub struct RemovalReport {
    pub trashed: usize,
    pub freed: u64,
    pub failed: Vec<String>,
}

/// Claves del grupo [Desktop Entry], sin filtrar (también lanzadores ocultos).
pub(crate) fn entry_keys(path: &Path) -> std::collections::HashMap<String, String> {
    let mut m = std::collections::HashMap::new();
    if std::fs::metadata(path).map(|m| m.len() > 256 * 1024).unwrap_or(true) {
        return m;
    }
    let Ok(text) = std::fs::read_to_string(path) else { return m };
    let mut in_entry = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
        } else if in_entry {
            if let Some((k, v)) = line.split_once('=') {
                m.entry(k.trim().to_string()).or_insert_with(|| v.trim().to_string());
            }
        }
    }
    m
}

fn desktop_files(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "desktop")).collect())
        .unwrap_or_default()
}

/// Tamaño de un archivo o carpeta (sin seguir enlaces).
pub(crate) fn size_of(p: &Path) -> u64 {
    let Ok(m) = std::fs::symlink_metadata(p) else { return 0 };
    if !m.is_dir() {
        return m.len();
    }
    let (mut total, mut stack, mut n) = (0, vec![p.to_path_buf()], 0);
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            n += 1;
            if n > 200_000 {
                return total;
            }
            if let Ok(m) = e.path().symlink_metadata() {
                if m.is_dir() {
                    stack.push(e.path());
                } else {
                    total += m.len();
                }
            }
        }
    }
    total
}

/// Nombres con los que una app guarda sus datos: (nombre, fiable). Los que
/// salen de la clase de ventana o del id son fiables; los del nombre visible,
/// no tanto (otro programa puede llamarse igual).
pub(crate) fn data_names(keys: &[std::collections::HashMap<String, String>], desktop_ids: &[String], display: &str) -> Vec<(String, bool)> {
    let mut v: Vec<(String, bool)> = Vec::new();
    let mut add = |n: &str, strong: bool| {
        let n = n.trim();
        if n.len() >= 3 && !n.contains('/') && !n.starts_with('.') && !v.iter().any(|(x, _)| x.eq_ignore_ascii_case(n)) {
            v.push((n.to_string(), strong));
        }
    };
    for k in keys {
        for key in ["StartupWMClass", "X-AppImage-Old-Name"] {
            if let Some(x) = k.get(key) {
                add(x, true);
            }
        }
    }
    for id in desktop_ids {
        let stem = id.trim_end_matches(".desktop");
        if !stem.starts_with("appimagekit_") {
            add(stem, true);
        }
    }
    // «CurseForge (1.321.1)» → CurseForge.
    let base = display.split(" (").next().unwrap_or(display).trim();
    add(base, false);
    add(&base.to_lowercase().replace(' ', "-"), false);
    add(&base.replace(' ', ""), false);
    v
}

/// Carpetas que nunca son de una sola app.
pub(crate) const SHARED_DIRS: &[&str] = &[
    "applications", "icons", "trash", "flatpak", "autostart", "systemd", "fontconfig", "fonts", "gtk-2.0", "gtk-3.0", "gtk-4.0", "dconf",
    "mime", "menus", "themes", "pulse", "pipewire", "wireplumber", "environment.d", "user-places.xbel", "recently-used.xbel", "kde",
    "kde.org", "kdeconnect", "plasma", "kwin", "konsole", "dolphin", "baloo", "keyrings", "gnupg", "nvim", "vim", "fish", "bash", "zsh",
    "git", "electron", "chromium", "mozilla", "google-chrome", "desktop-directories", "sounds", "color-schemes", "aurorae", "linux-store",
    "appimagelauncher", "appimagekit", "containers", "docker", "steam", "lutris", "wine", "proton", "nix", "go", "cargo", "npm", "pip",
];

/// ¿Hay un programa instalado con ese nombre? (entonces la carpeta puede ser suya).
fn is_command(name: &str, home: &Path) -> bool {
    let n = name.to_lowercase();
    [PathBuf::from("/usr/bin"), PathBuf::from("/usr/local/bin"), home.join(".local/bin"), home.join("bin")].iter().any(|d| d.join(&n).is_file())
}

/// Procesos tuyos que ejecutan ese archivo.
fn is_running(prog: &Path, folders: &[PathBuf]) -> bool {
    std::fs::read_dir("/proc").into_iter().flatten().flatten().any(|e| {
        e.file_name().to_str().is_some_and(|s| s.bytes().all(|b| b.is_ascii_digit())) && std::fs::read_link(e.path().join("exe")).is_ok_and(|x| x == prog || folders.iter().any(|d| x.starts_with(d)))
    })
}

/// Restos de un AppImage que ya no está (lo borraste o lo moviste a mano):
/// su lanzador sigue en tu carpeta, pero el programa al que apunta no existe.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Orphan {
    pub desktop_id: String,
    pub name: String,
    /// Programa que falta.
    pub missing: String,
    /// Está en la papelera: se puede recuperar.
    pub trashed: bool,
    /// La misma app, que sí tienes, con otro lanzador.
    pub other: Option<String>,
}

/// ¿Es que falta el disco y no el archivo? Un enlace que no lleva a ningún
/// sitio por el camino (`~/Descargas` → otro disco sin montar).
fn unreachable(p: &Path) -> bool {
    p.ancestors().skip(1).any(|a| a.symlink_metadata().is_ok() && a.metadata().is_err())
}

/// Nombre sin la versión: «ZCode (3.16.2)» y «ZCode» son la misma.
fn plain(name: &str) -> String {
    name.split(" (").next().unwrap_or(name).trim().to_lowercase()
}

pub fn orphans() -> Vec<Orphan> {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    if !home.is_absolute() || home == Path::new("/") {
        return vec![];
    }
    let mut v: Vec<Orphan> = desktop_files(&apps_dir())
        .into_iter()
        .filter_map(|f| {
            let id = f.file_name()?.to_str()?.to_string();
            if !crate::launch::valid_desktop_id(&id) {
                return None;
            }
            let k = entry_keys(&f);
            let prog = exec_program(k.get("Exec")?)?;
            let p = Path::new(&prog);
            // Discord deja uno oculto por cada juego que habla con él, con la
            // carpeta temporal de esa vez: no es una app ni un resto.
            if prog.starts_with("/tmp/.mount_") && k.get("NoDisplay").is_some_and(|v| v == "true") {
                return None;
            }
            // Solo lo que es claramente de un AppImage: por su nombre, por las
            // marcas que dejan los instaladores, o por montarse en /tmp/.mount_*.
            let appimage = prog.to_ascii_lowercase().ends_with(".appimage")
                || k.keys().any(|key| key.starts_with("X-AppImage") || key == "X-LinuxStore-AppImage")
                || prog.starts_with("/tmp/.mount_");
            let gone = p.is_absolute() && (p.starts_with(&home) || prog.starts_with("/tmp/.mount_")) && p.symlink_metadata().is_err() && !unreachable(p);
            let trashed = appimage && gone && crate::trash::find(p).is_some();
            (appimage && gone).then(|| Orphan { name: k.get("Name").cloned().unwrap_or_else(|| id.clone()), desktop_id: id, trashed, missing: prog, other: None })
        })
        .collect();
    if !v.is_empty() {
        let mut have: Vec<String> = scan().into_iter().map(|a| a.name).collect();
        for dir in ["/usr/share/applications", "/var/lib/flatpak/exports/share/applications"] {
            have.extend(desktop_files(Path::new(dir)).iter().filter_map(|f| entry_keys(f).remove("Name")));
        }
        for o in &mut v {
            o.other = have.iter().find(|n| plain(n) == plain(&o.name)).cloned();
        }
    }
    v.sort_by_key(|o| o.name.to_lowercase());
    v
}

/// Saca de la papelera el programa de un lanzador que se quedó sin él.
/// Devuelve dónde queda.
pub fn restore(desktop_id: &str) -> Result<String, String> {
    let o = orphans().into_iter().find(|o| o.desktop_id == desktop_id).ok_or_else(|| tr!("Esa app ya no está en tu carpeta de lanzadores."))?;
    crate::trash::restore(Path::new(&o.missing))?;
    Ok(o.missing)
}

/// Qué se borraría al eliminar una de tus AppImages: el archivo, sus
/// lanzadores (menú y arranque automático), sus iconos y sus datos.
pub fn removal_plan(desktop_id: &str) -> Result<RemovalPlan, String> {
    let home = std::env::var_os("HOME").map(PathBuf::from).filter(|h| h.is_absolute() && h != Path::new("/")).ok_or_else(|| tr!("No se encuentra tu carpeta personal."))?;
    let all = scan();
    // Una app que está, o los restos de una cuyo AppImage ya no existe.
    let (prog, app_name, exists, program) = if let Some(app) = all.iter().find(|a| a.desktop_id == desktop_id) {
        if !app.removable {
            return Err(tr!("No se sabe qué archivos son de {a}: elimínala desde su carpeta.", a = app.name));
        }
        (PathBuf::from(&app.path), app.name.clone(), true, app.kind != "appimage")
    } else if let Some(o) = orphans().into_iter().find(|o| o.desktop_id == desktop_id) {
        (PathBuf::from(&o.missing), o.name, false, false)
    } else {
        return Err(tr!("Esa app ya no está en tu carpeta de lanzadores."));
    };
    let mut items: Vec<RemovalItem> = Vec::new();
    // Solo dentro de tu carpeta personal o de tus carpetas XDG (que pueden
    // estar fuera de ella), y nunca una de esas carpetas entera.
    let roots: Vec<PathBuf> = [home.clone(), crate::paths::config_home(), crate::paths::data_home(), crate::paths::cache_home(), crate::paths::state_home()]
        .into_iter()
        .filter(|r| r.is_absolute() && r.components().count() > 2)
        .collect();
    let push = |items: &mut Vec<RemovalItem>, p: &Path, kind: &'static str, required: bool, checked: bool, note: Option<String>| {
        if roots.iter().any(|r| p.starts_with(r) && p != r) && !items.iter().any(|i| Path::new(&i.path) == p) {
            items.push(RemovalItem { path: p.to_string_lossy().into_owned(), kind, size: size_of(p), required, checked, note });
        }
    };
    if exists {
        push(&mut items, &prog, "program", true, true, None);
    }

    // Lanzadores que abren este archivo: menú y arranque automático.
    let autostart = crate::paths::config_home().join("autostart");
    let mut ours: Vec<PathBuf> = Vec::new();
    let mut keys = Vec::new();
    let mut others_icons = std::collections::HashSet::new();
    let mut scan_dirs = vec![apps_dir(), autostart.clone(), PathBuf::from("/usr/share/applications"), PathBuf::from("/var/lib/flatpak/exports/share/applications")];
    scan_dirs.push(crate::paths::data_home().join("flatpak/exports/share/applications"));
    for (i, dir) in scan_dirs.iter().enumerate() {
        for f in desktop_files(dir) {
            let k = entry_keys(&f);
            let runs = |key: &str| k.get(key).and_then(|e| if key == "Exec" { exec_program(e) } else { Some(e.clone()) }).is_some_and(|x| Path::new(&x) == prog);
            if i < 2 && (runs("Exec") || runs("TryExec")) {
                ours.push(f);
                keys.push(k);
            } else if let Some(icon) = k.get("Icon") {
                others_icons.insert(icon.clone());
            }
        }
    }
    for f in &ours {
        push(&mut items, f, "launcher", true, true, None);
    }

    // Su carpeta propia (~/Programas/Onyx/Onyx.AppImage), si se llama como la app.
    let ids: Vec<String> = ours.iter().filter_map(|p| p.file_name()?.to_str().map(String::from)).collect();
    let names = data_names(&keys, &ids, &app_name);
    let folder = prog.parent().filter(|d| {
        let n = d.file_name().and_then(|n| n.to_str()).unwrap_or("");
        *d != home && d.parent() != Some(Path::new("/")) && d.is_dir() && names.iter().any(|(x, _)| x.eq_ignore_ascii_case(n))
    });
    if let Some(d) = folder {
        let extra = std::fs::read_dir(d).map(|rd| rd.count().saturating_sub(usize::from(exists))).unwrap_or(0);
        let note = (extra > 0).then(|| if extra == 1 { tr!("Con 1 elemento más") } else { tr!("Con {n} elementos más", n = extra) });
        push(&mut items, d, "folder", false, true, note);
    }
    // De un programa suelto, su carpeta entera (es el programa) o las que abre.
    let own = program.then(|| owned(&prog, &home, &names)).flatten().unwrap_or(Owned { home: None, behind: vec![] });
    if let Some(d) = &own.home {
        items.retain(|i| Path::new(&i.path) != d);
        push(&mut items, d, "folder", true, true, None);
    }
    for d in &own.behind {
        push(&mut items, d, "folder", false, true, Some(tr!("Puede contener lo que creaste con la app")));
    }
    let own_dirs: Vec<PathBuf> = own.home.iter().chain(&own.behind).cloned().collect();

    // Iconos que no usa ningún otro lanzador. Solo en hicolor, donde los
    // dejan las apps: los temas de iconos (Papirus…) no se tocan.
    let icon_root = crate::paths::data_home().join("icons/hicolor");
    for icon in keys.iter().filter_map(|k| k.get("Icon")).filter(|i| !others_icons.contains(*i)) {
        if icon.starts_with('/') {
            let p = Path::new(icon);
            if p.is_file() && !folder.is_some_and(|d| p.starts_with(d)) && !own_dirs.iter().any(|d| p.starts_with(d)) {
                push(&mut items, p, "icon", true, true, None);
            }
            continue;
        }
        let mut stack = vec![(icon_root.clone(), 0)];
        while let Some((d, depth)) = stack.pop() {
            for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                let p = e.path();
                let Ok(m) = p.symlink_metadata() else { continue };
                if m.is_dir() && depth < 4 {
                    stack.push((p, depth + 1));
                } else if m.is_file() && p.file_stem().is_some_and(|s| s == icon.as_str()) && p.extension().is_some_and(|e| e == "png" || e == "svg" || e == "xpm") {
                    push(&mut items, &p, "icon", true, true, None);
                }
            }
        }
    }

    // Datos y ajustes: carpetas de ~/.config, ~/.local/share, ~/.cache y
    // ~/.local/state que se llaman como la app.
    let other_names: Vec<String> = all
        .iter()
        .filter(|a| a.desktop_id != desktop_id && Path::new(&a.path) != prog)
        .flat_map(|a| {
            let k = entry_keys(&apps_dir().join(&a.desktop_id));
            data_names(&[k], std::slice::from_ref(&a.desktop_id), &a.name).into_iter().map(|(n, _)| n.to_lowercase())
        })
        .collect();
    let data_home = crate::paths::data_home();
    for (area, base) in [("config", crate::paths::config_home()), ("cache", crate::paths::cache_home()), ("state", crate::paths::state_home()), ("data", data_home.clone())] {
        // En ~/.local/share muchas apps guardan lo que creas (notas, proyectos):
        // se propone, pero sin marcar.
        let yours = base == data_home;
        for e in std::fs::read_dir(&base).into_iter().flatten().flatten() {
            let fname = e.file_name().to_string_lossy().into_owned();
            let Some((_, strong)) = names.iter().find(|(n, _)| n.eq_ignore_ascii_case(&fname)) else { continue };
            if SHARED_DIRS.contains(&fname.to_lowercase().as_str()) {
                continue;
            }
            let shared = other_names.contains(&fname.to_lowercase()) || is_command(&fname, &home);
            let note = if shared {
                Some(tr!("Otro programa se llama igual: puede ser suyo"))
            } else if !strong {
                Some(tr!("Coincide solo por el nombre"))
            } else if yours {
                Some(tr!("Puede contener lo que creaste con la app"))
            } else {
                None
            };
            push(&mut items, &e.path(), area, false, *strong && !shared && !yours, note);
        }
    }
    Ok(RemovalPlan { name: app_name, items, running: exists && is_running(&prog, &own_dirs) })
}

/// Elimina (a la papelera) lo obligatorio y lo que se haya marcado del plan.
/// Las rutas que llegan se comparan con un plan recién calculado: no se
/// borra nada que no esté en él.
pub fn remove(desktop_id: &str, selected: &[String]) -> Result<RemovalReport, String> {
    let plan = removal_plan(desktop_id)?;
    if plan.running {
        return Err(tr!("{a} está abierta: ciérrala y vuelve a intentarlo.", a = plan.name));
    }
    Ok(throw(plan.items.iter().filter(|i| i.required || selected.contains(&i.path)).collect(), crate::trash::trash))
}

fn throw(mut chosen: Vec<&RemovalItem>, trash: impl Fn(&Path) -> Result<(), String>) -> RemovalReport {
    // El programa, lo primero: sin él fuera no se toca su lanzador, o la app
    // desaparecería de la lista con el archivo todavía ahí.
    let first = |i: &RemovalItem| matches!(i.kind, "folder" | "program");
    chosen.sort_by_key(|i| !first(i));
    let folders: Vec<&Path> = chosen.iter().filter(|i| i.kind == "folder").map(|i| Path::new(&i.path)).collect();
    let mut rep = RemovalReport { trashed: 0, freed: 0, failed: vec![] };
    for it in &chosen {
        let p = Path::new(&it.path);
        // Lo que está dentro de una carpeta que se va ya va con ella.
        if it.kind != "folder" && folders.iter().any(|d| p.starts_with(d)) {
            continue;
        }
        match trash(p) {
            Ok(()) => {
                rep.trashed += 1;
                rep.freed += it.size;
            }
            Err(e) => {
                rep.failed.push(e);
                if first(it) {
                    break;
                }
            }
        }
    }
    rep
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programa_de_exec() {
        assert_eq!(exec_program("\"/home/a/Programas/Storyspec/storyspec\" %f").as_deref(), Some("/home/a/Programas/Storyspec/storyspec"));
        assert_eq!(exec_program("env APPIMAGELAUNCHER_DISABLE=1 \"/home/a/Onyx.AppImage\" %U").as_deref(), Some("/home/a/Onyx.AppImage"));
        assert_eq!(exec_program("/home/a/ZCode.AppImage --no-sandbox %U").as_deref(), Some("/home/a/ZCode.AppImage"));
        assert_eq!(exec_program("steam steam://rungameid/1").as_deref(), Some("steam"));
        assert_eq!(exec_program(""), None);
    }

    #[test]
    fn solo_las_de_tu_carpeta() {
        let dir = std::env::temp_dir().join(format!("ls-local-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Apps")).unwrap();
        std::fs::write(dir.join("Apps/Tool.AppImage"), b"1234").unwrap();
        let d = |exec: &str| DesktopApp { id: "x.desktop".into(), name: "X".into(), comment: String::new(), icon: None, exec: Some(exec.into()) };
        let a = classify(&d(&format!("{}/Apps/Tool.AppImage %U", dir.display())), &dir).unwrap();
        assert_eq!((a.kind, a.size), ("appimage", Some(4)));
        assert!(classify(&d("steam steam://rungameid/1"), &dir).is_none(), "juegos de Steam");
        assert!(classify(&d("/usr/bin/gimp %U"), &dir).is_none(), "del sistema");
        assert!(classify(&d(&format!("{}/Apps/no-existe", dir.display())), &dir).is_none(), "ya no está");
        assert!(classify(&d("/tmp/.mount_x/AppRun"), &dir).is_none(), "fuera de tu carpeta");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn que_es_de_un_programa_suelto() {
        let h = std::env::temp_dir().join(format!("ls-own-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&h);
        let put = |p: &str, t: &str| {
            let f = h.join(p);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(&f, t).unwrap();
            f
        };
        let n = |id: &str, name: &str| data_names(&[], &[format!("{id}.desktop")], name);
        // Con su carpeta, por hondo que esté el programa.
        let ue = put(".local/opt/unreal-engine-5.2/Engine/Binaries/Linux/UnrealEditor", "x");
        assert_eq!(owned(&ue, &h, &n("unreal-engine-5.2", "Unreal Engine 5.2")).unwrap().home, Some(h.join(".local/opt/unreal-engine-5.2")));
        // Guiones: la carpeta que abren, no lo demás que nombran.
        put(".local/share/atelier/Atelier.AppImage", "x");
        put(".local/share/otra/cosa", "x");
        let s = put(".local/bin/atelier", &format!("#!/bin/sh\n# {0}/.local/share/otra/cosa\nexec \"{0}/.local/share/atelier/Atelier.AppImage\" \"$@\" {0}/.local/share/otra/cosa\n", h.display()));
        assert_eq!(owned(&s, &h, &n("atelier", "Atelier")), Some(Owned { home: None, behind: vec![h.join(".local/share/atelier")] }));
        put(".local/share/emojify/app/x", "x");
        let s = put(".local/bin/emojify", "#!/bin/sh\nROOT=\"$HOME/.local/share/emojify\"\n");
        assert_eq!(owned(&s, &h, &n("emojify", "Emojify")).unwrap().behind, [h.join(".local/share/emojify")]);
        let s = put(".local/bin/crt-fish", &format!("#!/bin/bash\nexec {}/.local/opt/crt/cool-retro-term \"$@\"\n", h.display()));
        put(".local/opt/crt/cool-retro-term", "x");
        assert_eq!(owned(&s, &h, &n("cool-retro-term", "Terminal CRT")).unwrap().behind, [h.join(".local/opt/crt")]);
        // Un binario suelto es solo él; en una carpeta cualquiera no se ofrece.
        assert_eq!(owned(&put(".local/bin/waypoint", "ELF"), &h, &n("waypoint", "Waypoint")), Some(Owned { home: None, behind: vec![] }));
        assert_eq!(owned(&put("Proyectos/app/target/release/app", "x"), &h, &n("app", "App")), None);
        assert_eq!(owned(&put("Unity/Hub/Editor/6000/Editor/unity", "x"), &h, &n("unity", "Unity")), None);
        // Lo de Steam no sale aquí.
        let b = put(".local/share/Steam/steamapps/common/Blender/blender", "x");
        let d = DesktopApp { id: "Blender.desktop".into(), name: "Blender".into(), comment: String::new(), icon: None, exec: Some(b.display().to_string()) };
        assert!(classify(&d, &h).is_none());
        std::fs::remove_dir_all(h).unwrap();
    }

    /// Con el AppImage en otro disco no hay papelera: su lanzador se queda.
    #[test]
    fn sin_quitar_el_programa_no_se_toca_lo_demas() {
        let i = |path: &str, kind: &'static str| RemovalItem { path: path.into(), kind, size: 1, required: true, checked: true, note: None };
        let all = [i("/a/x.desktop", "launcher"), i("/a/x.AppImage", "program"), i("/a/x.png", "icon")];
        let r = throw(all.iter().collect(), |p| if p.ends_with("x.AppImage") { Err("otro disco".into()) } else { Ok(()) });
        assert_eq!((r.trashed, r.failed.len()), (0, 1));
        let r = throw(all.iter().collect(), |p| if p.ends_with("x.png") { Err("icono".into()) } else { Ok(()) });
        assert_eq!((r.trashed, r.failed.len()), (2, 1));
    }

    #[test]
    fn nombres_de_datos() {
        let mut k = std::collections::HashMap::new();
        k.insert("StartupWMClass".to_string(), "veylo".to_string());
        let n = data_names(&[k], &["netflix.desktop".into(), "appimagekit_1f0b-ZCode.desktop".into()], "Netflix (1.2)");
        assert_eq!(n, vec![("veylo".into(), true), ("netflix".into(), true)]);
        let n = data_names(&[], &[], "Heroic Games Launcher");
        assert_eq!(n.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["Heroic Games Launcher", "heroic-games-launcher", "HeroicGamesLauncher"]);
        assert!(n.iter().all(|x| !x.1));
    }

    #[test]
    #[ignore]
    fn restos_reales() {
        for o in orphans() {
            println!("RESTO {} -> falta {}", o.name, o.missing);
            for i in removal_plan(&o.desktop_id).unwrap().items {
                println!("  [{}] {:8} {}", if i.checked { "x" } else { " " }, i.kind, i.path);
            }
        }
    }

    #[test]
    #[ignore]
    fn plan_real() {
        for a in scan().into_iter().filter(|a| a.removable) {
            let p = removal_plan(&a.desktop_id).unwrap();
            println!("== {} (abierta: {})", p.name, p.running);
            for i in p.items {
                println!("  [{}] {:8} {:>12} {} {}", if i.checked { "x" } else { " " }, i.kind, i.size, i.path, i.note.unwrap_or_default());
            }
        }
    }
}
