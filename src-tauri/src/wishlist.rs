//! Lista de deseados: productos de cualquier tienda, guardados en este equipo
//! con su nombre y una copia del icono, así que se ve también sin conexión.
//!
//! Lo que desaparece de su tienda se queda en la lista, marcado como no
//! disponible: solo lo quita quien lo puso. De CurseForge se guarda el número
//! del proyecto y nada más (sus condiciones no dejan guardar lo que da su API):
//! el nombre se pide al enseñarlo.

use crate::commands::{blocking, AppState, St};
use crate::keep::{self, Hold};
use base64::Engine;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Wish {
    /// Una fuente («flatpak», «pacman»…), «github», «itch» o «curseforge».
    pub store: String,
    /// Cómo lo llama su tienda: id, dueño/nombre, dirección o número.
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub by: String,
    /// La copia del icono.
    #[serde(default)]
    pub icon: Option<String>,
    /// Lo que costaba la última vez que se miró, como lo escribe la tienda.
    #[serde(default)]
    pub price: Option<String>,
    /// Segundos desde 1970.
    #[serde(default)]
    pub added: u64,
    #[serde(default)]
    pub checked: u64,
    /// Ya no está en su tienda.
    #[serde(default)]
    pub gone: bool,
    /// La carpeta en la que lo ha puesto; vacía, en ninguna.
    #[serde(default)]
    pub folder: String,
}

/// Cada cuánto se vuelve a mirar en su tienda.
const EVERY: u64 = 24 * 3600;
/// Una lista más larga no es una lista de deseados.
const MAX: usize = 2000;

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn dir() -> PathBuf {
    let d = crate::paths::data_home().join("linux-store");
    let _ = std::fs::create_dir_all(d.join("deseados"));
    d
}

fn file() -> PathBuf {
    dir().join("deseados.json")
}

/// Una a la vez: leer, cambiar y guardar.
static ONE: Mutex<()> = Mutex::new(());

fn change(f: impl FnOnce(&mut Vec<Wish>)) -> Result<Vec<Wish>, String> {
    let _one = ONE.hold();
    let mut v: Vec<Wish> = keep::load_list(&file());
    f(&mut v);
    keep::save_list(&file(), &v)?;
    Ok(v)
}

// ---------- Carpetas ----------
//
// Las que hace el usuario, con cosas de cualquier tienda. Cada cosa sabe en cuál
// está; la lista aparte guarda su orden y las que están vacías.

fn folders_file() -> PathBuf {
    dir().join("deseados-carpetas.json")
}

const MAX_FOLDERS: usize = 200;

fn folders(v: &[Wish]) -> Vec<String> {
    let mut f: Vec<String> = keep::load_list(&folders_file());
    // Por si ese archivo se pierde.
    for w in v {
        if !w.folder.is_empty() && !f.contains(&w.folder) {
            f.push(w.folder.clone());
        }
    }
    f
}

