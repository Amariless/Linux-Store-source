//! Instalar un AppImage: se lee por dentro (sin ejecutarlo ni montarlo), se
//! mueve a ~/Applications y se le crea un lanzador con su icono, como hacen
//! AppImageLauncher o Gear Lever. El lanzador se escribe con valores fijos y
//! saneados: del `.desktop` que trae solo se copian textos, categorías y
//! tipos de archivo, nunca órdenes.

use crate::keep::Hold;
use crate::squashfs::{Inode, Sqfs};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

#[derive(Serialize, Clone, Debug)]
pub struct AppImageInfo {
    pub path: String,
    pub file_name: String,
    pub size: u64,
    pub sha256: String,
    pub name: String,
    pub summary: String,
    pub version: Option<String>,
    /// Icono extraído (archivo temporal, servido por media://).
    pub icon: Option<String>,
    /// De dónde dice el AppImage que se actualiza («GitHub: autor/repo»).
    pub origin: Option<String>,
    /// Trae una firma incrustada (que no se puede comprobar: no hay una
    /// clave de confianza con la que compararla).
    pub signed: bool,
    /// Dónde quedará.
    pub dest: String,
    /// Otra versión de la misma app que ya tienes (lanzador y ruta).
    pub replaces: Option<(String, String)>,
    /// Este mismo archivo ya está instalado (id del lanzador).
    pub installed_as: Option<String>,
    /// Necesita FUSE 2 para abrirse y no está instalado: (fuente, paquete)
    /// con el que instalarlo, si se sabe.
    pub fuse2: Option<(String, String)>,
}

