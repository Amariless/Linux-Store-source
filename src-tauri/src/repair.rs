//! Reparar una app (volver a poner los archivos del programa) y restablecer
//! sus datos. Son cosas distintas: reparar nunca toca lo tuyo; restablecer
//! aparta tus datos en una copia que se puede devolver a su sitio. Aquí no se
//! borra nada: se mueve a la papelera o a la copia.

use crate::local::{data_names, entry_keys, size_of, RemovalItem, SHARED_DIRS};
use crate::paths;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

// ------------------------------------------------- Programas en tu carpeta

/// Apps cuyo paquete es solo un lanzador: el programa de verdad se descarga en
/// tu carpeta personal, y reinstalar el paquete no lo arregla.
struct HomeProgram {
    ids: &'static [(&'static str, &'static str)],
    /// Carpetas donde puede estar, dentro de tu carpeta personal.
    roots: &'static [&'static str],
    flatpak_root: &'static str,
    /// Tiene que estar esto dentro: si no, no es lo que creemos.
    proof: &'static [&'static str],
    /// Piezas del programa, que su lanzador vuelve a descargar. Lo que no está
    /// en esta lista no se toca, aunque no se sepa qué es.
    parts: &'static [&'static str],
    processes: &'static [&'static str],
}

const HOME_PROGRAMS: &[HomeProgram] = &[HomeProgram {
    ids: &[("pacman", "steam"), ("apt", "steam-launcher"), ("apt", "steam-installer"), ("apt", "steam"), ("dnf", "steam"), ("zypper", "steam"), ("flatpak", "com.valvesoftware.Steam")],
    roots: &[".local/share/Steam", ".steam/debian-installation", ".steam/steam"],
    flatpak_root: ".var/app/com.valvesoftware.Steam/.local/share/Steam",
    proof: &["steam.sh", "steamapps", "ubuntu12_32", "userdata"],
    // Fuera: steamapps (juegos y partidas), userdata, config (sesión,
    // bibliotecas en otros discos), compatibilitytools.d (Proton propio),
    // logs, skins y local.vdf.
    parts: &[
        "steam.sh", "steam_msg.sh", "steam", "bootstrap.tar.xz", "package", "bin", "ubuntu12_32", "ubuntu12_64", "steamrt32", "steamrt64", "steamrtarm64",
        "linux32", "linux64", "linuxarm64", "steamui", "clientui", "tenfoot", "resource", "public", "graphics", "friends", "servers", "legacycompat",
        "controller_base", "appcache", "GameOverlayRenderer64.dll", "steamclient.dll", "steamclient64.dll",
    ],
    processes: &["steam", "steamwebhelper"],
}];

fn home() -> Result<PathBuf, String> {
    std::env::var_os("HOME").map(PathBuf::from).filter(|h| h.is_absolute() && h != Path::new("/")).ok_or_else(|| tr!("No se encuentra tu carpeta personal."))
}

fn home_program(source: &str, id: &str) -> Option<&'static HomeProgram> {
    HOME_PROGRAMS.iter().find(|p| p.ids.contains(&(source, id)))
}

impl HomeProgram {
    /// Su carpeta de verdad (siguiendo enlaces), siempre dentro de la tuya.
    fn root(&self, source: &str, home: &Path) -> Option<PathBuf> {
        let base = home.canonicalize().ok()?;
        let rel: &[&str] = if crate::model::is_flatpak(source) { std::slice::from_ref(&self.flatpak_root) } else { self.roots };
        rel.iter().filter_map(|r| home.join(r).canonicalize().ok()).find(|d| d.starts_with(&base) && *d != base && d.is_dir() && self.proof.iter().any(|p| d.join(p).exists()))
    }

    fn items(&self, root: &Path) -> Vec<RemovalItem> {
        self.parts
            .iter()
            .map(|p| root.join(p))
            .filter(|p| p.symlink_metadata().is_ok())
            .map(|p| RemovalItem { size: size_of(&p), path: p.to_string_lossy().into_owned(), kind: "program", required: true, checked: true, note: None })
            .collect()
    }
}

