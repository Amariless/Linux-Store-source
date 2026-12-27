//! butler, el instalador oficial de itch.io (código abierto, licencia MIT):
//! bajarlo, comprobarlo y hablar con él. Protocolo: JSON-RPC 2.0, un mensaje
//! por línea, por un puerto de este mismo equipo.
//! https://itch.io/docs/butler/launcher-integration.html
//!
//! Se baja la primera vez que hace falta, no viene con la app. La versión que
//! se ha probado lleva su SHA-256 en itch.json. Si un día deja de servir, se
//! puede probar otra más nueva: antes de usarla se comprueba que arranca y que
//! tiene todo lo que se le pide, y la anterior se queda por si acaso.

use crate::keep::Hold;
use super::config;
use super::problema::{Kind, Problem};
use super::web;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Carpeta de todo lo de itch.io. Solo para el usuario: aquí guarda butler la
/// sesión (en claro, como la app oficial).
pub fn base() -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let d = crate::paths::data_home().join("linux-store/itch");
    let _ = std::fs::create_dir_all(&d);
    let _ = std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700));
    d
}

fn bins() -> PathBuf {
    base().join("butler")
}

/// Nombre de este equipo en el servidor de itch.io.
pub fn channel() -> Option<&'static str> {
    match std::env::consts::ARCH {
        "x86_64" => Some("linux-amd64"),
        "aarch64" => Some("linux-arm64"),
        _ => None,
    }
}

