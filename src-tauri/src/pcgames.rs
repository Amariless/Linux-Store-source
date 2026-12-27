//! Juegos (y programas) instalados con Steam y con Epic Games. Se leen los
//! archivos que deja cada tienda en tu carpeta: no se usa ninguna cuenta ni se
//! toca nada. Abrir y desinstalar se le pide siempre a la propia tienda.

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct PcGame {
    /// «steam» o «epic».
    pub store: &'static str,
    pub id: String,
    pub name: String,
    pub size: u64,
    pub icon: Option<String>,
    pub folder: String,
}

const STEAM_ROOTS: &[&str] = &[".local/share/Steam", ".steam/steam", ".steam/debian-installation", ".var/app/com.valvesoftware.Steam/.local/share/Steam"];

/// Valores de una clave en un .vdf o .acf de Steam («"clave"  "valor"»).
fn vdf(text: &str, key: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| {
            let mut it = l.trim().strip_prefix('"')?.splitn(2, '"');
            if !it.next()?.eq_ignore_ascii_case(key) {
                return None;
            }
            let v = it.next()?.trim().strip_prefix('"')?.strip_suffix('"')?;
            Some(v.replace("\\\\", "\\").replace("\\\"", "\""))
        })
        .collect()
}

/// Lo que Steam instala para sus juegos y no se abre: Proton y compañía.
fn is_tool(name: &str) -> bool {
    name.starts_with("Steam Linux Runtime")
        || name.starts_with("Steamworks Common")
        || name.strip_prefix("Proton ").is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()) || ["Experimental", "Hotfix", "Next", "EasyAntiCheat", "BattlEye"].iter().any(|x| r.starts_with(x)))
}

fn small_text(p: &Path) -> Option<String> {
    (std::fs::metadata(p).ok()?.len() < 4 << 20).then(|| std::fs::read(p).ok()).flatten().map(|b| String::from_utf8_lossy(&b).into_owned())
}

fn steam_icon(root: &Path, id: &str) -> Option<String> {
    if let Some(i) = crate::desktop::icon_path(&format!("steam_icon_{id}")) {
        return Some(i);
    }
    // El icono se llama como su suma SHA-1; el resto son portadas.
    let dir = root.join("appcache/librarycache").join(id);
    let files: Vec<PathBuf> = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
    let stem = |p: &Path| p.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
    let hash = |s: &str| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit());
    let pick = files.iter().find(|p| hash(&stem(p)) && p.extension().is_some_and(|e| e == "jpg" || e == "png"));
    pick.map(|p| p.to_string_lossy().into_owned())
}

fn steam(home: &Path) -> Vec<PcGame> {
    let mut out: Vec<PcGame> = vec![];
    let mut seen = std::collections::HashSet::new();
    for root in STEAM_ROOTS.iter().filter_map(|r| home.join(r).canonicalize().ok()) {
        if !seen.insert(root.clone()) {
            continue;
        }
        let mut libs = vec![root.clone()];
        if let Some(t) = small_text(&root.join("steamapps/libraryfolders.vdf")) {
            libs.extend(vdf(&t, "path").into_iter().filter_map(|p| Path::new(&p).canonicalize().ok()));
        }
        let mut done = std::collections::HashSet::new();
        for apps in libs.into_iter().filter(|l| done.insert(l.clone())).map(|l| l.join("steamapps")) {
            for f in std::fs::read_dir(&apps).into_iter().flatten().flatten().map(|e| e.path()) {
                let n = f.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if !(n.starts_with("appmanifest_") && n.ends_with(".acf")) {
                    continue;
                }
                let Some(t) = small_text(&f) else { continue };
                let one = |k: &str| vdf(&t, k).into_iter().next();
                let (Some(id), Some(name), Some(dir)) = (one("appid"), one("name"), one("installdir")) else { continue };
                // El 4 es «instalado del todo»; sin él, está a medio bajar.
                let ready = one("StateFlags").and_then(|s| s.parse::<u32>().ok()).is_some_and(|s| s & 4 != 0);
                let folder = apps.join("common").join(&dir);
                if !ready || !valid_steam_id(&id) || is_tool(&name) || dir.contains('/') || dir.starts_with('.') || !folder.is_dir() || out.iter().any(|g| g.id == id) {
                    continue;
                }
                let icon = steam_icon(&root, &id);
                out.push(PcGame { store: "steam", id, name, size: one("SizeOnDisk").and_then(|s| s.parse().ok()).unwrap_or(0), icon, folder: folder.to_string_lossy().into_owned() });
            }
        }
    }
    out
}