#[derive(Serialize, Clone, Debug)]
pub struct HomeParts {
    pub dir: String,
    pub size: u64,
    pub items: Vec<RemovalItem>,
}

/// Parte del programa que vive en tu carpeta personal, si es de ese tipo.
pub fn home_parts(source: &str, id: &str) -> Option<HomeParts> {
    let p = home_program(source, id)?;
    let root = p.root(source, &home().ok()?)?;
    let items = p.items(&root);
    (!items.is_empty()).then(|| HomeParts { dir: root.to_string_lossy().into_owned(), size: items.iter().map(|i| i.size).sum(), items })
}

/// ¿Está abierta? Solo se sabe de las que tienen nombre de proceso conocido y
/// de las de Flatpak.
pub fn is_running(source: &str, id: &str) -> bool {
    if home_program(source, id).is_some_and(|p| running(p.processes)) {
        return true;
    }
    if crate::model::is_flatpak(source) {
        if let Some(bin) = crate::exec::system_bin("flatpak") {
            let spec = crate::exec::CommandSpec::new(bin, &["ps", "--columns=application"]);
            return crate::exec::run_capture(&spec).is_ok_and(|(_, out, _)| out.lines().any(|l| l.trim() == id));
        }
        return false;
    }
    running(&[id])
}

/// Procesos de tu usuario con alguno de esos nombres.
fn running(names: &[&str]) -> bool {
    use std::os::unix::fs::MetadataExt;
    let me = unsafe { libc::getuid() };
    std::fs::read_dir("/proc").into_iter().flatten().flatten().any(|e| {
        e.file_name().to_str().is_some_and(|s| s.bytes().all(|b| b.is_ascii_digit()))
            && e.metadata().is_ok_and(|m| m.uid() == me)
            && std::fs::read_to_string(e.path().join("comm")).is_ok_and(|c| names.contains(&c.trim()))
    })
}

/// Manda a la papelera las piezas del programa que están en tu carpeta.
pub fn clear_home_parts(source: &str, id: &str) -> Result<(), String> {
    let Some(parts) = home_parts(source, id) else { return Ok(()) };
    for i in &parts.items {
        crate::trash::trash(Path::new(&i.path))?;
    }
    Ok(())
}

// ------------------------------------------------------- Restablecer datos

/// Carpetas con nombre propio que no se deducen del paquete.
const KNOWN_DATA: &[(&str, &[&str])] = &[
    ("firefox", &[".mozilla/firefox", ".config/mozilla/firefox", ".cache/mozilla/firefox"]),
    ("thunderbird", &[".thunderbird", ".cache/thunderbird"]),
    ("code", &[".config/Code", ".vscode"]),
    ("chromium", &[".config/chromium", ".cache/chromium"]),
    ("google-chrome-stable", &[".config/google-chrome", ".cache/google-chrome"]),
    ("google-chrome", &[".config/google-chrome", ".cache/google-chrome"]),
];

#[derive(Serialize, Clone, Debug)]
pub struct ResetPlan {
    pub items: Vec<RemovalItem>,
    pub running: bool,
    /// Por qué no se ofrece (p. ej. Steam guarda ahí los juegos).
    pub blocked: Option<String>,
    pub backups: Vec<Backup>,
}

/// Copia de los datos de una app, hecha al restablecerla.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Backup {
    /// Nombre de su carpeta: la fecha, «20261220-031500».
    pub id: String,
    pub size: u64,
    /// Rutas originales, en el orden de las carpetas «0», «1»…
    pub paths: Vec<String>,
}

fn backups_dir(source: &str, id: &str) -> PathBuf {
    // El id forma parte de una ruta: solo su nombre, nunca una subcarpeta.
    let id: String = id.chars().map(|c| if c == '/' { '_' } else { c }).collect();
    paths::data_home().join("linux-store/copias").join(format!("{source}-{id}"))
}