/// Contenido útil de un AppImage.
struct Parsed {
    desktop: BTreeMap<String, String>,
    desktop_stem: String,
    icon: Option<(Vec<u8>, &'static str)>,
    origin: Option<String>,
    signed: bool,
}

// ---------- Lectura ----------

/// Dónde empieza el SquashFS (justo tras las secciones del runtime ELF),
/// más las secciones que interesan: firma e información de actualización.
fn elf_info(f: &mut std::fs::File) -> Result<(u64, bool, Option<String>), String> {
    let mut h = [0u8; 64];
    f.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    f.read_exact(&mut h).map_err(|_| tr!("No es un AppImage: el archivo es demasiado pequeño."))?;
    if &h[0..4] != b"\x7fELF" || h[5] != 1 {
        return Err(tr!("No es un AppImage (no es un programa de Linux)."));
    }
    if &h[8..11] == b"AI\x01" {
        return Err(tr!("Es un AppImage de tipo 1 (formato antiguo), que no se puede instalar desde aquí."));
    }
    let wide = match h[4] {
        2 => true,
        1 => false,
        _ => return Err(tr!("No es un AppImage.")),
    };
    let rd16 = |o: usize| u16::from_le_bytes([h[o], h[o + 1]]) as u64;
    let (shoff, shentsize, shnum, shstrndx) = if wide {
        (u64::from_le_bytes(h[0x28..0x30].try_into().unwrap()), rd16(0x3A), rd16(0x3C), rd16(0x3E))
    } else {
        (u32::from_le_bytes(h[0x20..0x24].try_into().unwrap()) as u64, rd16(0x2E), rd16(0x30), rd16(0x32))
    };
    let base = shoff + shentsize * shnum;
    // Secciones: nombre → (inicio, tamaño).
    let mut sections = BTreeMap::new();
    if shnum > 0 && shnum < 200 && shentsize >= 40 && shstrndx < shnum {
        let mut tab = vec![0u8; (shentsize * shnum) as usize];
        f.seek(SeekFrom::Start(shoff)).map_err(|e| e.to_string())?;
        if f.read_exact(&mut tab).is_ok() {
            let sec = |i: u64| -> (u32, u64, u64) {
                let s = &tab[(i * shentsize) as usize..];
                let name = u32::from_le_bytes(s[0..4].try_into().unwrap());
                if wide {
                    (name, u64::from_le_bytes(s[0x18..0x20].try_into().unwrap()), u64::from_le_bytes(s[0x20..0x28].try_into().unwrap()))
                } else {
                    (name, u32::from_le_bytes(s[0x10..0x14].try_into().unwrap()) as u64, u32::from_le_bytes(s[0x14..0x18].try_into().unwrap()) as u64)
                }
            };
            let (_, str_off, str_len) = sec(shstrndx);
            let mut names = vec![0u8; str_len.min(64 * 1024) as usize];
            if f.seek(SeekFrom::Start(str_off)).is_ok() && f.read_exact(&mut names).is_ok() {
                for i in 0..shnum {
                    let (n, off, len) = sec(i);
                    let n = names.get(n as usize..).unwrap_or(&[]);
                    let n = String::from_utf8_lossy(&n[..n.iter().position(|&b| b == 0).unwrap_or(n.len())]).into_owned();
                    sections.insert(n, (off, len));
                }
            }
        }
    }
    let mut section = |name: &str| -> Option<Vec<u8>> {
        let (off, len) = *sections.get(name)?;
        let mut v = vec![0u8; len.min(16 * 1024) as usize];
        f.seek(SeekFrom::Start(off)).ok()?;
        f.read_exact(&mut v).ok()?;
        Some(v)
    };
    let signed = section(".sha256_sig").is_some_and(|v| v.iter().any(|&b| b != 0));
    let origin = section(".upd_info").and_then(|v| describe_update_info(&String::from_utf8_lossy(&v)));
    Ok((base, signed, origin))
}

/// Librerías que pide el arranque (runtime) del AppImage: las DT_NEEDED de su
/// sección dinámica. Vacío si es estático (los runtimes nuevos lo son).
pub fn needed_libs(path: &Path) -> Vec<String> {
    (|| -> Option<Vec<String>> {
        let mut f = std::fs::File::open(path).ok()?;
        let mut h = [0u8; 64];
        f.read_exact(&mut h).ok()?;
        if &h[0..4] != b"\x7fELF" || h[5] != 1 {
            return None;
        }
        let wide = h[4] == 2;
        let r16 = |b: &[u8], o: usize| u16::from_le_bytes([b[o], b[o + 1]]) as u64;
        let r32 = |b: &[u8], o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap()) as u64;
        let r64 = |b: &[u8], o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap());
        let (phoff, phent, phnum) = if wide { (r64(&h, 0x20), r16(&h, 0x36), r16(&h, 0x38)) } else { (r32(&h, 0x1C), r16(&h, 0x2A), r16(&h, 0x2C)) };
        if phnum == 0 || phnum > 64 || phent < if wide { 56 } else { 32 } {
            return None;
        }
        let mut ph = vec![0u8; (phent * phnum) as usize];
        f.seek(SeekFrom::Start(phoff)).ok()?;
        f.read_exact(&mut ph).ok()?;
        // (tipo, offset, vaddr, tamaño en archivo)
        let segs: Vec<(u64, u64, u64, u64)> = (0..phnum as usize)
            .map(|i| {
                let s = &ph[i * phent as usize..];
                if wide { (r32(s, 0), r64(s, 8), r64(s, 16), r64(s, 32)) } else { (r32(s, 0), r32(s, 4), r32(s, 8), r32(s, 16)) }
            })
            .collect();
        let &(_, doff, _, dsize) = segs.iter().find(|s| s.0 == 2)?;
        let mut dynamic = vec![0u8; dsize.min(64 * 1024) as usize];
        f.seek(SeekFrom::Start(doff)).ok()?;
        f.read_exact(&mut dynamic).ok()?;
        let ent = if wide { 16 } else { 8 };
        let (mut strtab, mut needed) = (None, vec![]);
        for e in dynamic.chunks_exact(ent) {
            let (tag, val) = if wide { (r64(e, 0), r64(e, 8)) } else { (r32(e, 0), r32(e, 4)) };
            match tag {
                0 => break,
                1 => needed.push(val),
                5 => strtab = Some(val),
                _ => {}
            }
        }
        // La tabla de nombres está en memoria virtual: se pasa a posición en el archivo.
        let st = strtab?;
        let &(_, loff, lvaddr, _) = segs.iter().find(|s| s.0 == 1 && st >= s.2 && st < s.2 + s.3)?;
        let base = st - lvaddr + loff;
        let mut out = vec![];
        for n in needed.into_iter().take(32) {
            let mut buf = [0u8; 128];
            f.seek(SeekFrom::Start(base + n)).ok()?;
            let k = f.read(&mut buf).ok()?;
            let end = buf[..k].iter().position(|&b| b == 0).unwrap_or(k);
            out.push(String::from_utf8_lossy(&buf[..end]).into_owned());
        }
        Some(out)
    })()
    .unwrap_or_default()
}