/// Carpetas donde el launcher de Epic apunta lo instalado, dentro del Windows
/// simulado de cada forma habitual de tenerlo.
fn epic_manifests(home: &Path) -> Vec<PathBuf> {
    const REL: &str = "drive_c/ProgramData/Epic/EpicGamesLauncher/Data/Manifests";
    let mut v = vec![home.join(".wine").join(REL), home.join("Games/epic-games-store").join(REL)];
    let base = home.join(".var/app/com.epicgames.launcher/data");
    // El paquete de Flathub ha cambiado de sitio su Windows alguna vez: se
    // busca a poca profundidad.
    let mut stack = vec![(base, 0)];
    while let Some((d, depth)) = stack.pop() {
        if d.join("drive_c").is_dir() {
            v.push(d.join(REL));
            continue;
        }
        if depth < 4 {
            stack.extend(std::fs::read_dir(&d).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| (e.path(), depth + 1)));
        }
    }
    v
}

/// «C:\Program Files\Juego» en la carpeta que le toca de verdad.
fn from_windows(path: &str, prefix: &Path) -> Option<PathBuf> {
    let p = path.replace('\\', "/");
    let (drive, rest) = p.split_once(':')?;
    if rest.split('/').any(|c| c == "..") {
        return None;
    }
    let rest = rest.trim_start_matches('/');
    match drive.to_ascii_lowercase().as_str() {
        "c" => Some(prefix.join("drive_c").join(rest)),
        "z" => Some(Path::new("/").join(rest)),
        _ => None,
    }
}

fn epic(home: &Path) -> Vec<PcGame> {
    let mut out: Vec<PcGame> = vec![];
    for dir in epic_manifests(home) {
        // …/drive_c/ProgramData/Epic/EpicGamesLauncher/Data/Manifests
        let Some(prefix) = dir.ancestors().nth(6) else { continue };
        for f in std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "item")) {
            let Some(j) = small_text(&f).and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) else { continue };
            let s = |k: &str| j[k].as_str().unwrap_or("").to_string();
            let (id, name) = (s("AppName"), s("DisplayName"));
            let Some(folder) = from_windows(&s("InstallLocation"), prefix) else { continue };
            if name.is_empty() || !valid_epic_id(&id) || j["bIsIncompleteInstall"] == true || !folder.is_dir() || out.iter().any(|g| g.id == id) {
                continue;
            }
            out.push(PcGame { store: "epic", id, name, size: j["InstallSize"].as_u64().unwrap_or(0), icon: None, folder: folder.to_string_lossy().into_owned() });
        }
    }
    out
}

fn valid_steam_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 10 && s.bytes().all(|b| b.is_ascii_digit())
}

fn valid_epic_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 100 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn scan_in(home: &Path) -> Vec<PcGame> {
    let mut v = steam(home);
    v.extend(epic(home));
    v.sort_by_key(|g| g.name.to_lowercase());
    v
}

pub fn scan() -> Vec<PcGame> {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    if home.is_absolute() && home != Path::new("/") { scan_in(&home) } else { vec![] }
}

fn find(store: &str, id: &str) -> Result<PcGame, String> {
    scan().into_iter().find(|g| g.store == store && g.id == id).ok_or_else(|| tr!("Ese juego ya no está instalado."))
}

pub fn folder(store: &str, id: &str) -> Result<PathBuf, String> {
    find(store, id).map(|g| PathBuf::from(g.folder))
}

