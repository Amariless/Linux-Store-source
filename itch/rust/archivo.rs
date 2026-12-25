//! Instala un juego desde un archivo descargado en la versión web
//! (ventana.rs): sin butler, sin cuenta y sin la API de itch.io. Es lo que queda
//! si algún día deja de servir todo lo demás.
//!
//! Lo descomprimen los programas del sistema (tar, unzip, bsdtar), siempre con
//! los mismos argumentos y, si se puede, encerrados con bubblewrap: solo pueden
//! escribir en la carpeta nueva. Después se abre como los demás juegos.

use super::juegos::{self, Game, Target};
use super::problema::{Kind, Problem};
use super::{web, Emit, Reporter, Task};
use crate::exec::system_bin;
use crate::jobs::JobKind;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pack {
    Zip,
    Tar,
    /// 7z y rar: solo con bsdtar.
    Other,
    /// El programa tal cual, o un AppImage.
    Program,
}

/// Qué es, por lo que lleva dentro y no por su nombre.
pub fn pack(path: &Path) -> Option<Pack> {
    let mut b = vec![];
    std::fs::File::open(path).ok()?.take(512).read_to_end(&mut b).ok()?;
    let is = |m: &[u8]| b.starts_with(m);
    if is(b"PK\x03\x04") {
        Some(Pack::Zip)
    } else if is(b"\x1f\x8b") || is(b"BZh") || is(b"\xfd7zXZ") || is(b"\x28\xb5\x2f\xfd") || b.get(257..262) == Some(b"ustar") {
        Some(Pack::Tar)
    } else if is(b"7z\xbc\xaf\x27\x1c") || is(b"Rar!") {
        Some(Pack::Other)
    } else {
        runs_here(&b).then_some(Pack::Program)
    }
}

/// Un programa de Linux para este procesador.
fn runs_here(b: &[u8]) -> bool {
    let machine = b.get(18..20).map(|m| u16::from_le_bytes([m[0], m[1]]));
    b.starts_with(b"\x7fELF")
        && match std::env::consts::ARCH {
            "x86_64" => matches!(machine, Some(62 | 3)),
            "aarch64" => machine == Some(183),
            _ => false,
        }
}

/// Con qué se descomprime.
fn tool(p: Pack, file: &str, to: &str) -> Option<Vec<String>> {
    let v = |bin: String, args: &[&str]| Some(std::iter::once(bin).chain(args.iter().map(|a| a.to_string())).collect());
    let bsd = |b: String| v(b, &["--no-same-owner", "--no-same-permissions", "-xf", file, "-C", to]);
    match p {
        Pack::Zip => system_bin("unzip").and_then(|b| v(b, &["-q", "-o", file, "-d", to])).or_else(|| system_bin("bsdtar").and_then(bsd)).or_else(|| system_bin("python3").and_then(|b| v(b, &["-I", "-m", "zipfile", "-e", file, to]))),
        Pack::Tar => system_bin("tar").and_then(bsd),
        Pack::Other => system_bin("bsdtar").and_then(bsd),
        Pack::Program => None,
    }
}

fn extract(task: &Task, p: Pack, file: &Path, to: &Path) -> Result<(), Problem> {
    let bad = || Problem::new(Kind::Game, tr!("El archivo del juego está dañado o en un formato que no se puede abrir."));
    // unzip entiende [ ] y * en el nombre: se le da uno sin nada raro.
    let link = to.with_extension("archivo");
    let _ = std::fs::remove_file(&link);
    std::os::unix::fs::symlink(file, &link).map_err(|e| e.to_string())?;
    let (l, t) = (link.to_string_lossy().to_string(), to.to_string_lossy().to_string());
    let args = tool(p, &l, &t).ok_or_else(|| bad().with(tr!("Falta el programa para descomprimirlo (unzip, tar o bsdtar).")));
    let r = args.and_then(|args| {
        let mut all = vec![];
        if let Some(b) = system_bin("bwrap").filter(|_| juegos::can_isolate()) {
            all.extend([b.as_str(), "--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc", "--bind", &t, &t, "--unshare-all", "--die-with-parent", "--"].map(String::from));
        }
        all.extend(args);
        let mut c = Command::new(&all[0]);
        c.args(&all[1..]).env("LC_ALL", "C.UTF-8").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        crate::launch::without_appimage(&mut c);
        let mut child = c.spawn().map_err(|e| e.to_string())?;
        let status = loop {
            if task.cancelled.load(Ordering::SeqCst) {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Problem::new(Kind::Cancelled, String::new()));
            }
            match child.try_wait().map_err(|e| e.to_string())? {
                Some(s) => break s,
                None => std::thread::sleep(Duration::from_millis(100)),
            }
        };
        // unzip sale con 1 si solo eran avisos.
        if status.success() || p == Pack::Zip && status.code() == Some(1) { Ok(()) } else { Err(bad().with(status)) }
    });
    let _ = std::fs::remove_file(&link);
    r
}