/// ¿El arranque usa FUSE 2? El runtime clásico carga libfuse.so.2 al abrirse
/// (no figura en sus dependencias, se busca el nombre en el runtime); el
/// runtime nuevo es estático y trae FUSE 3 dentro.
pub fn uses_fuse2(path: &Path) -> bool {
    if needed_libs(path).iter().any(|l| l == "libfuse.so.2") {
        return true;
    }
    let Ok(mut f) = std::fs::File::open(path) else { return false };
    let Ok((base, _, _)) = elf_info(&mut f) else { return false };
    let mut buf = vec![0u8; base.min(4 << 20) as usize];
    f.seek(SeekFrom::Start(0)).is_ok() && f.read_exact(&mut buf).is_ok() && buf.windows(12).any(|w| w == b"libfuse.so.2")
}

/// Para abrirse necesita FUSE 2 (libfuse.so.2) y el sistema no lo tiene.
pub fn fuse2_missing(path: &Path) -> bool {
    !["/usr/lib", "/usr/lib64", "/lib", "/lib64", "/usr/lib/x86_64-linux-gnu", "/lib/x86_64-linux-gnu", "/usr/lib/aarch64-linux-gnu"]
        .iter()
        .any(|d| Path::new(d).join("libfuse.so.2").exists())
        && uses_fuse2(path)
}

/// Paquete que trae FUSE 2 en cada familia de distros.
pub const FUSE2_PACKAGES: &[(&str, &str)] = &[("pacman", "fuse2"), ("apt", "libfuse2t64"), ("apt", "libfuse2"), ("dnf", "fuse-libs"), ("zypper", "libfuse2")];

/// «gh-releases-zsync|autor|repo|latest|App-*.AppImage.zsync» → «GitHub: autor/repo».
pub fn describe_update_info(raw: &str) -> Option<String> {
    let s: String = raw.trim_matches(char::from(0)).trim().chars().filter(|c| !c.is_control()).collect();
    let parts: Vec<&str> = s.split('|').collect();
    let clean = |x: &str| x.chars().filter(|c| c.is_ascii_alphanumeric() || "-_.".contains(*c)).take(60).collect::<String>();
    match parts.as_slice() {
        ["gh-releases-zsync", owner, repo, ..] => Some(format!("GitHub: {}/{}", clean(owner), clean(repo))),
        ["gl-releases-zsync", owner, repo, ..] => Some(format!("GitLab: {}/{}", clean(owner), clean(repo))),
        ["pling-v1-zsync", ..] => Some("Pling / AppImageHub".into()),
        ["zsync", url, ..] => {
            let host = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?.split('/').next()?;
            Some(clean(host)).filter(|h| !h.is_empty())
        }
        _ => None,
    }
}

/// Claves del grupo [Desktop Entry].
fn desktop_keys(text: &str) -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    let mut in_entry = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
        } else if in_entry && !line.starts_with('#') {
            if let Some((k, v)) = line.split_once('=') {
                m.entry(k.trim().to_string()).or_insert_with(|| v.trim().to_string());
            }
        }
    }
    m
}

fn image_kind(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some("png");
    }
    let head = String::from_utf8_lossy(&b[..b.len().min(1024)]);
    let t = head.trim_start_matches('\u{feff}').trim_start();
    ((t.starts_with("<?xml") || t.starts_with("<svg") || t.starts_with("<!--")) && head.contains("<svg") && b.len() < 2 << 20).then_some("svg")
}

