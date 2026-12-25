//! Los juegos instalados. butler los descarga y los pone al día, pero la lista,
//! el lanzador y el icono son de aquí: abrir y quitar un juego no necesita ni
//! butler, ni cuenta, ni internet.
//!
//! En ~/.local/share/linux-store/itch/:
//!   juegos.json     la lista
//!   juegos/         los archivos de cada juego
//!   datos/N/        la carpeta personal del juego N (sus partidas)
//!   fichas/N        lo que lee lanzar.sh para abrirlo
//!   registros/N.log lo que escribió la última vez

use crate::keep::Hold;
use super::butler::{self, base};
use super::problema::{Kind, Problem};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Target {
    pub name: String,
    pub program: String,
    pub args: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Game {
    /// El número del juego en itch.io.
    pub id: i64,
    pub url: String,
    pub title: String,
    pub author: String,
    /// Portada guardada en el equipo.
    pub cover: Option<String>,
    pub folder: String,
    /// Lo que se puede abrir; `target`, lo elegido.
    pub targets: Vec<Target>,
    pub target: usize,
    pub version: String,
    /// Archivo de itch.io del que salió.
    pub file: String,
    pub size: u64,
    pub isolated: bool,
    pub network: bool,
    /// Cómo lo llama butler.
    pub cave: String,
}

static LOCK: Mutex<()> = Mutex::new(());

fn list_path() -> PathBuf {
    base().join("juegos.json")
}

pub fn all() -> Vec<Game> {
    crate::keep::load_list(&list_path())
}

pub fn get(id: i64) -> Option<Game> {
    all().into_iter().find(|g| g.id == id)
}

fn change<T>(f: impl FnOnce(&mut Vec<Game>) -> T) -> Result<T, Problem> {
    let _g = LOCK.hold();
    let mut v = all();
    let r = f(&mut v);
    v.sort_by_key(|g| g.title.to_lowercase());
    crate::keep::save_list(&list_path(), &v)?;
    Ok(r)
}

/// Carpeta de los juegos.
pub fn dir() -> PathBuf {
    let d = base().join("juegos");
    let _ = std::fs::create_dir_all(&d);
    d
}

/// ¿Es la carpeta de un juego, y no otra cosa? Antes de borrar nada.
fn ours(folder: &Path) -> bool {
    matches!((folder.canonicalize(), dir().canonicalize()), (Ok(f), Ok(d)) if f.parent() == Some(d.as_path()) && f.file_name().is_some_and(|n| n != "downloads"))
}

pub fn delete_folder(folder: &Path) -> Result<(), Problem> {
    if folder.exists() {
        if !ours(folder) {
            return Err(Problem::new(Kind::Other, tr!("Esa carpeta no es la de un juego de itch.io: no se toca.")).with(folder.display()));
        }
        wipe(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    }
    Ok(())
}

/// Borra una carpeta, aunque traiga dentro otras de solo lectura: hay juegos
/// empaquetados así, y no se podían quitar.
fn wipe(p: &Path) -> std::io::Result<()> {
    fn open(p: &Path) {
        if std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir()) {
            let _ = std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o700));
            std::fs::read_dir(p).into_iter().flatten().flatten().for_each(|e| open(&e.path()));
        }
    }
    match std::fs::remove_dir_all(p) {
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            open(p);
            std::fs::remove_dir_all(p)
        }
        r => r,
    }
}

// ---------- Lo que se queda a medias ----------

fn marks() -> PathBuf {
    base().join("a-medias")
}

/// Se está instalando o actualizando un juego. El archivo está cogido mientras
/// dura: si la tienda se cierra de golpe se suelta solo, y la próxima vez se
/// sabe qué quedó a medias. Dentro: si ya se han tocado sus archivos, su
/// carpeta, la de lo descargado y cómo lo llama butler.
pub struct Mark {
    file: std::fs::File,
    path: PathBuf,
    rest: String,
}

/// Coge el archivo, si nadie más lo tiene.
fn hold(f: &std::fs::File, wait: bool) -> bool {
    use std::os::fd::AsRawFd;
    // SAFETY: el descriptor es de `f`, que sigue abierto.
    unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | if wait { 0 } else { libc::LOCK_NB }) == 0 }
}