/// Los programas que hay dentro, el que más pinta tiene de ser el juego primero.
fn find(root: &Path, title: &str) -> Vec<Target> {
    fn walk(dir: &Path, depth: usize, out: &mut Vec<(usize, PathBuf, u64)>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            // Los enlaces no se siguen: podrían salir de la carpeta.
            match e.file_type() {
                Ok(t) if t.is_dir() && depth < 5 => walk(&e.path(), depth + 1, out),
                Ok(t) if t.is_file() => out.push((depth, e.path(), e.metadata().map_or(0, |m| m.len()))),
                _ => {}
            }
        }
    }
    const NOT_IT: &[&str] = &["crash", "sandbox", "helper", "install", "update", "xdg-", "python", "ffmpeg", "server", "editor"];
    let letters = |s: &str| s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let title = letters(title);
    let mut all = vec![];
    walk(root, 0, &mut all);
    let mut v: Vec<_> = all
        .into_iter()
        .filter_map(|(depth, path, size)| {
            let name = path.file_name()?.to_str()?.to_string();
            let low = name.to_lowercase();
            let mut b = vec![];
            std::fs::File::open(&path).ok()?.take(64).read_to_end(&mut b).ok()?;
            let program = runs_here(&b) && !low.ends_with(".so") && !low.contains(".so.") && !low.ends_with(".o") && !low.ends_with(".node");
            let script = b.starts_with(b"#!") && (low.ends_with(".sh") || !low.contains('.'));
            if !program && !script || path.to_str()?.contains('\n') {
                return None;
            }
            let own = letters(name.split('.').next().unwrap_or(""));
            let like = own.len() > 2 && (title.contains(&own) || own.contains(&title));
            Some(((NOT_IT.iter().any(|n| low.contains(n)), depth, !like, !program, u64::MAX - size), Target { name, program: path.to_string_lossy().into(), args: vec![] }))
        })
        .collect();
    v.sort_by_key(|t| t.0);
    v.into_iter().map(|t| t.1).take(12).collect()
}

/// Pasa lo nuevo encima de lo que había: lo que el juego guardó en su carpeta
/// se queda.
fn merge(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)?.flatten() {
        let dest = to.join(e.file_name());
        let old = std::fs::symlink_metadata(&dest).ok().map(|m| m.is_dir());
        if e.file_type()?.is_dir() && old == Some(true) {
            merge(&e.path(), &dest)?;
            continue;
        }
        match old {
            Some(true) => std::fs::remove_dir_all(&dest)?,
            Some(false) => std::fs::remove_file(&dest)?,
            None => {}
        }
        std::fs::rename(e.path(), dest)?;
    }
    Ok(())
}

/// Lo que se sabe del juego. Si su página ya no se entiende, sale de la
/// dirección: un número propio (mayor que los de itch.io) y el nombre.
fn about(url: &str) -> web::Page {
    web::page(url).unwrap_or_else(|_| {
        let h = sha1_smol::Sha1::from(url).digest().bytes();
        let id = (1i64 << 52) | h[..6].iter().fold(0i64, |n, b| n << 8 | *b as i64);
        let name = url.rsplit('/').next().unwrap_or("").replace(['-', '_'], " ");
        let mut c = name.chars();
        let title = c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_else(|| "?".into());
        let author = crate::http::https_host(url).and_then(|h| h.split('.').next().map(String::from)).unwrap_or_default();
        web::Page { id, url: url.into(), title, author, ..Default::default() }
    })
}