fn parse(path: &Path) -> Result<Parsed, String> {
    let mut f = std::fs::File::open(path).map_err(|e| tr!("No se puede abrir: {e}", e = e))?;
    let (base, signed, origin) = elf_info(&mut f)?;
    let mut fs = Sqfs::open(f, base)?;
    let root = fs.root()?;
    let entries = fs.list(&root)?;
    let (dname, dref) = entries.iter().find(|(n, _)| n.ends_with(".desktop")).cloned().ok_or_else(|| tr!("El AppImage no trae un lanzador (.desktop)."))?;
    let dfile = match fs.inode(dref)? {
        Inode::Symlink(t) => fs.lookup(&t)?.ok_or_else(|| tr!("El lanzador del AppImage no se encuentra."))?,
        i => i,
    };
    let text = String::from_utf8_lossy(&fs.read_file(&dfile)?).into_owned();
    let desktop = desktop_keys(&text);
    let icon_name = desktop.get("Icon").filter(|i| !i.contains('/') && !i.is_empty()).cloned();
    let mut cands: Vec<String> = Vec::new();
    if let Some(i) = &icon_name {
        cands.extend([format!("{i}.png"), format!("{i}.svg")]);
    }
    cands.push(".DirIcon".into());
    if let Some(i) = &icon_name {
        for s in ["512x512", "256x256", "128x128"] {
            cands.push(format!("usr/share/icons/hicolor/{s}/apps/{i}.png"));
        }
        cands.push(format!("usr/share/icons/hicolor/scalable/apps/{i}.svg"));
    }
    let mut icon = None;
    for c in cands {
        if let Ok(Some(ino @ Inode::File { .. })) = fs.lookup(&c) {
            if let Ok(b) = fs.read_file(&ino) {
                if let Some(k) = image_kind(&b) {
                    icon = Some((b, k));
                    break;
                }
            }
        }
    }
    Ok(Parsed { desktop, desktop_stem: dname.trim_end_matches(".desktop").to_string(), icon, origin, signed })
}

// ---------- Saneado ----------

/// Texto de una sola línea, sin caracteres de control.
fn text(v: &str) -> String {
    v.chars().filter(|c| !c.is_control()).take(300).collect::<String>().trim().to_string()
}

/// Listas como Categories o MimeType: solo caracteres de esa sintaxis.
fn list(v: &str) -> String {
    v.chars().filter(|c| c.is_ascii_alphanumeric() || "-._+/;".contains(*c)).take(2000).collect()
}

/// Parte segura para nombres de archivo e ids.
pub fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_ascii_alphanumeric() || c == '.' || c == '_' {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out = out.trim_matches(|c| c == '-' || c == '.').chars().take(60).collect::<String>();
    if out.is_empty() { "app".into() } else { out }
}

/// Nombre de archivo para ~/Applications: sin comillas, $, \ ni %, que
/// complican la línea Exec del lanzador.
fn safe_file_name(n: &str) -> String {
    let s: String = n.chars().map(|c| if c.is_alphanumeric() || " ._-+()[]".contains(c) { c } else { '_' }).collect();
    let s = s.trim().trim_start_matches('.').to_string();
    let s = if s.is_empty() { "app.AppImage".to_string() } else { s };
    if s.to_ascii_lowercase().ends_with(".appimage") { s } else { format!("{s}.AppImage") }
}

/// Nombre visible sin la versión («ZCode (3.16.2)» → «ZCode»).
fn base_name(n: &str) -> String {
    n.split(" (").next().unwrap_or(n).trim().to_string()
}

fn dest_dir() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME").map(PathBuf::from).filter(|h| h.is_absolute() && h != Path::new("/")).ok_or_else(|| tr!("No se encuentra tu carpeta personal."))?;
    Ok(home.join("Applications"))
}