/// Crea (`from` vacío), cambia el nombre o borra (`to` vacío) una carpeta. Lo que
/// había en una borrada se queda en la lista, sin carpeta.
fn edit(f: &mut Vec<String>, v: &mut [Wish], from: &str, to: &str) -> Result<(), String> {
    let to = short(to, 60);
    if to != from && f.iter().any(|x| x.to_lowercase() == to.to_lowercase() && x != from) {
        return Err(tr!("Ya hay una carpeta que se llama así."));
    }
    match (from.is_empty(), to.is_empty()) {
        (true, true) => return Err(tr!("Ponle un nombre a la carpeta.")),
        (true, false) if f.len() >= MAX_FOLDERS => return Err(tr!("No caben más carpetas.")),
        (true, false) => f.push(to),
        (false, gone) => {
            v.iter_mut().filter(|w| w.folder == from).for_each(|w| w.folder = to.clone());
            if gone {
                f.retain(|x| x != from);
            } else {
                f.iter_mut().filter(|x| *x == from).for_each(|x| *x = to.clone());
            }
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn wish_folders() -> Result<Vec<String>, String> {
    blocking(|| Ok(folders(&keep::load_list(&file())))).await
}

#[tauri::command]
pub async fn wish_folder(from: String, to: String) -> Result<Vec<String>, String> {
    blocking(move || {
        let mut r = Ok(vec![]);
        change(|v| {
            let mut f = folders(v);
            r = edit(&mut f, v, &from, &to).and_then(|_| keep::save_list(&folders_file(), &f)).map(|_| f);
        })?;
        r
    })
    .await
}

/// Pone algo de la lista en una carpeta (vacía: en ninguna).
#[tauri::command]
pub async fn wish_move(state: St<'_>, store: String, id: String, folder: String) -> Result<Vec<Wish>, String> {
    let st = state.inner().clone();
    blocking(move || {
        let v = change(|v| {
            if folder.is_empty() || folders(v).contains(&folder) {
                if let Some(w) = v.iter_mut().find(|w| w.store == store && w.id == id) {
                    w.folder = folder;
                }
            }
        })?;
        Ok(shown(&st, v))
    })
    .await
}

/// ¿Es algo que esa tienda pueda tener?
fn valid(store: &str, id: &str) -> bool {
    let plain = !id.is_empty() && id.len() < 400 && !id.chars().any(|c| c.is_control() || c.is_whitespace());
    plain
        && match store {
            "github" => id.split('/').count() == 2 && id.split('/').all(|p| !p.is_empty() && !p.starts_with('.') && p.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))),
            "itch" => crate::itch::web::is_page(id),
            "curseforge" => id.parse::<u32>().is_ok(),
            _ => crate::model::SourceKind::parse(store).is_some(),
        }
}

fn short(s: &str, max: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(max).collect::<String>().trim().to_string()
}

/// Copia el icono: la lista no depende de que la caché de imágenes lo conserve.
fn copy_icon(st: &AppState, store: &str, id: &str, src: &str) -> Option<String> {
    let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(src);
    let kind = if src.starts_with('/') { "f" } else { "u" };
    let (bytes, ct) = crate::media::serve(&format!("{kind}/{b64}"), |u| st.media_allowed(u))?;
    let ext = match ct.as_str() {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/webp" => "webp",
        "image/svg+xml" => "svg",
        "image/gif" => "gif",
        // Los del catálogo de Arch.
        "image/jxl" => "jxl",
        _ => return None,
    };
    let p = dir().join("deseados").join(format!("{}.{ext}", sha1_smol::Sha1::from(format!("{store} {id}")).digest()));
    crate::appimage::write_atomic(&p, &bytes, 0o600).ok()?;
    Some(p.to_string_lossy().into_owned())
}

fn drop_icon(w: &Wish) {
    // Solo lo que está en la carpeta de la lista.
    if let Some(p) = w.icon.as_deref().map(Path::new).filter(|p| p.parent() == Some(&dir().join("deseados"))) {
        let _ = std::fs::remove_file(p);
    }
}

/// Lo que se enseña: de las fuentes de la distro y Flathub, si siguen estando se
/// sabe con el catálogo que ya hay, sin internet.
fn shown(st: &AppState, mut v: Vec<Wish>) -> Vec<Wish> {
    crate::media::allow_files(v.iter().filter_map(|w| w.icon.clone()));
    let status = st.status.hold().clone();
    let ix = st.index.hold();
    for w in &mut v {
        if crate::model::SourceKind::parse(&w.store).is_none() {
            continue;
        }
        // Con el catálogo a medias o sin cargar no se puede decir que falte; el de
        // snap solo trae las más conocidas.
        let loaded = w.store != "snap" && status.get(&w.store).is_some_and(|s| s.state == "ready" && s.count > 0 && s.error.is_none());
        w.gone = loaded && ix.get(&w.store, &w.id).is_none() && ix.installed_version(&w.store, &w.id).is_none();
    }
    v.sort_by_key(|w| std::cmp::Reverse(w.added));
    v
}

#[tauri::command]
pub async fn wishes(state: St<'_>) -> Result<Vec<Wish>, String> {
    let st = state.inner().clone();
    blocking(move || Ok(shown(&st, keep::load_list(&file())))).await
}

#[tauri::command]
pub async fn wish_add(app: AppHandle, state: St<'_>, mut wish: Wish) -> Result<Vec<Wish>, String> {
    let st = state.inner().clone();
    blocking(move || {
        if !valid(&wish.store, &wish.id) {
            return Err(tr!("No se puede guardar en la lista de deseados."));
        }
        let icon = wish.icon.take();
        let (store, id) = (wish.store.clone(), wish.id.clone());
        let own = store == "curseforge";
        let w = Wish {
            name: if own { String::new() } else { short(&wish.name, 200) },
            by: if own { String::new() } else { short(&wish.by, 100) },
            price: wish.price.filter(|_| !own).map(|p| short(&p, 30)),
            icon: None,
            added: now(),
            checked: now(),
            gone: false,
            folder: String::new(),
            store: wish.store,
            id: wish.id,
        };
        let mut full = false;
        let v = change(|v| {
            full = v.len() >= MAX;
            if !full && !v.iter().any(|x| x.store == w.store && x.id == w.id) {
                v.push(w);
            }
        })?;
        if full {
            return Err(tr!("La lista de deseados está llena."));
        }
        // El icono puede tardar: la lista se guarda antes.
        if let Some(src) = icon.filter(|_| !own) {
            let st = st.clone();
            std::thread::spawn(move || {
                let Some(p) = copy_icon(&st, &store, &id, &src) else { return };
                let _ = change(|v| {
                    if let Some(x) = v.iter_mut().find(|x| x.store == store && x.id == id) {
                        x.icon = Some(p);
                    }
                });
                let _ = app.emit("wishes-changed", ());
            });
        }
        Ok(shown(&st, v))
    })
    .await
}

#[tauri::command]
pub async fn wish_remove(state: St<'_>, store: String, id: String) -> Result<Vec<Wish>, String> {
    let st = state.inner().clone();
    blocking(move || {
        let v = change(|v| {
            v.retain(|w| {
                let out = w.store == store && w.id == id;
                if out {
                    drop_icon(w);
                }
                !out
            })
        })?;
        Ok(shown(&st, v))
    })
    .await
}

/// Lo que dice su tienda ahora: si sigue estando y lo que cuesta. None si no se
/// ha podido saber.
fn look(w: &Wish) -> Option<(bool, Option<String>)> {
    match w.store.as_str() {
        "itch" => match crate::itch::web::brief(&w.id) {
            Ok(price) => Some((false, price)),
            Err(p) if p.kind == crate::itch::problema::Kind::Game => Some((true, w.price.clone())),
            Err(_) => None,
        },
        "github" => crate::http::on_github(&w.id).map(|there| (!there, None)),
        _ => None,
    }
}

/// Mira en itch.io y GitHub lo que lleve un día sin mirarse. De uno en uno: no
/// corre prisa.
#[tauri::command]
pub async fn wish_check(app: AppHandle, state: St<'_>) -> Result<(), String> {
    static BUSY: Mutex<()> = Mutex::new(());
    let st = state.inner().clone();
    blocking(move || {
        let Ok(_busy) = BUSY.try_lock() else { return Ok(()) };
        let old: Vec<Wish> = keep::load_list(&file());
        let due = old.into_iter().filter(|w| matches!(w.store.as_str(), "itch" | "github") && !st.is_hidden(&w.store) && now().saturating_sub(w.checked) > EVERY);
        for w in due {
            let Some((gone, price)) = look(&w) else { continue };
            change(|v| {
                if let Some(x) = v.iter_mut().find(|x| x.store == w.store && x.id == w.id) {
                    (x.gone, x.price, x.checked) = (gone, price.clone(), now());
                }
            })?;
            if gone != w.gone || price != w.price {
                let _ = app.emit("wishes-changed", ());
            }
        }
        Ok(())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_lo_que_puede_haber() {
        for (s, i) in [("flatpak", "org.gimp.GIMP"), ("pacman", "gimp"), ("github", "a/b.c"), ("itch", "https://autora.itch.io/juego"), ("curseforge", "238222")] {
            assert!(valid(s, i), "{s} {i}");
        }
        for (s, i) in [("flatpak", ""), ("github", "a"), ("github", "../b"), ("github", "a/b/c"), ("itch", "https://evil.com/x"), ("itch", "file:///etc/passwd"), ("curseforge", "x"), ("otra", "x"), ("pacman", "a b")] {
            assert!(!valid(s, i), "{s} {i}");
        }
    }

    #[test]
    fn carpetas() {
        let w = |id: &str, folder: &str| Wish { store: "github".into(), id: id.into(), folder: folder.into(), ..Default::default() };
        let (mut f, mut v) = (vec!["Rol".to_string()], vec![w("a/b", "Rol"), w("c/d", "")]);
        edit(&mut f, &mut v, "", "  Para el sofá ").unwrap();
        assert_eq!(f, ["Rol", "Para el sofá"]);
        assert!(edit(&mut f, &mut v, "", "rol").is_err() && edit(&mut f, &mut v, "", " ").is_err() && edit(&mut f, &mut v, "Rol", "para el SOFÁ").is_err());
        edit(&mut f, &mut v, "Rol", "rol").unwrap();
        edit(&mut f, &mut v, "rol", "RPG").unwrap();
        assert!(f == ["RPG", "Para el sofá"] && v[0].folder == "RPG" && v[1].folder.is_empty());
        edit(&mut f, &mut v, "RPG", "").unwrap();
        assert!(f == ["Para el sofá"] && v.len() == 2 && v[0].folder.is_empty(), "lo de dentro se queda");
    }

    #[test]
    fn una_lista_rota_no_pierde_lo_demas() {
        let good = serde_json::to_string(&vec![Wish { store: "itch".into(), id: "https://a.itch.io/b".into(), name: "B".into(), ..Default::default() }]).unwrap();
        for bad in keep::broken(&good) {
            let _ = serde_json::from_str::<Vec<Wish>>(&bad);
        }
        // De una versión anterior, sin los campos nuevos.
        let w: Wish = serde_json::from_str(r#"{"store":"github","id":"a/b"}"#).unwrap();
        assert!(!w.gone && w.icon.is_none());
    }
}