/// `desktop`: el lanzador de la app, de donde salen los nombres de sus carpetas.
pub fn reset_plan(source: &str, id: &str, name: &str, desktop: Option<&Path>) -> Result<ResetPlan, String> {
    let home = home()?;
    let backups = backups(source, id);
    if home_program(source, id).is_some() {
        let blocked = Some(tr!("{name} guarda ahí también los juegos y las partidas: desde aquí no se restablece. Con «Reparar» se vuelve a instalar el programa sin tocarlos.", name = name));
        return Ok(ResetPlan { items: vec![], running: false, blocked, backups });
    }
    let items = if crate::model::is_flatpak(source) { vec![home.join(".var/app").join(id)].into_iter().filter(|p| p.is_dir()).map(|p| item(&p, "data", None)).collect() } else { native_data(&home, id, name, desktop) };
    Ok(ResetPlan { items, running: is_running(source, id), blocked: None, backups })
}

fn item(p: &Path, kind: &'static str, note: Option<String>) -> RemovalItem {
    RemovalItem { path: p.to_string_lossy().into_owned(), kind, size: size_of(p), required: false, checked: note.is_none(), note }
}

fn native_data(home: &Path, id: &str, name: &str, desktop: Option<&Path>) -> Vec<RemovalItem> {
    let keys: Vec<_> = desktop.map(entry_keys).into_iter().collect();
    let file: Vec<String> = desktop.and_then(|p| p.file_name()?.to_str().map(String::from)).into_iter().collect();
    let mut names = data_names(&keys, &file, name);
    if !names.iter().any(|(n, _)| n.eq_ignore_ascii_case(id)) {
        names.push((id.to_string(), true));
    }
    let mut items: Vec<RemovalItem> = vec![];
    let mut push = |p: PathBuf, kind, note| {
        if p.symlink_metadata().is_ok() && !items.iter().any(|i| Path::new(&i.path) == p) {
            items.push(item(&p, kind, note));
        }
    };
    for rel in KNOWN_DATA.iter().filter(|(n, _)| *n == id).flat_map(|(_, d)| d.iter()) {
        push(home.join(rel), if rel.starts_with(".cache") { "cache" } else { "config" }, None);
    }
    for (kind, base) in [("config", paths::config_home()), ("data", paths::data_home()), ("state", paths::state_home()), ("cache", paths::cache_home())] {
        for e in std::fs::read_dir(&base).into_iter().flatten().flatten() {
            let file = e.file_name().to_string_lossy().into_owned();
            // Las apps de KDE guardan sus ajustes en «nombrerc».
            let stem = if kind == "config" && e.path().is_file() { file.strip_suffix("rc").unwrap_or(&file) } else { &file };
            let Some((_, strong)) = names.iter().find(|(n, _)| n.eq_ignore_ascii_case(stem)) else { continue };
            if SHARED_DIRS.contains(&file.to_lowercase().as_str()) {
                continue;
            }
            push(e.path(), kind, (!strong).then(|| tr!("Coincide solo por el nombre")));
        }
    }
    items
}

/// Aparta los datos elegidos en una copia. Solo rutas del plan recién
/// calculado: lo que llega de la interfaz no decide qué se mueve.
pub fn reset(source: &str, id: &str, plan: &ResetPlan, selected: &[String]) -> Result<Backup, String> {
    if let Some(b) = &plan.blocked {
        return Err(b.clone());
    }
    if plan.running {
        return Err(tr!("Está abierta: ciérrala y vuelve a intentarlo."));
    }
    let paths: Vec<PathBuf> = plan.items.iter().filter(|i| selected.contains(&i.path)).map(|i| PathBuf::from(&i.path)).collect();
    if paths.is_empty() {
        return Err(tr!("No hay nada que hacer."));
    }
    stash(&backups_dir(source, id), &paths)
}