/// Ruta libre en `dir` para `name` (añade -2, -3… si ya existe otro archivo).
fn free_path(dir: &Path, name: &str, keep: Option<&Path>) -> PathBuf {
    let p = dir.join(name);
    if !p.exists() || keep == Some(p.as_path()) {
        return p;
    }
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
    (2..1000).map(|i| dir.join(format!("{stem}-{i}.{ext}"))).find(|p| !p.exists()).unwrap_or(p)
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Otra versión ya instalada de la misma app: misma clase de ventana o mismo
/// nombre (sin versión).
fn find_previous(p: &Parsed, path: &Path) -> Option<(String, String)> {
    let name = base_name(&text(p.desktop.get("Name").map(String::as_str).unwrap_or("")));
    let class = p.desktop.get("StartupWMClass").map(|c| c.to_lowercase());
    crate::local::scan().into_iter().filter(|a| a.kind == "appimage" && Path::new(&a.path) != path).find_map(|a| {
        let k = crate::local::entry_keys(&crate::paths::data_home().join("applications").join(&a.desktop_id));
        let same_class = class.as_ref().is_some_and(|c| k.get("StartupWMClass").is_some_and(|x| x.to_lowercase() == *c));
        let same_name = !name.is_empty() && base_name(&a.name).eq_ignore_ascii_case(&name);
        (same_class || same_name).then(|| (a.desktop_id.clone(), a.path.clone()))
    })
}

/// Revisa un AppImage antes de instalarlo (no cambia nada).
pub fn inspect(path: &str) -> Result<AppImageInfo, String> {
    let p = Path::new(path);
    let meta = std::fs::metadata(p).map_err(|e| tr!("No se puede leer el archivo: {e}", e = e))?;
    if !p.is_absolute() || !meta.is_file() {
        return Err(tr!("Elige un archivo .AppImage."));
    }
    let parsed = parse(p)?;
    let sha256 = sha256_file(p)?;
    let file_name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let icon = parsed.icon.as_ref().and_then(|(b, k)| {
        let dir = crate::paths::cache_dir().join("appimage-preview");
        std::fs::create_dir_all(&dir).ok()?;
        let f = dir.join(format!("{}.{k}", &sha256[..16]));
        std::fs::write(&f, b).ok()?;
        crate::media::allow_files(std::iter::once(f.to_string_lossy().into_owned()));
        Some(f.to_string_lossy().into_owned())
    });
    let dir = dest_dir()?;
    let installed_as = crate::local::scan().into_iter().find(|a| Path::new(&a.path) == p).map(|a| a.desktop_id);
    let replaces = if installed_as.is_some() { None } else { find_previous(&parsed, p) };
    // Si se llama igual que la versión a la que sustituye, ocupará su sitio.
    let dest = if p.parent() == Some(dir.as_path()) { p.to_path_buf() } else { free_path(&dir, &safe_file_name(&file_name), replaces.as_ref().map(|r| Path::new(&r.1))) };
    let d = &parsed.desktop;
    // En el idioma del sistema si lo trae (Name[es], Comment[es]).
    let lang = crate::paths::lang();
    let pick = |k: &str| -> String {
        let l = lang.as_ref().and_then(|l| d.iter().find(|(key, _)| key.strip_prefix(k).and_then(|r| r.strip_prefix('[')).and_then(|r| r.strip_suffix(']')).is_some_and(|v| v == l || v.starts_with(&format!("{l}_")))));
        text(l.map(|(_, v)| v.as_str()).or(d.get(k).map(String::as_str)).unwrap_or(""))
    };
    let name = pick("Name");
    Ok(AppImageInfo {
        path: path.to_string(),
        size: meta.len(),
        name: if name.is_empty() { file_name.trim_end_matches(".AppImage").to_string() } else { name },
        summary: pick("Comment"),
        version: d.get("X-AppImage-Version").map(|v| text(v)).filter(|v| !v.is_empty()),
        icon,
        origin: parsed.origin.clone(),
        signed: parsed.signed,
        dest: dest.to_string_lossy().into_owned(),
        replaces,
        installed_as,
        fuse2: fuse2_missing(p).then(|| (String::new(), String::new())),
        file_name,
        sha256,
    })
}

// ---------- La propia Linux Store ----------

/// Adónde se ha movido este AppImage al añadirlo al menú.
static MOVED: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

/// El archivo de esta Linux Store, si se está ejecutando como AppImage.
pub fn own() -> Option<PathBuf> {
    if let Some(p) = MOVED.hold().clone() {
        return Some(p);
    }
    std::env::var_os("APPDIR")?;
    std::env::var_os("APPIMAGE").map(PathBuf::from).filter(|p| p.is_absolute())
}

/// Su archivo, si todavía no está en el menú.
pub fn own_loose() -> Option<PathBuf> {
    own().filter(|p| p.is_file() && !crate::local::scan().iter().any(|a| Path::new(&a.path) == p))
}

// ---------- Instalación ----------

/// El lanzador: valores fijos y textos saneados; la orden es siempre la
/// ruta del AppImage (más «--no-sandbox» si lo pedía, para apps Electron).
pub fn desktop_entry(d: &BTreeMap<String, String>, exec_path: &Path, icon: &str, version: Option<&str>) -> String {
    let orig_exec = d.get("Exec").map(String::as_str).unwrap_or("");
    let mut exec = format!("\"{}\"", exec_path.display());
    if orig_exec.split_whitespace().any(|t| t == "--no-sandbox") {
        exec.push_str(" --no-sandbox");
    }
    if let Some(code) = orig_exec.split_whitespace().find(|t| matches!(*t, "%U" | "%u" | "%F" | "%f")) {
        exec.push(' ');
        exec.push_str(code);
    }
    let mut out = String::from("[Desktop Entry]\nType=Application\n");
    for (k, v) in d {
        let localized = |base: &str| k == base || (k.starts_with(&format!("{base}[")) && k.ends_with(']') && k.len() < base.len() + 16);
        let line = if localized("Name") || localized("Comment") || localized("GenericName") || localized("Keywords") {
            let v = text(v);
            (!v.is_empty()).then(|| format!("{k}={v}\n"))
        } else if k == "Categories" || k == "MimeType" {
            Some(format!("{k}={}\n", list(v)))
        } else if k == "StartupWMClass" {
            Some(format!("{k}={}\n", text(v)))
        } else if k == "Terminal" || k == "StartupNotify" {
            Some(format!("{k}={}\n", if v == "true" { "true" } else { "false" }))
        } else {
            None
        };
        out.push_str(&line.unwrap_or_default());
    }
    out.push_str(&format!("Exec={exec}\nTryExec={}\nIcon={icon}\n", exec_path.display()));
    if let Some(v) = version {
        out.push_str(&format!("X-AppImage-Version={}\n", text(v)));
    }
    out.push_str("X-LinuxStore-AppImage=true\n");
    out
}

/// Escribe un archivo de golpe (temporal + renombrar).
pub(crate) fn write_atomic(path: &Path, data: &[u8], mode: u32) -> Result<(), String> {
    let dir = path.parent().ok_or_else(|| tr!("Ruta no válida"))?;
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let tmp = dir.join(format!(".{}.tmp-{}", path.file_name().unwrap().to_string_lossy(), std::process::id()));
    let r = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.set_permissions(std::fs::Permissions::from_mode(mode))?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)
    })();
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r.map_err(|e| format!("{}: {e}", path.display()))
}

