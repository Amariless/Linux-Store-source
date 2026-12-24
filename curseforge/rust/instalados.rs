//! Lo descargado de CurseForge: qué archivos ha puesto la app y dónde. Regla
//! única: solo se cambia o se borra un archivo que puso la app y que sigue
//! igual que cuando lo puso. Lo demás no se toca nunca.
//!
//! En ~/.local/share/linux-store/curseforge/instalados.json. De CurseForge solo
//! se apuntan los números: sus condiciones no dejan guardar sus datos.

use super::problema::{Kind, Problem, R};
use crate::keep::Hold;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Item {
    pub game: i64,
    #[serde(default)]
    pub class: i64,
    pub project: i64,
    pub file: i64,
    pub path: String,
    pub size: u64,
    /// Calculado aquí al ponerlo.
    pub sha256: String,
    /// Fecha del archivo al ponerlo: para saber sin leerlo entero si ha cambiado.
    #[serde(default)]
    pub mtime: i64,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Ok,
    /// Lo ha cambiado otro programa, o tú: no se toca.
    Changed,
    Missing,
}

static LOCK: Mutex<()> = Mutex::new(());

fn base() -> PathBuf {
    crate::paths::data_home().join("linux-store/curseforge")
}

fn list_path() -> PathBuf {
    base().join("instalados.json")
}

pub fn all() -> Vec<Item> {
    crate::keep::load_list(&list_path())
}

fn change(f: impl FnOnce(&mut Vec<Item>)) -> R<()> {
    let _g = LOCK.hold();
    let mut v = all();
    f(&mut v);
    Ok(crate::keep::save_list(&list_path(), &v)?)
}

pub fn at(path: &str) -> Option<Item> {
    all().into_iter().find(|i| i.path == path)
}

/// Un vistazo, sin leer el archivo.
pub fn glance(i: &Item) -> State {
    match std::fs::symlink_metadata(&i.path) {
        Err(_) => State::Missing,
        Ok(m) if m.is_file() && m.len() == i.size && m.mtime() == i.mtime => State::Ok,
        // Copiarlo o restaurarlo cambia la fecha y no lo de dentro.
        Ok(m) if m.is_file() && m.len() == i.size => check(i),
        Ok(_) => State::Changed,
    }
}

/// De verdad: el contenido es el que puso la app.
pub fn check(i: &Item) -> State {
    match std::fs::symlink_metadata(&i.path) {
        Err(_) => State::Missing,
        Ok(m) if m.is_file() && m.len() == i.size && sha256(Path::new(&i.path)).as_deref() == Some(&i.sha256) => State::Ok,
        Ok(_) => State::Changed,
    }
}

pub fn hex(h: Sha256) -> String {
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn sha256(p: &Path) -> Option<String> {
    let mut f = std::fs::File::open(p).ok()?;
    let (mut h, mut buf) = (Sha256::new(), vec![0; 256 * 1024]);
    loop {
        match f.read(&mut buf).ok()? {
            0 => return Some(hex(h)),
            n => h.update(&buf[..n]),
        }
    }
}

pub fn exists(dest: &Path) -> Problem {
    Problem::new(Kind::Other, tr!("Ya hay un archivo con ese nombre en la carpeta y no lo puso Linux Store: no se toca.")).with(dest.display())
}

/// Deja `tmp` como `dest` sin pisar nunca lo que hubiera.
pub fn put(tmp: &Path, dest: &Path) -> R<()> {
    let fail = |e: std::io::Error| if e.kind() == std::io::ErrorKind::AlreadyExists { exists(dest) } else { Problem::from(format!("{}: {e}", dest.display())) };
    match std::fs::hard_link(tmp, dest) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Err(exists(dest)),
        // Discos sin enlaces (exFAT, algunos de red): se copia.
        Err(_) => {
            let mut to = std::fs::File::options().write(true).create_new(true).open(dest).map_err(fail)?;
            let done = std::fs::File::open(tmp).and_then(|mut from| std::io::copy(&mut from, &mut to)).and_then(|_| to.sync_all());
            if let Err(e) = done {
                let _ = std::fs::remove_file(dest);
                return Err(fail(e));
            }
        }
    }
    let _ = std::fs::remove_file(tmp);
    Ok(())
}