/// Mueve `paths` a una copia nueva dentro de `dir`. Si algo falla, lo que ya
/// se había movido vuelve a su sitio.
fn stash(dir: &Path, paths: &[PathBuf]) -> Result<Backup, String> {
    use std::os::unix::fs::DirBuilderExt;
    let stamp = stamp();
    let id = (1..100).map(|n| if n == 1 { stamp.clone() } else { format!("{stamp}-{n}") }).find(|s| !dir.join(s).exists()).ok_or("copia")?;
    let to = dir.join(&id);
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&to).map_err(|e| tr!("No se pudo crear la copia: {e}", e = e))?;
    let size = paths.iter().map(|p| size_of(p)).sum();
    let b = Backup { id, size, paths: paths.iter().map(|p| p.to_string_lossy().into_owned()).collect() };
    // Primero la lista: si se va la luz a medias, se sabe de dónde era todo.
    let write = serde_json::to_vec_pretty(&b).map_err(|e| e.to_string()).and_then(|t| std::fs::write(to.join("copia.json"), t).map_err(|e| e.to_string()));
    let r = write.and_then(|()| {
        for (i, p) in paths.iter().enumerate() {
            if let Err(e) = std::fs::rename(p, to.join(i.to_string())) {
                for (j, q) in paths[..i].iter().enumerate() {
                    let _ = std::fs::rename(to.join(j.to_string()), q);
                }
                return Err(format!("{}: {e}", p.display()));
            }
        }
        Ok(())
    });
    if let Err(e) = r {
        let _ = std::fs::remove_file(to.join("copia.json"));
        let _ = std::fs::remove_dir(&to);
        return Err(tr!("No se pudo hacer la copia, y no se ha cambiado nada: {e}", e = e));
    }
    Ok(b)
}

fn stamp() -> String {
    when().replace(['-', ':'], "").replace(' ', "-")
}

/// Ahora, en la hora de aquí.
pub(crate) fn when() -> String {
    let t = unsafe { libc::time(std::ptr::null_mut()) };
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    if unsafe { libc::localtime_r(&t, &mut tm) }.is_null() {
        return t.to_string();
    }
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec)
}

pub fn backups(source: &str, id: &str) -> Vec<Backup> {
    backups_in(&backups_dir(source, id))
}

fn backups_in(dir: &Path) -> Vec<Backup> {
    let mut v: Vec<Backup> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| serde_json::from_slice::<Backup>(&std::fs::read(e.path().join("copia.json")).ok()?).ok().filter(|b| e.file_name().to_str() == Some(b.id.as_str())))
        .collect();
    v.sort_by(|a, b| b.id.cmp(&a.id));
    v
}

/// Devuelve una copia a su sitio. Lo que haya ahora se aparta en otra copia:
/// restaurar tampoco pierde nada.
pub fn restore(source: &str, id: &str, backup: &str) -> Result<(), String> {
    if is_running(source, id) {
        return Err(tr!("Está abierta: ciérrala y vuelve a intentarlo."));
    }
    restore_in(&backups_dir(source, id), &home()?, backup)
}

fn restore_in(dir: &Path, home: &Path, backup: &str) -> Result<(), String> {
    let gone = || tr!("Esa copia ya no está.");
    let b = backups_in(dir).into_iter().find(|b| b.id == backup).ok_or_else(gone)?;
    let from = dir.join(&b.id);
    // La lista es un archivo tuyo, pero aun así: solo dentro de tu carpeta.
    if b.paths.iter().any(|p| !Path::new(p).starts_with(home) || p.split('/').any(|c| c == "..")) {
        return Err(gone());
    }
    let now: Vec<PathBuf> = b.paths.iter().map(PathBuf::from).filter(|p| p.symlink_metadata().is_ok()).collect();
    if !now.is_empty() {
        stash(dir, &now)?;
    }
    for (i, p) in b.paths.iter().enumerate() {
        let src = from.join(i.to_string());
        if src.symlink_metadata().is_err() {
            continue;
        }
        if let Some(d) = Path::new(p).parent() {
            let _ = std::fs::create_dir_all(d);
        }
        std::fs::rename(&src, p).map_err(|e| format!("{p}: {e}"))?;
    }
    let _ = std::fs::remove_file(from.join("copia.json"));
    let _ = std::fs::remove_dir(&from);
    Ok(())
}