/// Carpeta hicolor para un PNG de ese tamaño.
fn png_dir(b: &[u8]) -> &'static str {
    let w = if b.len() > 24 { u32::from_be_bytes(b[16..20].try_into().unwrap()) } else { 256 };
    match w {
        0..=16 => "16x16",
        17..=24 => "24x24",
        25..=32 => "32x32",
        33..=48 => "48x48",
        49..=64 => "64x64",
        65..=128 => "128x128",
        129..=256 => "256x256",
        _ => "512x512",
    }
}

/// Su lanzador de arranque automático, si tiene y está activo.
fn autostart_of(prog: &Path) -> Option<PathBuf> {
    std::fs::read_dir(crate::paths::config_home().join("autostart")).ok()?.flatten().map(|e| e.path()).find(|p| {
        let k = crate::local::entry_keys(p);
        k.get("Exec").and_then(|e| crate::local::exec_program(e)).is_some_and(|x| Path::new(&x) == prog) && k.get("Hidden").map(String::as_str) != Some("true")
    })
}

/// Deja `src` en `dir`. Primero con otro nombre, y solo cuando ya está entera se
/// quita la anterior (`out`): si no cabe o la copia sale mal, todo sigue igual.
fn place(src: &Path, dir: &Path, name: &str, sha256: &str, out: impl FnOnce() -> Result<(), String>) -> Result<PathBuf, String> {
    if src.parent() == Some(dir) {
        out()?;
        return Ok(src.to_path_buf());
    }
    let tmp = dir.join(format!(".{name}.linux-store-part"));
    let _ = std::fs::remove_file(&tmp);
    // Si no se puede mover (otro disco), se copia y luego se borra el original.
    let copied = std::fs::rename(src, &tmp).is_err();
    let undo = |e: String| {
        let _ = if copied { std::fs::remove_file(&tmp) } else { std::fs::rename(&tmp, src) };
        e
    };
    if copied {
        std::fs::copy(src, &tmp).map_err(|e| undo(tr!("No se pudo copiar a {a}: {e}", a = dir.display(), e = e)))?;
        if sha256_file(&tmp).ok().as_deref() != Some(sha256) {
            return Err(undo(tr!("La copia no coincide con el original; no se ha instalado.")));
        }
    }
    out().map_err(undo)?;
    let dest = free_path(dir, name, None);
    std::fs::rename(&tmp, &dest).map_err(|e| undo(format!("{}: {e}", dest.display())))?;
    if copied {
        let _ = std::fs::remove_file(src);
    }
    Ok(dest)
}

