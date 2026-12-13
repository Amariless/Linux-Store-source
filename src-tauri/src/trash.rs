//! Papelera del escritorio (especificación de freedesktop.org, la misma que
//! usan Dolphin y Nautilus): lo que se borra se puede recuperar desde allí.
//! Solo la papelera de tu carpeta personal y sin copiar entre discos: si algo
//! está en otro disco, se avisa en vez de borrarlo del todo.

use std::io::Write;
use std::os::unix::ffi::OsStrExt;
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

#[cfg(test)]
mod tests {
    use super::*;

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
