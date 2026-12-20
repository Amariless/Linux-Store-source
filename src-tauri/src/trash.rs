//! Papelera del escritorio (especificación de freedesktop.org, la misma que
//! usan Dolphin y Nautilus): lo que se borra se puede recuperar desde allí.
//! Solo se borra en la papelera de tu carpeta personal y sin copiar entre
//! discos: si algo está en otro disco, se avisa en vez de borrarlo del todo.
//! Para recuperar también se mira la de cada disco (`.Trash-1000`).

use std::io::Write;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::{Path, PathBuf};

fn trash_dir() -> PathBuf {
    crate::paths::data_home().join("Trash")
}

/// Ruta en formato URL (lo que pide el campo Path= de .trashinfo).
pub fn encode_path(p: &Path) -> String {
    let mut out = String::new();
    for &b in p.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Fecha y hora local, AAAA-MM-DDThh:mm:ss.
fn now_local() -> String {
    let t = unsafe { libc::time(std::ptr::null_mut()) };
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    if unsafe { libc::localtime_r(&t, &mut tm) }.is_null() {
        return "1970-01-01T00:00:00".into();
    }
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec)
}

/// Mueve un archivo o carpeta a la papelera. Los enlaces simbólicos se mueven
/// ellos mismos, sin tocar a qué apuntan.
pub fn trash(path: &Path) -> Result<(), String> {
    trash_into(&trash_dir(), path)
}

fn trash_into(base: &Path, path: &Path) -> Result<(), String> {
    let shown = path.display();
    let meta = std::fs::symlink_metadata(path).map_err(|e| format!("{shown}: {e}"))?;
    let (files, info) = (base.join("files"), base.join("info"));
    for d in [&files, &info] {
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(d).map_err(|e| tr!("No se pudo crear la papelera: {e}", e = e))?;
    }
    if std::fs::metadata(&files).map_err(|e| e.to_string())?.dev() != meta.dev() {
        return Err(tr!("{shown}: está en otro disco y no se puede mover a la papelera.", shown = shown));
    }
    let name = path.file_name().ok_or_else(|| tr!("{shown}: ruta no válida", shown = shown))?.to_string_lossy().into_owned();
    let body = format!("[Trash Info]\nPath={}\nDeletionDate={}\n", encode_path(path), now_local());
    for i in 0..1000 {
        let cand = if i == 0 { name.clone() } else { format!("{name}.{i}") };
        // El .trashinfo se crea primero y en exclusiva: así se reserva el nombre.
        let info_path = info.join(format!("{cand}.trashinfo"));
        let mut f = match std::fs::File::options().write(true).create_new(true).open(&info_path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("{shown}: {e}")),
        };
        if files.join(&cand).symlink_metadata().is_ok() {
            drop(f);
            let _ = std::fs::remove_file(&info_path);
            continue;
        }
        let r = f.write_all(body.as_bytes()).and_then(|_| f.sync_all()).and_then(|_| std::fs::rename(path, files.join(&cand)));
        if let Err(e) = r {
            let _ = std::fs::remove_file(&info_path);
            return Err(format!("{shown}: {e}"));
        }
        return Ok(());
    }
    Err(tr!("{shown}: la papelera tiene demasiados archivos con ese nombre.", shown = shown))
}

/// Algo que está en la papelera.
pub struct Trashed {
    item: PathBuf,
    info: PathBuf,
    /// Dónde estaba.
    from: PathBuf,
}

fn decode_path(s: &str) -> PathBuf {
    let b = s.as_bytes();
    let (mut out, mut i) = (vec![], 0);
    while i < b.len() {
        match (b[i], s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(v)) => {
                out.push(v);
                i += 3;
            }
            (c, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    PathBuf::from(std::ffi::OsString::from_vec(out))
}

/// La ruta con los enlaces resueltos, aunque el final ya no exista.
fn real(p: &Path) -> PathBuf {
    for a in p.ancestors().skip(1) {
        if let Ok(c) = a.canonicalize() {
            return c.join(p.strip_prefix(a).unwrap_or(p));
        }
    }
    p.to_path_buf()
}

/// Busca en la papelera un archivo, o la carpeta en la que estaba. Si se
/// borró varias veces, lo último.
pub fn find(path: &Path) -> Option<Trashed> {
    let uid = unsafe { libc::getuid() };
    let full = real(path);
    let mut bins = vec![(trash_dir(), None)];
    for top in full.ancestors().skip(1) {
        bins.push((top.join(format!(".Trash-{uid}")), Some(top.to_path_buf())));
        bins.push((top.join(".Trash").join(uid.to_string()), Some(top.to_path_buf())));
    }
    find_in(&bins, &[path.to_path_buf(), full])
}

fn find_in(bins: &[(PathBuf, Option<PathBuf>)], wanted: &[PathBuf]) -> Option<Trashed> {
    let mut best: Option<(String, Trashed)> = None;
    for (bin, top) in bins {
        for e in std::fs::read_dir(bin.join("info")).into_iter().flatten().flatten() {
            let info = e.path();
            if info.extension().is_none_or(|x| x != "trashinfo") {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&info) else { continue };
            let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)).unwrap_or("").trim().to_string();
            let p = decode_path(&get("Path="));
            let from = match top {
                // En los demás discos la ruta es relativa a su raíz.
                Some(t) => t.join(&p),
                None => p,
            };
            let Some(rest) = wanted.iter().find_map(|w| w.strip_prefix(&from).ok()) else { continue };
            let item = bin.join("files").join(info.file_stem().unwrap_or_default());
            let found = if rest.as_os_str().is_empty() { item.is_file() } else { item.join(rest).is_file() };
            let when = get("DeletionDate=");
            if from.is_absolute() && found && best.as_ref().is_none_or(|b| b.0 < when) {
                best = Some((when, Trashed { item, info, from }));
            }
        }
    }
    best.map(|b| b.1)
}