/// Apunta un archivo recién puesto. Si sustituye a otro, el de antes sigue en la
/// lista hasta que se quita.
pub fn add(mut i: Item) -> R<()> {
    i.mtime = std::fs::metadata(&i.path).map(|m| m.mtime()).unwrap_or(0);
    change(|v| {
        v.retain(|x| x.path != i.path);
        v.push(i);
    })
}

pub fn forget(path: &str) -> R<()> {
    change(|v| v.retain(|x| x.path != path))
}

/// Lo quita: a la papelera, o borrado si está en otro disco. Si ya no es el que
/// puso la app, el archivo se queda y solo deja de salir en la lista. Devuelve
/// si se ha quitado el archivo.
pub fn remove(path: &str) -> R<bool> {
    let i = at(path).ok_or_else(|| Problem::from(tr!("Ese archivo ya no está en la lista.")))?;
    let ours = check(&i) == State::Ok;
    if ours {
        let p = Path::new(path);
        crate::trash::trash(p).or_else(|_| std::fs::remove_file(p).map_err(|e| format!("{path}: {e}")))?;
    }
    forget(path)?;
    Ok(ours)
}

// ---------- Carpetas ----------

/// La última carpeta que eligió la persona para cada juego y apartado.
fn folders_path() -> PathBuf {
    base().join("carpetas.json")
}

#[derive(Serialize, Deserialize)]
struct Used {
    game: i64,
    class: i64,
    path: String,
}

pub fn last_folder(game: i64, class: i64) -> Option<String> {
    crate::keep::load_list::<Used>(&folders_path()).into_iter().find(|u| u.game == game && u.class == class).map(|u| u.path).filter(|p| Path::new(p).is_dir())
}

pub fn remember_folder(game: i64, class: i64, path: &str) {
    let _g = LOCK.hold();
    let mut v = crate::keep::load_list::<Used>(&folders_path());
    v.retain(|u| u.game != game || u.class != class);
    v.push(Used { game, class, path: path.into() });
    let _ = crate::keep::save_list(&folders_path(), &v);
}

/// La carpeta del juego, solo si se reconoce con seguridad.
pub fn game_folder(game: i64, class: i64) -> Option<String> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    let f = super::config::get().folders.iter().find(|f| f.game == game && f.class == class)?;
    home.join(&f.proof).is_file().then(|| home.join(&f.path).to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_pisa_ni_borra_lo_ajeno() {
        let d = std::env::temp_dir().join(format!("ls-cf-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (tmp, dest) = (d.join(".a.part"), d.join("a.jar"));
        std::fs::write(&tmp, "nuevo").unwrap();
        std::fs::write(&dest, "del usuario").unwrap();
        assert!(put(&tmp, &dest).is_err());
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), "del usuario");
        // Un enlace colgando también cuenta como ocupado.
        let link = d.join("b.jar");
        std::os::unix::fs::symlink(d.join("no-existe"), &link).unwrap();
        assert!(put(&tmp, &link).is_err() && !d.join("no-existe").exists());
        std::fs::remove_file(&dest).unwrap();
        put(&tmp, &dest).unwrap();
        assert!(!tmp.exists());

        let mut i = Item { game: 1, class: 0, project: 2, file: 3, path: dest.to_string_lossy().into(), size: 5, sha256: sha256(&dest).unwrap(), mtime: 0 };
        assert_eq!((check(&i), glance(&i)), (State::Ok, State::Ok));
        std::fs::write(&dest, "NUEVO").unwrap();
        i.mtime = 0;
        assert_eq!((check(&i), glance(&i)), (State::Changed, State::Changed), "mismo tamaño, otro contenido");
        std::fs::remove_file(&dest).unwrap();
        std::os::unix::fs::symlink(d.join("x"), &dest).unwrap();
        assert_eq!(check(&i), State::Changed, "un enlace no es lo que se puso");
        std::fs::remove_file(&dest).unwrap();
        assert_eq!(check(&i), State::Missing);
        std::fs::remove_dir_all(d).unwrap();
    }
}