fn work(task: &Task, r: &mut Reporter, file: &Path, p: Pack, page: web::Page) -> Result<(), Problem> {
    r.ev.phase = Some(tr!("Instalando"));
    r.send(None);
    let old = juegos::get(page.id);
    let tmp = juegos::dir().join(format!(".web-{}", page.id));
    let folder = old.as_ref().map_or_else(|| juegos::dir().join(format!("web-{}", page.id)), |o| PathBuf::from(&o.folder));
    let (mark, update) = (juegos::Mark::start(page.id, &folder, &tmp, "")?, old.is_some());
    let mut touched = false;
    juegos::delete_folder(&tmp)?;
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let res = (|| {
        let name = file.file_name().unwrap_or_default().to_string_lossy().to_string();
        if p == Pack::Program {
            std::fs::copy(file, tmp.join(&name)).map_err(|e| e.to_string())?;
        } else {
            extract(task, p, file, &tmp)?;
        }
        if find(&tmp, &page.title).is_empty() {
            return Err(Problem::new(Kind::Game, tr!("Dentro no hay ningún programa para Linux. ¿Seguro que era el archivo de Linux?")));
        }
        mark.touch()?;
        touched = true;
        merge(&tmp, &folder).map_err(|e| e.to_string())?;
        let targets = find(&folder, &page.title);
        let was = old.as_ref().and_then(|o| o.targets.get(o.target)).map(|t| t.name.clone());
        let o = old.unwrap_or(Game { isolated: juegos::can_isolate(), network: true, ..Default::default() });
        juegos::save(Game {
            id: page.id,
            size: juegos::folder_size(&folder),
            folder: folder.to_string_lossy().into(),
            target: was.and_then(|w| targets.iter().position(|t| t.name == w)).unwrap_or(0),
            targets,
            version: String::new(),
            file: name,
            cover: page.cover.as_deref().and_then(|c| juegos::save_cover(page.id, c)).or(o.cover),
            url: page.url,
            title: page.title,
            author: page.author,
            isolated: o.isolated,
            network: o.network,
            cave: String::new(),
        })
    })();
    let _ = juegos::delete_folder(&tmp);
    // Si se cortó al cambiar los archivos de uno que ya estaba, queda dicho.
    if res.is_ok() || !touched || !update && juegos::delete_folder(&folder).is_ok() {
        mark.done();
    }
    res
}

/// Pone en la cola la instalación de `file`, descargado de la página `url`.
/// Devuelve el nombre del juego.
pub fn install(emit: Emit, done: impl FnOnce() + Send + 'static, file: PathBuf, url: &str) -> Result<String, Problem> {
    let p = pack(&file).ok_or_else(|| Problem::new(Kind::Game, tr!("Este archivo no es un juego para Linux que se pueda instalar.")))?;
    let page = about(url);
    if let Some(g) = juegos::get(page.id) {
        if !g.cave.is_empty() {
            return Err(tr!("«{name}» ya está instalado.", name = g.title).into());
        }
        if juegos::running(g.id) {
            return Err(tr!("«{name}» está abierto: ciérralo antes.", name = g.title).into());
        }
    }
    let title = page.title.clone();
    super::enqueue(emit, JobKind::Install, page.id, title.clone(), move |t, r| work(t, r, &file, p, page), done)?;
    Ok(title)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn elf(machine: u16) -> Vec<u8> {
        let mut b = vec![0u8; 64];
        b[..4].copy_from_slice(b"\x7fELF");
        b[18..20].copy_from_slice(&machine.to_le_bytes());
        b
    }

    #[test]
    fn descomprime_elige_y_conserva() {
        let d = std::env::temp_dir().join(format!("ls-web-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let src = d.join("src/Mi juego");
        std::fs::create_dir_all(src.join("lib")).unwrap();
        let mine = if cfg!(target_arch = "x86_64") { 62 } else { 183 };
        for (n, b) in [("MiJuego.x86_64", elf(mine)), ("crashpad_handler", elf(mine)), ("lib/libx.so.1", elf(mine)), ("otro", elf(8)), ("LEEME.txt", b"hola".to_vec()), ("run.sh", b"#!/bin/sh\n".to_vec())] {
            std::fs::write(src.join(n), b).unwrap();
        }
        // Un nombre que unzip tomaría por un patrón.
        let tar = d.join("a [1] *.tar.gz");
        assert!(Command::new("tar").arg("-czf").arg(&tar).arg("-C").arg(d.join("src")).arg("Mi juego").status().unwrap().success());
        assert_eq!(pack(&tar), Some(Pack::Tar));
        let to = d.join("to");
        std::fs::create_dir_all(&to).unwrap();
        extract(&Task::default(), Pack::Tar, &tar, &to).unwrap();
        assert!(!d.join("to.archivo").exists());
        assert_eq!(find(&to, "Mi Juego").iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["MiJuego.x86_64", "run.sh", "crashpad_handler"]);
        let had = d.join("had");
        std::fs::create_dir_all(had.join("Mi juego")).unwrap();
        std::fs::write(had.join("Mi juego/partida.sav"), "1").unwrap();
        std::fs::write(had.join("Mi juego/LEEME.txt"), "viejo").unwrap();
        merge(&to, &had).unwrap();
        assert_eq!(std::fs::read_to_string(had.join("Mi juego/partida.sav")).unwrap(), "1");
        assert_eq!(std::fs::read_to_string(had.join("Mi juego/LEEME.txt")).unwrap(), "hola");
        // Lo que no es un juego.
        std::fs::write(d.join("malo.zip"), b"PK\x03\x04basura").unwrap();
        assert_eq!(extract(&Task::default(), Pack::Zip, &d.join("malo.zip"), &to).unwrap_err().kind, Kind::Game);
        assert_eq!(pack(&src.join("LEEME.txt")), None);
        assert_eq!(pack(&src.join("otro")), None, "es de otro procesador");
        std::fs::remove_dir_all(d).unwrap();
    }
}