/// Le pide a la tienda del juego que lo abra o que lo desinstale (ella
/// pregunta antes de borrar nada).
pub fn ask(store: &str, id: &str, uninstall: bool) -> Result<(), String> {
    let g = find(store, id)?;
    let (flatpak, native, url) = if g.store == "steam" {
        ("com.valvesoftware.Steam", "steam", format!("steam://{}/{}", if uninstall { "uninstall" } else { "rungameid" }, g.id))
    } else {
        ("com.epicgames.launcher", "", if uninstall { "com.epicgames.launcher://store/library".into() } else { format!("com.epicgames.launcher://apps/{}?action=launch&silent=true", g.id) })
    };
    let in_flatpak = g.folder.contains(&format!("/.var/app/{flatpak}/"));
    let bin = |n: &str| (!n.is_empty()).then(|| crate::exec::system_bin(n)).flatten();
    let mut c = if let (false, Some(b)) = (in_flatpak, bin(native)) {
        Command::new(b)
    } else if Path::new("/var/lib/flatpak/app").join(flatpak).is_dir() || crate::paths::data_home().join("flatpak/app").join(flatpak).is_dir() {
        let mut c = Command::new(bin("flatpak").ok_or_else(|| tr!("Flatpak no está instalado."))?);
        c.args(["run", flatpak]);
        c
    } else {
        Command::new(bin("xdg-open").ok_or_else(|| tr!("No se encontró xdg-open para abrir el navegador."))?)
    };
    c.arg(url);
    crate::launch::spawn(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ls-pc-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn juegos_de_steam_en_varios_discos() {
        let h = tmp("steam");
        let (root, other) = (h.join(".local/share/Steam"), h.join("disco/Biblioteca"));
        std::fs::create_dir_all(h.join(".steam")).unwrap();
        std::fs::create_dir_all(root.join("steamapps")).unwrap();
        std::os::unix::fs::symlink(&root, h.join(".steam/steam")).unwrap();
        std::fs::write(root.join("steamapps/libraryfolders.vdf"), format!("\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n}}\n", root.display(), other.display())).unwrap();
        let add = |lib: &Path, id: &str, name: &str, state: &str| {
            std::fs::create_dir_all(lib.join("steamapps/common").join(name.replace(':', ""))).unwrap();
            std::fs::write(lib.join(format!("steamapps/appmanifest_{id}.acf")), format!("\"AppState\"\n{{\n\t\"appid\"\t\t\"{id}\"\n\t\"name\"\t\t\"{name}\"\n\t\"StateFlags\"\t\t\"{state}\"\n\t\"installdir\"\t\t\"{}\"\n\t\"SizeOnDisk\"\t\t\"1000\"\n}}\n", name.replace(':', ""))).unwrap();
        };
        add(&root, "250900", "The Binding of Isaac: Rebirth", "4");
        add(&root, "1493710", "Proton Experimental", "4");
        add(&root, "1628350", "Steam Linux Runtime 3.0 (sniper)", "4");
        add(&root, "10", "A medias", "1026");
        add(&other, "4000000001", "Blender", "6");
        add(&other, "11", "Proton Pulse", "4");
        let art = root.join("appcache/librarycache/4000000001");
        std::fs::create_dir_all(&art).unwrap();
        std::fs::write(art.join("logo.png"), b"x").unwrap();
        std::fs::write(art.join("48733cd333eea6e40711a1b9c6dde32ffe363ced.jpg"), b"x").unwrap();
        let v = scan_in(&h);
        assert_eq!(v.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), ["Blender", "Proton Pulse", "The Binding of Isaac: Rebirth"]);
        assert!(v[0].icon.as_deref().unwrap().ends_with("363ced.jpg") && v[0].size == 1000 && v[0].folder.contains("disco/Biblioteca"));
        std::fs::remove_dir_all(h).unwrap();
    }

    #[test]
    fn juegos_de_epic() {
        let h = tmp("epic");
        let prefix = h.join(".var/app/com.epicgames.launcher/data/epicgameslauncher/prefix");
        let m = prefix.join("drive_c/ProgramData/Epic/EpicGamesLauncher/Data/Manifests");
        std::fs::create_dir_all(&m).unwrap();
        std::fs::create_dir_all(prefix.join("drive_c/Program Files/Epic Games/Juego")).unwrap();
        let item = |loc: &str, id: &str| serde_json::json!({"DisplayName": "Juego", "AppName": id, "InstallLocation": loc, "InstallSize": 7}).to_string();
        std::fs::write(m.join("a.item"), item("C:\\Program Files\\Epic Games\\Juego", "abc")).unwrap();
        std::fs::write(m.join("b.item"), item("C:\\No existe", "def")).unwrap();
        std::fs::write(m.join("c.item"), item("C:\\..\\..\\etc", "ghi")).unwrap();
        std::fs::write(m.join("d.item"), item("C:\\Program Files\\Epic Games\\Juego", "x?y=1")).unwrap();
        let v = scan_in(&h);
        assert_eq!(v.iter().map(|g| (g.store, g.id.as_str(), g.size)).collect::<Vec<_>>(), [("epic", "abc", 7)]);
        std::fs::remove_dir_all(h).unwrap();
    }

    /// Lee lo instalado de verdad (solo lectura).
    #[test]
    #[ignore]
    fn reales() {
        for g in scan() {
            println!("{} {} {} {} MB {:?}", g.store, g.id, g.name, g.size >> 20, g.icon);
        }
    }
}