/// Instala el AppImage revisado. `sha256` es el que vio el usuario: si el
/// archivo cambió desde entonces, no se instala. Devuelve el id del lanzador.
pub fn install(path: &str, sha256: &str, replace: bool) -> Result<String, String> {
    let info = inspect(path)?;
    if info.sha256 != sha256 {
        return Err(tr!("El archivo ha cambiado desde que lo revisaste: vuelve a abrirlo."));
    }
    if let Some(id) = info.installed_as {
        return Ok(id);
    }
    let src = PathBuf::from(path);
    let parsed = parse(&src)?;
    let dir = dest_dir()?;
    let name = safe_file_name(&info.file_name);
    if dir.join(&name).to_string_lossy().contains(['"', '`', '$', '\\', '%', '\n']) {
        return Err(tr!("La ruta de tu carpeta personal tiene caracteres que no admite un lanzador."));
    }
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    // La versión anterior se va a la papelera (sus ajustes se quedan).
    let mut autostart = None;
    let dest = place(&src, &dir, &name, sha256, || {
        let Some((old_id, old_path)) = info.replaces.as_ref().filter(|_| replace) else { return Ok(()) };
        autostart = autostart_of(Path::new(old_path));
        let r = crate::local::remove(old_id, &[])?;
        r.failed.first().map_or(Ok(()), |e| Err(tr!("No se pudo quitar la versión anterior: {e}", e = e)))
    })?;
    std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o755)).map_err(|e| format!("{}: {e}", dest.display()))?;
    if own().as_deref() == Some(&src) {
        *MOVED.hold() = Some(dest.clone());
    }

    let data = crate::paths::data_home();
    let stem = slug(if parsed.desktop_stem.is_empty() { &info.name } else { &parsed.desktop_stem });
    let icon_name = format!("appimage-{stem}");
    // Sin su icono se instala igual, con uno genérico.
    let icon = parsed.icon.as_ref().is_some_and(|(b, k)| {
        let sub = if *k == "svg" { "scalable".to_string() } else { png_dir(b).to_string() };
        write_atomic(&data.join(format!("icons/hicolor/{sub}/apps/{icon_name}.{k}")), b, 0o644).is_ok()
    });
    let apps = data.join("applications");
    let mut id = format!("appimage-{stem}.desktop");
    let mut n = 2;
    while apps.join(&id).exists() {
        id = format!("appimage-{stem}-{n}.desktop");
        n += 1;
    }
    let entry = desktop_entry(&parsed.desktop, &dest, if icon { &icon_name } else { "application-x-executable" }, info.version.as_deref());
    write_atomic(&apps.join(&id), entry.as_bytes(), 0o644)?;
    // Si la anterior se abría al iniciar sesión, la nueva también.
    if let Some(p) = autostart {
        let _ = write_atomic(&p, entry.as_bytes(), 0o644);
    }
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origen_de_actualizacion() {
        assert_eq!(describe_update_info("gh-releases-zsync|anomalyco|opencode|latest|*.AppImage.zsync\0\0").as_deref(), Some("GitHub: anomalyco/opencode"));
        assert_eq!(describe_update_info("zsync|https://example.org/app/App.zsync").as_deref(), Some("example.org"));
        assert_eq!(describe_update_info("\0\0\0"), None);
    }

    /// Si la nueva no se puede poner, la anterior no se toca.
    #[test]
    fn sustituir_no_deja_sin_ninguna() {
        let d = std::env::temp_dir().join(format!("ls-place-{}", std::process::id()));
        let (from, dir) = (d.join("bajado"), d.join("Applications"));
        std::fs::create_dir_all(&from).unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        let (src, old) = (from.join("App.AppImage"), dir.join("App.AppImage"));
        std::fs::write(&src, "nueva").unwrap();
        std::fs::write(&old, "vieja").unwrap();
        let is = |p: &Path, t: &str| std::fs::read_to_string(p).is_ok_and(|x| x == t);
        // No se puede quitar la anterior (está abierta, en otro disco…).
        assert!(place(&src, &dir, "App.AppImage", "", || Err("abierta".into())).is_err());
        assert!(is(&src, "nueva") && is(&old, "vieja"));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "sin restos");
        // No se puede copiar: a la anterior ni se llega.
        assert!(place(&from.join("no-está"), &dir, "App.AppImage", "", || panic!("se ha quitado la anterior")).is_err());
        assert!(is(&old, "vieja"));
        // Bien: hereda el nombre.
        let r = place(&src, &dir, "App.AppImage", "", || std::fs::remove_file(&old).map_err(|e| e.to_string())).unwrap();
        assert!(r == old && is(&old, "nueva") && !src.exists());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn nombres_seguros() {
        assert_eq!(slug("com.onyx.notes"), "com.onyx.notes");
        assert_eq!(slug("Heroic Games / Launcher!"), "heroic-games-launcher");
        assert_eq!(safe_file_name("App $(rm -rf).AppImage"), "App _(rm -rf).AppImage");
        assert_eq!(safe_file_name("tool"), "tool.AppImage");
        assert_eq!(base_name("CurseForge (1.321.1)"), "CurseForge");
    }

    #[test]
    fn lanzador_saneado() {
        let d = desktop_keys(
            "[Desktop Entry]\nName=Zed\nName[es]=Zed es\nComment=Editor\nExec=AppRun --no-sandbox --evil=$(x) %U\nIcon=zed\nCategories=Development;IDE;\nMimeType=text/plain;\nTerminal=yes\nX-Evil=1\nTryExec=/bin/sh\n[Desktop Action x]\nExec=/bin/sh -c bad\n",
        );
        let e = desktop_entry(&d, Path::new("/home/a/Applications/Zed.AppImage"), "appimage-zed", Some("1.0"));
        assert!(e.contains("Exec=\"/home/a/Applications/Zed.AppImage\" --no-sandbox %U\n"), "{e}");
        assert!(e.contains("TryExec=/home/a/Applications/Zed.AppImage\n") && e.contains("Name[es]=Zed es\n") && e.contains("Terminal=false\n"));
        assert!(!e.contains("evil") && !e.contains("X-Evil") && !e.contains("/bin/sh") && !e.contains("Desktop Action"), "{e}");
        assert_eq!(e.matches("Exec=").count(), 2, "Exec y TryExec");
    }

    #[test]
    fn librerias_del_runtime() {
        // Cualquier programa dinámico del sistema sirve para probar el lector.
        let libs = needed_libs(Path::new("/bin/ls"));
        assert!(libs.iter().any(|l| l.starts_with("libc.so")), "{libs:?}");
        assert!(needed_libs(Path::new("/etc/hostname")).is_empty());
    }

    /// Lee los AppImages de ~/Applications si los hay (solo lectura).
    #[test]
    #[ignore]
    fn appimages_reales() {
        let dir = dest_dir().unwrap();
        let progs = dir.parent().unwrap().join("Documentos/Programas");
        let mut paths: Vec<PathBuf> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
        for d in std::fs::read_dir(progs).into_iter().flatten().flatten() {
            paths.extend(std::fs::read_dir(d.path()).into_iter().flatten().flatten().map(|e| e.path()));
        }
        for p in paths {
            if !p.to_string_lossy().ends_with(".AppImage") {
                continue;
            }
            let t = std::time::Instant::now();
            match parse(&p) {
                Ok(x) => println!(
                    "{} fuse2={}: {:?} v{:?} icono={:?} origen={:?} firmado={} ({:?})",
                    p.display(),
                    uses_fuse2(&p),
                    x.desktop.get("Name"),
                    x.desktop.get("X-AppImage-Version"),
                    x.icon.as_ref().map(|i| (i.1, i.0.len())),
                    x.origin,
                    x.signed,
                    t.elapsed()
                ),
                Err(e) => println!("{}: ERROR {e}", p.display()),
            }
        }
    }
}