fn valid_version(v: &str) -> bool {
    v.len() < 20 && v.split('.').count() == 3 && v.split('.').all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

fn major(v: &str) -> &str {
    v.split('.').next().unwrap_or("")
}

/// La versión en uso.
pub fn installed() -> Option<String> {
    let v = std::fs::read_to_string(bins().join("en-uso")).ok()?.trim().to_string();
    (valid_version(&v) && bins().join(&v).join("butler").is_file()).then_some(v)
}

fn use_version(v: &str) -> Result<(), Problem> {
    stop();
    crate::appimage::write_atomic(&bins().join("en-uso"), v.as_bytes(), 0o600)?;
    Ok(())
}

// ---------- Descarga ----------

/// Los archivos de un .zip. Lo justo para el de butler: sin carpetas, sin
/// cifrar y sin zip64. Todo va en memoria (son 30 MB).
pub(crate) fn unzip(z: &[u8]) -> Option<Vec<(String, Vec<u8>)>> {
    const TOTAL: usize = 300 << 20;
    let u16_ = |i: usize| Some(u16::from_le_bytes(z.get(i..i + 2)?.try_into().ok()?) as usize);
    let u32_ = |i: usize| Some(u32::from_le_bytes(z.get(i..i + 4)?.try_into().ok()?) as usize);
    let end = (0..=z.len().checked_sub(22)?).rev().take(66_000).find(|i| z[*i..].starts_with(b"PK\x05\x06"))?;
    let (count, mut at) = (u16_(end + 10)?, u32_(end + 16)?);
    let (mut out, mut total) = (vec![], 0);
    for _ in 0..count {
        if !z.get(at..)?.starts_with(b"PK\x01\x02") {
            return None;
        }
        let (method, csize, size, name, extra, note, local) = (u16_(at + 10)?, u32_(at + 20)?, u32_(at + 24)?, u16_(at + 28)?, u16_(at + 30)?, u16_(at + 32)?, u32_(at + 42)?);
        let name = std::str::from_utf8(z.get(at + 46..at + 46 + name)?).ok()?.to_string();
        at += 46 + name.len() + extra + note;
        let plain = !name.is_empty() && !name.starts_with('.') && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
        if !plain {
            return None;
        }
        let from = local + 30 + u16_(local + 26)? + u16_(local + 28)?;
        let raw = z.get(from..from.checked_add(csize)?)?;
        total += size;
        if total > TOTAL {
            return None;
        }
        let mut b = Vec::with_capacity(size);
        match method {
            0 => b.extend_from_slice(raw),
            8 => {
                flate2::read::DeflateDecoder::new(raw).take(size as u64 + 1).read_to_end(&mut b).ok()?;
            }
            _ => return None,
        }
        if b.len() != size {
            return None;
        }
        out.push((name, b));
    }
    (!out.is_empty()).then_some(out)
}

/// La última que publica itch.io.
pub fn latest() -> Result<String, Problem> {
    let ch = channel().ok_or_else(|| Problem::new(Kind::Other, tr!("itch.io no tiene instalador para el procesador de este equipo.")))?;
    let url = format!("{}/{ch}/LATEST", config::get().butler.base);
    let mut s = String::new();
    web::agent().get(&url).call().map_err(from_http)?.into_reader().take(100).read_to_string(&mut s).map_err(Problem::net)?;
    let v = s.trim().to_string();
    if valid_version(&v) { Ok(v) } else { Err(Problem::format(format!("LATEST: {v}"))) }
}

fn from_http(e: ureq::Error) -> Problem {
    match e {
        ureq::Error::Status(c @ (500..=599 | 429), _) => Problem::server(c),
        ureq::Error::Status(c, r) => Problem::format(format!("HTTP {c} {}", r.get_url())),
        e => Problem::net(e),
    }
}

/// Baja una versión, la comprueba y la deja en uso.
pub fn download(version: &str, mut progress: impl FnMut(u64, Option<u64>)) -> Result<(), Problem> {
    let c = &config::get().butler;
    let ch = channel().ok_or_else(|| Problem::new(Kind::Other, tr!("itch.io no tiene instalador para el procesador de este equipo.")))?;
    if !valid_version(version) || major(version) != major(&c.version) {
        return Err(Problem::butler(format!("butler {version}")));
    }
    if c.base.starts_with("http://") && !config::local(&c.base) {
        return Err(Problem::new(Kind::Other, tr!("Solo https")));
    }
    let r = web::agent().get(&format!("{}/{ch}/{version}/archive/default", c.base)).call().map_err(from_http)?;
    let total = r.header("content-length").and_then(|n| n.parse().ok());
    let (mut zip, mut buf, mut body) = (Vec::new(), vec![0u8; 64 * 1024], r.into_reader().take(200 << 20));
    loop {
        let n = body.read(&mut buf).map_err(Problem::net)?;
        if n == 0 {
            break;
        }
        zip.extend_from_slice(&buf[..n]);
        progress(zip.len() as u64, total);
    }
    if version == c.version {
        let sum = Sha256::digest(&zip).iter().map(|b| format!("{b:02x}")).collect::<String>();
        if c.sha256.get(ch) != Some(&sum) {
            return Err(Problem::new(Kind::Other, tr!("El archivo descargado no es el que se esperaba. No se ha instalado nada.")).with(format!("SHA-256 {sum}")));
        }
    }
    let files = unzip(&zip).ok_or_else(|| Problem::format("butler.zip"))?;
    let tmp = bins().join(format!(".nuevo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let r = (|| -> Result<(), Problem> {
        for (name, data) in &files {
            crate::appimage::write_atomic(&tmp.join(name), data, 0o755)?;
        }
        self_test(&tmp.join("butler"))?;
        let dir = bins().join(version);
        stop();
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::rename(&tmp, &dir).map_err(|e| e.to_string())?;
        let before = installed();
        use_version(version)?;
        // Solo se guardan la nueva y la que había.
        for e in std::fs::read_dir(bins()).into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if valid_version(&n) && n != version && Some(&n) != before.as_ref() {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    r
}

/// ¿Arranca y entiende todo lo que se le va a pedir? En una carpeta aparte: no
/// toca la sesión ni los juegos.
pub(crate) fn self_test(bin: &Path) -> Result<(), Problem> {
    let dir = bin.parent().unwrap().join("prueba");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut d = Daemon::start(bin, &dir.join("prueba.db"))?;
    let missing: Vec<&str> = config::get()
        .butler
        .methods
        .iter()
        .map(String::as_str)
        // Sin datos: el que existe se queja de lo que falta y no hace nada.
        .filter(|m| matches!(d.talk(m, json!({}), Duration::from_secs(20), &mut |_, _| {}), Err(e) if e.kind == Kind::Butler))
        .collect();
    d.kill();
    let _ = std::fs::remove_dir_all(&dir);
    if missing.is_empty() { Ok(()) } else { Err(Problem::butler(missing.join(", "))) }
}

// ---------- El proceso ----------

struct Daemon {
    child: Child,
    addr: String,
    secret: String,
}

impl Daemon {
    fn start(bin: &Path, db: &Path) -> Result<Self, Problem> {
        let mut c = Command::new(bin);
        c.args(["daemon", "--json", "--transport", "tcp", "--keep-alive", "--dbpath"])
            .arg(db)
            .args(["--address", &config::get().site, "--user-agent", concat!("LinuxStore/", env!("CARGO_PKG_VERSION")), "--destiny-pid", &std::process::id().to_string()]);
        crate::launch::without_appimage(&mut c);
        // Sin PATH: si encuentra wine, ofrece también los juegos de Windows.
        c.env("PATH", "/var/empty").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut child = c.spawn().map_err(Problem::butler)?;
        let out = child.stdout.take().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        // El hilo sigue leyendo lo que escriba: si no, se quedaría parado.
        std::thread::spawn(move || {
            for l in BufReader::new(out).lines().map_while(Result::ok) {
                let _ = tx.send(l);
            }
        });
        let until = Instant::now() + Duration::from_secs(20);
        let mut last = String::new();
        while let Ok(l) = rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
            let v: Value = serde_json::from_str(&l).unwrap_or_default();
            if v["type"] == "butlerd/listen-notification" {
                if let (Some(a), Some(s)) = (v["tcp"]["address"].as_str(), v["secret"].as_str()) {
                    return Ok(Daemon { child, addr: a.into(), secret: s.into() });
                }
            }
            last = v["message"].as_str().map_or(l.clone(), String::from);
        }
        let _ = child.kill();
        let _ = child.wait();
        Err(Problem::butler(last))
    }

    fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    fn talk(&self, method: &str, params: Value, wait: Duration, on: &mut dyn FnMut(&str, &Value)) -> Result<Value, Problem> {
        talk(&self.addr, &self.secret, method, params, wait, on)
    }
}

/// Una conversación: se conecta, se identifica, pregunta y espera la respuesta.
/// `wait`: cuánto puede estar callado.
fn talk(addr: &str, secret: &str, method: &str, params: Value, wait: Duration, on: &mut dyn FnMut(&str, &Value)) -> Result<Value, Problem> {
    let addr: std::net::SocketAddr = addr.parse().map_err(Problem::butler)?;
    if !addr.ip().is_loopback() {
        return Err(Problem::butler(addr));
    }
    let s = TcpStream::connect_timeout(&addr, Duration::from_secs(5)).map_err(Problem::butler)?;
    s.set_read_timeout(Some(wait)).map_err(Problem::butler)?;
    let mut r = BufReader::new(s.try_clone().map_err(Problem::butler)?);
    let mut w = s;
    let mut send = |v: Value| w.write_all(format!("{v}\n").as_bytes()).map_err(Problem::butler);
    let mut line = String::new();
    for (id, method, params) in [(1, "Meta.Authenticate", json!({ "secret": secret })), (2, method, params)] {
        send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))?;
        loop {
            line.clear();
            match r.read_line(&mut line) {
                Ok(0) => return Err(Problem::butler(tr!("Se ha cerrado antes de terminar."))),
                Ok(_) => {}
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => return Err(Problem::butler(tr!("Lleva demasiado tiempo sin contestar."))),
                Err(e) => return Err(Problem::butler(e)),
            }
            let Ok(mut m) = serde_json::from_str::<Value>(&line) else { continue };
            if let Some(name) = m["method"].as_str().map(String::from) {
                if m["id"].is_null() {
                    on(&name, &m["params"]);
                } else {
                    // Una pregunta suya. No se espera ninguna: se dice que no.
                    send(json!({ "jsonrpc": "2.0", "id": m["id"], "error": { "code": -32601, "message": "not supported" } }))?;
                }
            } else if m["id"] == id {
                if !m["error"].is_null() {
                    return Err(Problem::from_rpc(&m["error"]));
                }
                if id == 2 {
                    return Ok(m["result"].take());
                }
                break;
            }
        }
    }
    unreachable!()
}

static DAEMON: Mutex<Option<Daemon>> = Mutex::new(None);
/// Conversaciones abiertas.
static BUSY: AtomicU32 = AtomicU32::new(0);
static LAST: Mutex<Option<Instant>> = Mutex::new(None);
const IDLE: Duration = Duration::from_secs(120);

pub fn db() -> PathBuf {
    base().join("butler.db")
}

/// La clave de la sesión, que butler guarda en su base de datos. Solo se usa para
/// buscar por nombre en itch.io (`web::search`): butler ya no lo hace y no la da
/// por ningún método. No se copia, no se escribe en ningún registro y no llega a
/// la interfaz.
pub fn session_key(profile: i64) -> Option<String> {
    use rusqlite::{Connection, OpenFlags};
    let c = Connection::open_with_flags(db(), OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX).ok()?;
    c.busy_timeout(Duration::from_secs(2)).ok()?;
    c.query_row("SELECT api_key FROM profiles WHERE id = ?1", [profile], |r| r.get::<_, String>(0)).ok().filter(|k| !k.is_empty() && k.bytes().all(|b| b.is_ascii_graphic()))
}

fn connect() -> Result<(String, String), Problem> {
    let mut g = DAEMON.hold();
    if let Some(d) = g.as_mut() {
        if matches!(d.child.try_wait(), Ok(None)) {
            return Ok((d.addr.clone(), d.secret.clone()));
        }
        *g = None;
    }
    let v = installed().ok_or_else(|| Problem::new(Kind::Butler, tr!("Falta butler, el instalador de itch.io.")))?;
    let d = Daemon::start(&bins().join(v).join("butler"), &db())?;
    let r = (d.addr.clone(), d.secret.clone());
    *g = Some(d);
    // Se apaga solo cuando nadie lo usa: son 40 MB de memoria.
    std::thread::spawn(|| loop {
        std::thread::sleep(Duration::from_secs(15));
        let mut g = DAEMON.hold();
        let Some(d) = g.as_mut() else { break };
        if BUSY.load(Ordering::SeqCst) == 0 && LAST.hold().is_none_or(|t| t.elapsed() > IDLE) {
            d.kill();
            *g = None;
            break;
        }
    });
    Ok(r)
}

/// Lo para. Lo que estuviera haciendo se corta.
pub fn stop() {
    if let Some(mut d) = DAEMON.hold().take() {
        d.kill();
    }
}

struct Using;
impl Using {
    fn new() -> Self {
        BUSY.fetch_add(1, Ordering::SeqCst);
        Using
    }
}
impl Drop for Using {
    fn drop(&mut self) {
        *LAST.hold() = Some(Instant::now());
        BUSY.fetch_sub(1, Ordering::SeqCst);
    }
}

pub fn call_with(method: &str, params: Value, wait: Duration, on: &mut dyn FnMut(&str, &Value)) -> Result<Value, Problem> {
    let _u = Using::new();
    let (addr, secret) = connect()?;
    let r = talk(&addr, &secret, method, params, wait, on);
    if let Err(e) = &r {
        crate::note!("[itch] {method}: {e}");
    }
    r
}

pub fn call(method: &str, params: Value) -> Result<Value, Problem> {
    call_with(method, params, Duration::from_secs(45), &mut |_, _| {})
}

/// Aparta los datos de butler, por si se han estropeado: hay que volver a
/// entrar. Los juegos no dependen de ellos para abrirse.
pub fn reset() -> Result<(), Problem> {
    stop();
    for ext in ["db", "db-wal", "db-shm"] {
        let p = base().join(format!("butler.{ext}"));
        if p.exists() {
            std::fs::rename(&p, base().join(format!("butler-anterior.{ext}"))).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un .zip mínimo, sin comprimir.
    fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let (mut out, mut dir) = (vec![], vec![]);
        for (n, d) in files {
            let at = out.len() as u32;
            let sizes = [(d.len() as u32).to_le_bytes(), (d.len() as u32).to_le_bytes()].concat();
            let len = (n.len() as u16).to_le_bytes();
            out.extend([b"PK\x03\x04".as_slice(), &[0; 14], &sizes, &len, &[0; 2], n.as_bytes(), d].concat());
            dir.extend([b"PK\x01\x02".as_slice(), &[0; 16], &sizes, &len, &[0; 12], &at.to_le_bytes(), n.as_bytes()].concat());
        }
        let (at, n) = (out.len() as u32, files.len() as u16);
        out.extend(&dir);
        out.extend([b"PK\x05\x06".as_slice(), &[0; 4], &n.to_le_bytes(), &n.to_le_bytes(), &(dir.len() as u32).to_le_bytes(), &at.to_le_bytes(), &[0; 2]].concat());
        out
    }

    #[test]
    fn comprimidos() {
        let z = zip(&[("butler", b"hola"), ("7z.so", b"")]);
        assert_eq!(unzip(&z).unwrap(), [("butler".to_string(), b"hola".to_vec()), ("7z.so".into(), vec![])]);
        for bad in ["../fuera", "/etc/x", "a/b", "", ".oculto"] {
            assert!(unzip(&zip(&[(bad, b"x")])).is_none(), "{bad}");
        }
        // Cortado por cualquier sitio: ni falla ni devuelve nada a medias.
        for i in 0..z.len() {
            assert!(unzip(&z[..i]).is_none(), "{i}");
        }
    }

    #[test]
    fn versiones() {
        assert!(valid_version("15.32.0"));
        for v in ["15.32", "15.32.0/../..", "v15.32.0", "15..0", ""] {
            assert!(!valid_version(v), "{v}");
        }
        let e = download("16.0.0", |_, _| {}).unwrap_err();
        assert_eq!(e.kind, Kind::Butler, "otra versión mayor no se prueba sola");
    }
}