/// Lo devuelve a donde estaba, sin pisar nada.
pub fn restore(path: &Path) -> Result<(), String> {
    let t = find(path).ok_or_else(|| tr!("Ya no está en la papelera."))?;
    put_back(&t)
}

fn put_back(t: &Trashed) -> Result<(), String> {
    let shown = t.from.display();
    if t.from.symlink_metadata().is_ok() {
        return Err(tr!("{shown}: ya hay algo con ese nombre. Recupéralo desde la papelera.", shown = shown));
    }
    if let Some(d) = t.from.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    std::fs::rename(&t.item, &t.from).map_err(|e| format!("{shown}: {e}"))?;
    let _ = std::fs::remove_file(&t.info);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_recupera_de_la_papelera() {
        let dir = std::env::temp_dir().join(format!("ls-untrash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let app = dir.join("Mis cosas/Handy/Handy.AppImage");
        std::fs::create_dir_all(app.parent().unwrap()).unwrap();
        std::fs::write(&app, b"1").unwrap();
        let bin = dir.join("Trash");
        // Se borra la carpeta entera, no solo el archivo.
        trash_into(&bin, app.parent().unwrap()).unwrap();
        let bins = [(bin.clone(), None)];
        assert!(find_in(&bins, &[dir.join("Mis cosas/Handy/Otra.AppImage")]).is_none());
        let t = find_in(&bins, std::slice::from_ref(&app)).unwrap();
        std::fs::create_dir_all(app.parent().unwrap()).unwrap();
        assert!(put_back(&t).is_err(), "no pisa lo que haya");
        std::fs::remove_dir(app.parent().unwrap()).unwrap();
        put_back(&t).unwrap();
        assert!(app.is_file() && std::fs::read_dir(bin.join("info")).unwrap().count() == 0);
        // En otro disco la ruta es relativa a su raíz.
        let bin = dir.join(".Trash-7");
        trash_into(&bin, &app).unwrap();
        std::fs::write(bin.join("info/Handy.AppImage.trashinfo"), "[Trash Info]\nPath=Mis%20cosas/Handy/Handy.AppImage\nDeletionDate=2026-12-20T00:00:00\n").unwrap();
        assert_eq!(find_in(&[(bin, Some(dir.clone()))], std::slice::from_ref(&app)).unwrap().from, app);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rutas_codificadas() {
        assert_eq!(encode_path(Path::new("/home/a/Mis apps/ñ.AppImage")), "/home/a/Mis%20apps/%C3%B1.AppImage");
    }

    #[test]
    fn a_la_papelera_sin_pisar_nada() {
        let dir = std::env::temp_dir().join(format!("ls-trash-{}", std::process::id()));
        let base = dir.join("Trash");
        std::fs::create_dir_all(dir.join("app/sub")).unwrap();
        std::fs::write(dir.join("app/sub/x"), b"1").unwrap();
        std::fs::write(dir.join("Tool.AppImage"), b"a").unwrap();
        trash_into(&base, &dir.join("Tool.AppImage")).unwrap();
        std::fs::write(dir.join("Tool.AppImage"), b"b").unwrap();
        trash_into(&base, &dir.join("Tool.AppImage")).unwrap();
        trash_into(&base, &dir.join("app")).unwrap();
        assert!(!dir.join("Tool.AppImage").exists() && !dir.join("app").exists());
        assert_eq!(std::fs::read(base.join("files/Tool.AppImage")).unwrap(), b"a");
        assert_eq!(std::fs::read(base.join("files/Tool.AppImage.1")).unwrap(), b"b");
        assert!(base.join("files/app/sub/x").exists());
        let info = std::fs::read_to_string(base.join("info/Tool.AppImage.1.trashinfo")).unwrap();
        assert!(info.starts_with("[Trash Info]\nPath=/") && info.contains("Tool.AppImage\nDeletionDate=20"), "{info}");
        assert!(trash_into(&base, &dir.join("no-existe")).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