impl Mark {
    pub fn start(id: i64, folder: &Path, staging: &Path, cave: &str) -> Result<Mark, Problem> {
        use std::os::unix::fs::MetadataExt;
        std::fs::create_dir_all(marks()).map_err(|e| e.to_string())?;
        let path = marks().join(id.to_string());
        loop {
            let file = std::fs::File::options().create(true).truncate(false).read(true).write(true).open(&path).map_err(|e| e.to_string())?;
            hold(&file, true);
            // Mientras se esperaba, otro pudo terminar y borrarlo.
            if matches!((file.metadata(), std::fs::metadata(&path)), (Ok(a), Ok(b)) if a.ino() == b.ino()) {
                let m = Mark { file, path, rest: format!("{}\n{}\n{cave}\n", folder.display(), staging.display()) };
                m.write("0")?;
                return Ok(m);
            }
        }
    }
    fn write(&self, touched: &str) -> Result<(), Problem> {
        use std::os::unix::fs::FileExt;
        let t = format!("{touched}\n{}", self.rest);
        self.file.write_all_at(t.as_bytes(), 0).and_then(|_| self.file.set_len(t.len() as u64)).and_then(|_| self.file.sync_all()).map_err(|e| e.to_string().into())
    }
    /// Desde aquí cambian los archivos del juego.
    pub fn touch(&self) -> Result<(), Problem> {
        self.write("1")
    }
    /// Ha acabado, bien o sin dejar nada.
    pub fn done(self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// ¿Se cortó cuando ya se habían tocado sus archivos?
pub fn half(id: i64) -> bool {
    std::fs::File::open(marks().join(id.to_string())).is_ok_and(|mut f| {
        let mut t = String::new();
        hold(&f, false) && std::io::Read::read_to_string(&mut f, &mut t).is_ok() && t.starts_with('1')
    })
}

/// Quita lo que dejaron las instalaciones que se cortaron. De un juego que ya
/// estaba no se toca nada más que lo descargado: se arregla actualizándolo.
/// `known`: solo los que ya estaban, o solo los demás. Los primeros van antes de
/// hacer la lista: mientras se miran, `half` los daría por ocupados.
pub fn tidy(known: bool) {
    for e in std::fs::read_dir(marks()).into_iter().flatten().flatten() {
        let path = e.path();
        let Some(id) = e.file_name().to_str().and_then(|n| n.parse::<i64>().ok()) else { continue };
        if all().iter().any(|g| g.id == id) != known {
            continue;
        }
        let Ok(f) = std::fs::File::open(&path) else { continue };
        if !hold(&f, false) {
            continue;
        }
        let t = std::fs::read_to_string(&path).unwrap_or_default();
        let l: Vec<&str> = t.lines().collect();
        let [touched, folder, staging, cave] = l[..] else {
            let _ = std::fs::remove_file(&path);
            continue;
        };
        let staging = Path::new(staging);
        if staging.parent().and_then(|p| p.canonicalize().ok()).is_some_and(|p| dir().join("downloads").canonicalize().is_ok_and(|d| p == d)) {
            let _ = wipe(staging);
        } else {
            let _ = delete_folder(staging);
        }
        let mine = all();
        if mine.iter().any(|g| g.id == id) {
            if touched == "0" {
                let _ = std::fs::remove_file(&path);
            }
            continue;
        }
        let folder = Path::new(folder);
        if mine.iter().any(|g| Path::new(&g.folder) == folder) {
            continue;
        }
        crate::note!("[itch] se quita una instalación que se quedó a medias: {}", folder.display());
        if butler::installed().is_some() && !cave.is_empty() {
            let _ = butler::call("Uninstall.Perform", json!({ "caveId": cave }));
        }
        if delete_folder(folder).is_ok() {
            let _ = std::fs::remove_file(&path);
        }
    }
}

pub fn folder_size(p: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(p) else { return 0 };
    rd.flatten().map(|e| e.metadata().map_or(0, |m| if m.is_dir() { folder_size(&e.path()) } else { m.len() })).sum()
}

pub fn data_dir(id: i64) -> PathBuf {
    base().join("datos").join(id.to_string())
}

// ---------- Abrir ----------

/// Lo que se puede abrir, de lo que ha encontrado butler (Launch.GetTargets):
/// solo programas y guiones de Linux que estén dentro de la carpeta del juego.
pub fn targets(v: &Value, folder: &Path) -> Vec<Target> {
    let Ok(root) = folder.canonicalize() else { return vec![] };
    let mut out: Vec<Target> = vec![];
    for t in v["targets"].as_array().into_iter().flatten() {
        let s = &t["strategy"];
        if s["strategy"] != "native" || !matches!(s["candidate"]["flavor"].as_str(), Some("linux" | "script")) {
            continue;
        }
        let Some(p) = s["fullTargetPath"].as_str().and_then(|p| Path::new(p).canonicalize().ok()).filter(|p| p.starts_with(&root) && p.is_file()) else { continue };
        let Some(program) = p.to_str().filter(|p| !p.contains('\n')) else { continue };
        let args: Vec<String> = t["action"]["args"].as_array().into_iter().flatten().filter_map(|a| a.as_str()).map(String::from).collect();
        if args.iter().any(|a| a.contains('\n')) || out.iter().any(|x| x.program == program && x.args == args) {
            continue;
        }
        let name = t["action"]["name"].as_str().filter(|n| !n.is_empty() && n.len() < 80).map(|n| n.split(" (").next().unwrap_or(n).to_string());
        out.push(Target { name: name.unwrap_or_else(|| p.file_name().unwrap_or_default().to_string_lossy().into()), program: program.into(), args });
    }
    out
}

fn safe_line(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).collect()
}

/// Un valor de Exec= entre comillas (especificación de los .desktop).
fn exec_quote(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' | '`' | '$' => o.push_str(&format!("\\\\{c}")),
            '\\' => o.push_str("\\\\\\\\"),
            '%' => o.push_str("%%"),
            c => o.push(c),
        }
    }
    o + "\""
}

pub fn launcher_path(id: i64) -> PathBuf {
    crate::paths::data_home().join("applications").join(format!("{LAUNCHER}{id}.desktop"))
}

/// Cómo empiezan los lanzadores de estos juegos en el menú.
pub const LAUNCHER: &str = "linux-store-itch-";

/// Escribe lo que hace falta para abrirlo: la ficha, el lanzador fijo y la
/// entrada del menú.
fn write_launcher(g: &Game) -> Result<(), Problem> {
    let b = base();
    let script = b.join("lanzar.sh");
    crate::appimage::write_atomic(&script, include_bytes!("lanzar.sh"), 0o755)?;
    let card = b.join("fichas").join(g.id.to_string());
    let Some(t) = g.targets.get(g.target) else {
        let _ = std::fs::remove_file(&card);
        let _ = std::fs::remove_file(launcher_path(g.id));
        return Ok(());
    };
    let work = Path::new(&t.program).parent().unwrap_or(Path::new(&g.folder)).to_string_lossy().to_string();
    let bit = |b: bool| if b { "1" } else { "0" }.to_string();
    let mut lines = vec![g.folder.clone(), work, t.program.clone(), bit(g.isolated), bit(g.network)];
    lines.extend(t.args.clone());
    if lines.iter().any(|l| l.contains('\n')) {
        return Err(tr!("Ruta no válida").into());
    }
    crate::appimage::write_atomic(&card, (lines.join("\n") + "\n").as_bytes(), 0o600)?;
    if let Ok(m) = std::fs::metadata(&t.program) {
        // Hay autores que suben el programa sin permiso para abrirse.
        let _ = std::fs::set_permissions(&t.program, std::fs::Permissions::from_mode(m.permissions().mode() | 0o100));
    }
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName={}\nComment={}\nExec={} {}\nIcon={}\nCategories=Game;\nTerminal=false\n",
        safe_line(&g.title).replace('\\', "\\\\"),
        safe_line(&tr!("Juego de itch.io, de {author}", author = g.author)).replace('\\', "\\\\"),
        exec_quote(&script.to_string_lossy()),
        g.id,
        g.cover.as_deref().map_or("applications-games".into(), safe_line),
    );
    crate::appimage::write_atomic(&launcher_path(g.id), entry.as_bytes(), 0o644)?;
    Ok(())
}

pub fn save(g: Game) -> Result<(), Problem> {
    write_launcher(&g)?;
    change(|v| {
        v.retain(|x| x.id != g.id);
        v.push(g);
    })
}

/// El proceso de un juego abierto.
pub fn running(id: i64) -> bool {
    let Ok(pid) = std::fs::read_to_string(base().join("registros").join(format!("{id}.pid"))) else { return false };
    let Ok(pid) = pid.trim().parse::<u32>() else { return false };
    let cmd = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
    // El número puede ser ya de otro programa.
    let folder = get(id).map(|g| g.folder).unwrap_or_default();
    !folder.is_empty() && String::from_utf8_lossy(&cmd).contains(&folder)
}

/// ¿Deja este equipo aislar programas? (bubblewrap, el mismo que usa Flatpak.)
pub fn can_isolate() -> bool {
    static C: OnceLock<bool> = OnceLock::new();
    *C.get_or_init(|| {
        crate::exec::system_bin("bwrap").is_some_and(|b| Command::new(b).args(["--ro-bind", "/", "/", "true"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success()))
    })
}

fn log_tail(id: i64) -> String {
    let b = std::fs::read(base().join("registros").join(format!("{id}.log"))).unwrap_or_default();
    let t = String::from_utf8_lossy(&b[b.len().saturating_sub(4000)..]).into_owned();
    let l: Vec<&str> = t.lines().filter(|l| !l.trim().is_empty()).collect();
    l[l.len().saturating_sub(6)..].join("\n")
}

/// Lo abre y mira unos segundos si se cierra solo.
pub fn play(id: i64) -> Result<(), Problem> {
    let g = get(id).ok_or_else(|| tr!("Ese juego ya no está instalado."))?;
    let t = g.targets.get(g.target).ok_or_else(|| Problem::new(Kind::Game, tr!("No se ha encontrado qué programa abrir. Mira en su carpeta: puede traer instrucciones.")))?;
    if !Path::new(&t.program).is_file() {
        return Err(Problem::new(Kind::Game, tr!("Faltan los archivos del juego. Desinstálalo y vuelve a instalarlo.")).with(&t.program));
    }
    if running(id) {
        return Err(tr!("«{name}» ya está abierto.", name = g.title).into());
    }
    // Por si la app se ha actualizado y el lanzador es otro.
    write_launcher(&g)?;
    let mut c = Command::new(base().join("lanzar.sh"));
    c.arg(id.to_string()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    crate::launch::without_appimage(&mut c);
    {
        use std::os::unix::process::CommandExt;
        c.process_group(0);
    }
    let mut child = c.spawn().map_err(|e| tr!("No se pudo abrir la app: {e}", e = e))?;
    let until = Instant::now() + Duration::from_secs(4);
    while Instant::now() < until {
        match child.try_wait() {
            Ok(Some(s)) if s.success() => return Ok(()),
            Ok(Some(s)) => {
                return Err(match s.code() {
                    Some(77) => Problem::new(Kind::Other, tr!("Este equipo no permite aislar programas (hace falta bubblewrap). Puedes abrirlo sin aislar desde sus opciones, si confías en el autor.")),
                    _ => Problem::new(Kind::Game, tr!("«{name}» se ha cerrado nada más abrirse.", name = g.title)).with(log_tail(id)),
                });
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(e) => return Err(e.to_string().into()),
        }
    }
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Lo quita. Las partidas (su carpeta personal) solo si se pide.
pub fn remove(id: i64, data: bool) -> Result<(), Problem> {
    let g = get(id).ok_or_else(|| tr!("Ese juego ya no está instalado."))?;
    if running(id) {
        return Err(tr!("«{name}» está abierto: ciérralo antes.", name = g.title).into());
    }
    // Que butler lo sepa, si puede. Si no puede, se quita igual.
    if butler::installed().is_some() && !g.cave.is_empty() {
        let _ = butler::call("Uninstall.Perform", json!({ "caveId": g.cave }));
    }
    delete_folder(Path::new(&g.folder))?;
    let b = base();
    for p in [marks().join(id.to_string()), b.join("fichas").join(id.to_string()), launcher_path(id), b.join("registros").join(format!("{id}.log")), b.join("registros").join(format!("{id}.pid"))] {
        let _ = std::fs::remove_file(p);
    }
    if let Some(c) = g.cover.map(PathBuf::from).filter(|c| c.starts_with(b.join("portadas"))) {
        let _ = std::fs::remove_file(c);
    }
    if data {
        let _ = wipe(&data_dir(id));
    }
    change(|v| v.retain(|x| x.id != id))
}

/// Guarda la portada junto al juego: es el icono del menú.
pub fn save_cover(id: i64, url: &str) -> Option<String> {
    let (b, _) = crate::http::get_image(url).ok()?;
    let ext = match crate::media::sniff(&b) {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/webp" => "webp",
        _ => return None,
    };
    let p = base().join("portadas").join(format!("{id}.{ext}"));
    crate::appimage::write_atomic(&p, &b, 0o644).ok()?;
    p.to_str().map(String::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lo_que_se_puede_abrir() {
        let dir = std::env::temp_dir().join(format!("ls-itch-{}", std::process::id()));
        let g = dir.join("juego");
        std::fs::create_dir_all(&g).unwrap();
        std::fs::write(g.join("a"), "").unwrap();
        std::fs::write(dir.join("fuera"), "").unwrap();
        let t = |p: &str, flavor: &str, strategy: &str| json!({"action": {"name": format!("{p} (1 MB)")}, "strategy": {"strategy": strategy, "fullTargetPath": g.join(p), "candidate": {"flavor": flavor}}});
        let v = json!({"targets": [t("a", "linux", "native"), t("a", "linux", "native"), t("../fuera", "linux", "native"), t("no-esta", "linux", "native"), t("a", "windows", "native"), t("a", "html", "html"), {"raro": 1}]});
        let r = targets(&v, &g);
        assert_eq!(r.len(), 1, "{r:?}");
        assert_eq!(r[0].name, "a");
        assert!(targets(&json!({}), &g).is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn comillas() {
        assert_eq!(exec_quote("/a b/c"), "\"/a b/c\"");
        assert_eq!(exec_quote("/a$b%\"`"), "\"/a\\\\$b%%\\\\\"\\\\`\"");
    }
}