/// A la papelera.
pub fn discard(source: &str, id: &str, backup: &str) -> Result<(), String> {
    let b = backups(source, id).into_iter().find(|b| b.id == backup).ok_or_else(|| tr!("Esa copia ya no está."))?;
    crate::trash::trash(&backups_dir(source, id).join(b.id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ls-repair-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn steam_solo_pierde_el_programa() {
        let h = tmp("steam");
        let root = h.join(".local/share/Steam");
        let yours = ["steamapps/common/Juego/juego.x86_64", "userdata/1/config.cfg", "config/libraryfolders.vdf", "compatibilitytools.d/GE/proton", "logs/x.txt", "local.vdf", "algo-desconocido/x"];
        let program = ["steam.sh", "ubuntu12_32/steam", "package/steam_client.manifest", "steamui/index.html", "appcache/appinfo.vdf"];
        for f in yours.iter().chain(&program) {
            std::fs::create_dir_all(root.join(f).parent().unwrap()).unwrap();
            std::fs::write(root.join(f), b"x").unwrap();
        }
        std::fs::create_dir_all(h.join(".steam")).unwrap();
        std::os::unix::fs::symlink(&root, h.join(".steam/steam")).unwrap();
        let p = home_program("apt", "steam-installer").unwrap();
        let r = p.root("apt", &h).unwrap();
        let items = p.items(&r);
        assert_eq!(items.len(), 5);
        for i in &items {
            let rel = Path::new(&i.path).strip_prefix(&r).unwrap().to_string_lossy().into_owned();
            assert!(program.iter().any(|f| f.starts_with(&rel)), "{rel}");
            assert!(!yours.iter().any(|f| f.split('/').next() == Some(&rel)), "{rel}");
        }
        assert!(p.root("flatpak", &h).is_none(), "el de Flatpak es otro");
        // Un enlace que sale de tu carpeta no vale.
        let h2 = tmp("steam2");
        std::fs::create_dir_all(h2.join(".local/share")).unwrap();
        std::os::unix::fs::symlink(&root, h2.join(".local/share/Steam")).unwrap();
        assert!(p.root("apt", &h2).is_none());
        for d in [h, h2] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[test]
    fn copia_y_vuelta() {
        let h = tmp("copia");
        let (cfg, data) = (h.join(".config/app"), h.join(".local/share/app"));
        for d in [&cfg, &data] {
            std::fs::create_dir_all(d).unwrap();
            std::fs::write(d.join("a"), b"viejo").unwrap();
        }
        let dir = h.join("copias");
        let b = stash(&dir, &[cfg.clone(), data.clone()]).unwrap();
        assert!(!cfg.exists() && !data.exists() && b.size == 10);
        assert_eq!(backups_in(&dir), [b.clone()]);
        // La app crea ajustes nuevos; al restaurar se apartan, no se pierden.
        std::fs::create_dir_all(&cfg).unwrap();
        std::fs::write(cfg.join("a"), b"nuevo!").unwrap();
        restore_in(&dir, &h, &b.id).unwrap();
        assert_eq!(std::fs::read(cfg.join("a")).unwrap(), b"viejo");
        assert!(data.join("a").exists());
        let left = backups_in(&dir);
        assert_eq!((left.len(), left[0].size), (1, 6));
        // Si algo no se puede mover, todo queda como estaba.
        assert!(stash(&dir, &[cfg.clone(), h.join("no-existe")]).is_err());
        assert!(cfg.join("a").exists() && backups_in(&dir).len() == 1);
        let _ = std::fs::remove_dir_all(h);
    }
}
