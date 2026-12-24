//! Construcción y ejecución de comandos.
//!
//! Reglas duras:
//! - Nunca se pasa por un shell. Programa con ruta absoluta + `Vec<String>`.
//! - Los argumentos variables son solo nombres de paquete o app-ids que han
//!   pasado por los validadores de este módulo.
//! - Root solo con `pkexec` (polkit). El entorno se limpia.

use crate::keep::Hold;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

/// Directorios donde se buscan los binarios. No se usa $PATH del usuario.
const BIN_DIRS: &[&str] = &["/usr/bin", "/usr/sbin", "/bin", "/sbin"];
pub const PKEXEC: &str = "/usr/bin/pkexec";

/// Busca un binario del sistema en los directorios fijos.
pub fn system_bin(name: &str) -> Option<String> {
    if name.contains('/') {
        return None;
    }
    BIN_DIRS
        .iter()
        .map(|d| format!("{d}/{name}"))
        .find(|p| Path::new(p).is_file())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandSpec {
    /// Ruta absoluta al binario.
    pub program: String,
    pub args: Vec<String>,
    /// Si es true se ejecuta con `pkexec`.
    pub privileged: bool,
    /// Variables de entorno fijas para el proceso privilegiado (pkexec borra
    /// el entorno; se pasan vía `/usr/bin/env CLAVE=valor`).
    pub root_env: Vec<(&'static str, &'static str)>,
    /// Variables fijas para un proceso sin privilegios (la carpeta en la que
    /// trabaja flatpak al hacer una consulta).
    pub user_env: Vec<(&'static str, String)>,
    /// Limpieza final: si falla, la tarea sigue dándose por buena.
    pub optional: bool,
}

impl CommandSpec {
    pub fn new(program: impl Into<String>, args: &[&str]) -> Self {
        CommandSpec {
            program: program.into(),
            args: args.iter().map(|s| s.to_string()).collect(),
            privileged: false,
            root_env: vec![],
            user_env: vec![],
            optional: false,
        }
    }

    pub fn env(mut self, k: &'static str, v: impl Into<String>) -> Self {
        self.user_env.push((k, v.into()));
        self
    }

    pub fn optional(mut self) -> Self {
        self.optional = true;
        self
    }

    pub fn root(mut self) -> Self {
        self.privileged = true;
        self
    }

    pub fn arg(mut self, a: impl Into<String>) -> Self {
        self.args.push(a.into());
        self
    }

    /// argv final, tal cual lo verá el sistema (también se muestra al usuario).
    pub fn argv(&self) -> Vec<String> {
        let mut v = Vec::new();
        if self.privileged {
            v.push(PKEXEC.to_string());
            if !self.root_env.is_empty() {
                v.push("/usr/bin/env".into());
                for (k, val) in &self.root_env {
                    v.push(format!("{k}={val}"));
                }
            }
        }
        v.push(self.program.clone());
        v.extend(self.args.iter().cloned());
        v
    }

    pub fn to_command(&self) -> Command {
        let argv = self.argv();
        let mut c = Command::new(&argv[0]);
        c.args(&argv[1..]);
        c.env_clear();
        c.env("PATH", "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin");
        c.env("LC_ALL", "C");
        c.env("LANG", "C");
        // Lo justo para Flatpak de usuario y para que polkit sepa de qué sesión
        // viene la petición. Nada de LD_PRELOAD ni similares.
        for k in ["HOME", "USER", "LOGNAME", "XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS", "XDG_DATA_DIRS"] {
            if let Some(v) = crate::launch::system_env(k) {
                c.env(k, v);
            }
        }
        for (k, v) in &self.user_env {
            c.env(k, v);
        }
        c.stdin(Stdio::null());
        c
    }
}

// ---------------------------------------------------------------------------
// Validadores. Todo id que llegue de metadatos o del frontend pasa por aquí.
// ---------------------------------------------------------------------------

fn ok_len(s: &str) -> bool {
    !s.is_empty() && s.len() <= 255
}

/// Nombres de paquete de Arch: [a-z0-9@._+-], no puede empezar por '-' ni '.'.
pub fn valid_pacman_name(s: &str) -> bool {
    ok_len(s)
        && !s.starts_with('-')
        && !s.starts_with('.')
        && s.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'@' | b'.' | b'_' | b'+' | b'-'))
}

/// Nombres de repositorio (pacman, dnf): alfanumérico, '-', '_', '.'.
pub fn valid_repo_name(s: &str) -> bool {
    ok_len(s)
        && !s.starts_with('-')
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// Debian policy: [a-z0-9][a-z0-9+.-]+ (mínimo 2 caracteres).
pub fn valid_deb_name(s: &str) -> bool {
    s.len() >= 2
        && ok_len(s)
        && s.as_bytes()[0].is_ascii_lowercase() | s.as_bytes()[0].is_ascii_digit()
        && s.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'+' | b'.' | b'-'))
}

/// Nombres RPM: alfanumérico y ._+- sin empezar por '-' ni '.'.
pub fn valid_rpm_name(s: &str) -> bool {
    ok_len(s)
        && !s.starts_with('-')
        && !s.starts_with('.')
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'+' | b'-'))
}

/// App-id de Flatpak: al menos 3 segmentos separados por '.', cada uno
/// [A-Za-z_][A-Za-z0-9_-]*.
pub fn valid_flatpak_id(s: &str) -> bool {
    if !ok_len(s) {
        return false;
    }
    let parts: Vec<&str> = s.split('.').collect();
    parts.len() >= 3
        && parts.iter().all(|p| {
            let b = p.as_bytes();
            !b.is_empty()
                && (b[0].is_ascii_alphabetic() || b[0] == b'_')
                && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_' || *c == b'-')
        })
}

// ---------------------------------------------------------------------------
// Ejecución
// ---------------------------------------------------------------------------

/// Lo máximo que puede tardar una lectura local (bases de datos del gestor).
pub const LOCAL_TIMEOUT: Duration = Duration::from_secs(120);
/// Lecturas que bajan metadatos de la red (`dnf check-update`, `flatpak
/// remote-ls`): con una conexión lenta tardan, pero nunca para siempre.
pub const NETWORK_TIMEOUT: Duration = Duration::from_secs(600);

fn timeout_error(spec: &CommandSpec, t: Duration) -> String {
    let name = Path::new(&spec.program).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    tr!("{name} no respondió en {secs} segundos.", name = name, secs = t.as_secs())
}

/// Ejecuta sin privilegios y devuelve (código, stdout, stderr). Para lecturas.
pub fn run_capture(spec: &CommandSpec) -> Result<(i32, String, String), String> {
    run_capture_for(spec, LOCAL_TIMEOUT)
}

/// Como `run_capture`, con su propio límite de tiempo: si el programa no
/// termina, se para y se devuelve un error (nunca se espera sin fin).
pub fn run_capture_for(spec: &CommandSpec, timeout: Duration) -> Result<(i32, String, String), String> {
    let mut out = Vec::new();
    let (code, err) = run_reading(spec, timeout, |r| r.read_to_end(&mut out).map(|_| ()))?;
    Ok((code, String::from_utf8(out).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()), err))
}

/// Ejecuta sin privilegios y entrega la salida línea a línea, sin guardarla:
/// hay gestores que escriben 100 MB.
pub fn run_lines(spec: &CommandSpec, timeout: Duration, mut on_line: impl FnMut(&str)) -> Result<(i32, String), String> {
    run_reading(spec, timeout, |r| {
        let mut r = std::io::BufReader::with_capacity(128 * 1024, r);
        let mut buf = Vec::with_capacity(4096);
        loop {
            buf.clear();
            if std::io::BufRead::read_until(&mut r, b'\n', &mut buf)? == 0 {
                return Ok(());
            }
            on_line(String::from_utf8_lossy(&buf).trim_end_matches(['\n', '\r']));
        }
    })
}

fn run_reading(
    spec: &CommandSpec,
    timeout: Duration,
    read: impl FnOnce(&mut dyn std::io::Read) -> std::io::Result<()>,
) -> Result<(i32, String), String> {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{channel, RecvTimeoutError};
    use std::sync::{Arc, Mutex};
    if spec.privileged {
        return Err(tr!("run_capture no admite comandos privilegiados"));
    }
    let fail = |e: std::io::Error| tr!("No se pudo ejecutar {a}: {e}", a = spec.program, e = e);
    let mut child = spec.to_command().stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(fail)?;
    let mut stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    let errs = std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = std::io::Read::read_to_end(&mut stderr, &mut v);
        String::from_utf8_lossy(&v).into_owned()
    });
    // Un vigilante para el proceso si se pasa de tiempo; al cerrarse su
    // salida, la lectura de abajo termina sola.
    let child = Arc::new(Mutex::new(child));
    let expired = Arc::new(AtomicBool::new(false));
    let (done, wait) = channel::<()>();
    let (c2, e2) = (child.clone(), expired.clone());
    let dog = std::thread::spawn(move || {
        if wait.recv_timeout(timeout) == Err(RecvTimeoutError::Timeout) {
            e2.store(true, Ordering::SeqCst);
            let _ = c2.hold().kill();
        }
    });
    let res = read(&mut stdout);
    drop(stdout);
    // Cerró su salida: le queda nada para terminar.
    let status = loop {
        if let Some(s) = child.hold().try_wait().map_err(fail)? {
            break s;
        }
        std::thread::sleep(Duration::from_millis(2));
    };
    let _ = done.send(());
    let _ = dog.join();
    let err = errs.join().unwrap_or_default();
    if expired.load(Ordering::SeqCst) {
        return Err(timeout_error(spec, timeout));
    }
    res.map_err(fail)?;
    Ok((status.code().unwrap_or(-1), err))
}

/// `pid` es un hijo directo de este proceso con ese nombre (para no mandar
/// señales a otro proceso si el PID se ha reutilizado).
pub fn own_child_named(pid: u32, comm: &str) -> bool {
    let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else { return false };
    let (Some(a), Some(b)) = (stat.find('('), stat.rfind(')')) else { return false };
    let name = &stat[a + 1..b];
    let ppid = stat[b + 1..].split_whitespace().nth(1).and_then(|p| p.parse::<u32>().ok());
    name == comm && ppid == Some(std::process::id())
}

/// Ejecuta y entrega cada línea (stdout y stderr) a `on_line` según llega.
/// Devuelve el código de salida.
pub fn run_streaming(spec: &CommandSpec, mut on_line: impl FnMut(&str, bool)) -> Result<i32, String> {
    run_streaming_pid(spec, &std::sync::atomic::AtomicU32::new(0), |l, e| on_line(l, e), || {})
}

/// Como `run_streaming`, pero deja el PID del proceso en `pid` mientras corre
/// (para poder pedirle que pare) y llama a `on_tick` cada segundo sin salida
/// (para medir el progreso de las descargas, que no escriben nada).
pub fn run_streaming_pid(
    spec: &CommandSpec,
    pid: &std::sync::atomic::AtomicU32,
    mut on_line: impl FnMut(&str, bool),
    mut on_tick: impl FnMut(),
) -> Result<i32, String> {
    use std::sync::atomic::Ordering;
    use std::sync::mpsc::RecvTimeoutError;
    let mut child = spec
        .to_command()
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| tr!("No se pudo ejecutar {a}: {e}", a = spec.program, e = e))?;
    pid.store(child.id(), Ordering::SeqCst);

    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel::<(String, bool)>();
    let tx2 = tx.clone();
    let t1 = std::thread::spawn(move || read_lines(stdout, false, tx));
    let t2 = std::thread::spawn(move || read_lines(stderr, true, tx2));
    let mut last_tick = std::time::Instant::now();
    loop {
        match rx.recv_timeout(std::time::Duration::from_millis(500)) {
            Ok((line, is_err)) => on_line(&line, is_err),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if last_tick.elapsed() >= std::time::Duration::from_secs(1) {
            last_tick = std::time::Instant::now();
            on_tick();
        }
    }
    let _ = t1.join();
    let _ = t2.join();
    let status = child.wait().map_err(|e| e.to_string());
    pid.store(0, Ordering::SeqCst);
    Ok(status?.code().unwrap_or(-1))
}

/// Lee líneas a medida que llegan, cortando por '\n' y también por '\r' (las
/// barras de progreso reescriben la misma línea con '\r' y sin '\n': si se
/// esperase al '\n', el progreso no se vería hasta el final).
fn read_lines(mut r: impl std::io::Read, is_err: bool, tx: std::sync::mpsc::Sender<(String, bool)>) {
    let mut chunk = [0u8; 4096];
    let mut line: Vec<u8> = Vec::new();
    let flush = |line: &mut Vec<u8>| {
        let s = String::from_utf8_lossy(line);
        let p = s.trim_end();
        if !p.trim().is_empty() {
            let _ = tx.send((p.to_string(), is_err));
        }
        line.clear();
    };
    loop {
        match r.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                for &b in &chunk[..n] {
                    if b == b'\n' || b == b'\r' {
                        flush(&mut line);
                    } else if line.len() < 64 * 1024 {
                        line.push(b);
                    }
                }
            }
        }
    }
    flush(&mut line);
}

/// Mensaje legible para códigos de salida de pkexec.
pub fn pkexec_error(code: i32) -> Option<String> {
    match code {
        126 => Some(tr!("Autorización cancelada: no se concedió el permiso de administrador.")),
        127 => Some(tr!("La autenticación de polkit falló o no hay un agente de polkit en ejecución.")),
        _ => None,
    }
}

/// Lo que quiere decir un error del gestor, en palabras de todos. Son los que
/// de verdad se encuentra la gente; los demás se enseñan tal cual.
pub fn explain(output: &str) -> Option<String> {
    let has = |l: &[&str]| l.iter().any(|t| output.contains(t));
    if has(&["dpkg was interrupted"]) {
        Some(tr!("Una instalación anterior se quedó a medias. Termínala en una terminal con «sudo dpkg --configure -a» y vuelve a intentarlo."))
    } else if has(&["unable to lock database", "Could not get lock", "System management is locked", "Unable to acquire the dpkg"]) {
        let mut t = tr!("Otro programa está instalando o actualizando ahora mismo. Espera a que termine y vuelve a intentarlo.");
        if output.contains("db.lck") {
            t = format!("{t} {}", tr!("Si no hay ninguno abierto, es un bloqueo que dejó una tarea interrumpida: reinicia el equipo o borra /var/lib/pacman/db.lck."));
        }
        Some(t)
    } else if has(&["No space left on device", "not enough free disk space", "enough free space", "needs more space"]) {
        Some(tr!("No queda espacio en el disco. Libera un poco y vuelve a intentarlo."))
    } else {
        None
    }
}

/// El gestor espera a que otro termine.
pub fn waiting(line: &str) -> bool {
    line.starts_with("Waiting for cache lock") || line.starts_with("Waiting for process with pid")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errores_en_palabras() {
        // Textos reales de pacman, apt y zypper (con LC_ALL=C).
        let e = |t: &str| explain(t).unwrap_or_default();
        assert!(e("error: failed to init transaction (unable to lock database)\n  running, you can remove /var/lib/pacman/db.lck").contains("db.lck"));
        assert!(e("E: Could not get lock /var/lib/dpkg/lock-frontend. It is held by process 402 (python3)").starts_with("Otro programa"));
        assert!(e("System management is locked by the application with pid 1 (bash).").starts_with("Otro programa"));
        assert!(e("E: dpkg was interrupted, you must manually run 'sudo dpkg --configure -a' to correct the problem.").contains("dpkg --configure"));
        assert!(e("error: Partition / too full: 100 blocks needed, 0 blocks free\nerror: not enough free disk space").contains("espacio"));
        assert_eq!(explain("error: target not found: x"), None);
        assert!(waiting("Waiting for cache lock: Could not get lock /var/lib/dpkg/lock-frontend. It is held by process 3056 (python3)..."));
    }


    const MALOS: &[&str] = &[
        "",
        "-rf",
        "--help",
        "foo bar",
        "foo;rm -rf /",
        "$(id)",
        "`id`",
        "foo|bar",
        "foo&&bar",
        "../etc/passwd",
        "foo\nbar",
        "FOO>x",
        "pkg'",
        "pkg\"",
        "ñandú",
    ];

    #[test]
    fn pacman_rechaza_inyecciones() {
        for m in MALOS {
            assert!(!valid_pacman_name(m), "debería rechazar {m:?}");
        }
        for ok in ["firefox", "gtk3", "lib32-mesa", "python-pip", "c++utilities", "xorg-server", "qt6-base", "e2fsprogs", "nvidia-utils", "zig0.13", "@scope"] {
            assert!(valid_pacman_name(ok), "debería aceptar {ok}");
        }
        assert!(!valid_pacman_name(".hidden"));
        assert!(!valid_pacman_name("Firefox"));
        assert!(!valid_pacman_name(&"a".repeat(256)));
    }

    #[test]
    fn deb_rpm_flatpak() {
        for m in MALOS {
            assert!(!valid_deb_name(m), "deb {m:?}");
            assert!(!valid_rpm_name(m), "rpm {m:?}");
            assert!(!valid_flatpak_id(m), "flatpak {m:?}");
        }
        assert!(valid_deb_name("libc6"));
        assert!(valid_deb_name("g++"));
        assert!(!valid_deb_name("a"));
        assert!(!valid_deb_name("+abc"));
        assert!(valid_rpm_name("NetworkManager"));
        assert!(valid_rpm_name("perl-Data-Dumper"));
        assert!(valid_flatpak_id("org.gimp.GIMP"));
        assert!(valid_flatpak_id("com.github.tchx84.Flatseal"));
        assert!(valid_flatpak_id("io.github.some_user.App-Name"));
        assert!(!valid_flatpak_id("org.gimp"));
        assert!(!valid_flatpak_id("org..gimp.GIMP"));
        assert!(!valid_flatpak_id("org.1gimp.GIMP"));
        assert!(!valid_flatpak_id("org.gimp.GIMP/x86_64/stable"));
    }

    #[test]
    fn repos() {
        assert!(valid_repo_name("cachyos-extra-znver4"));
        assert!(valid_repo_name("updates-testing"));
        assert!(!valid_repo_name("-x"));
        assert!(!valid_repo_name("a/b"));
        assert!(!valid_repo_name("a b"));
    }

    #[test]
    fn argv_privilegiado_usa_pkexec_sin_shell() {
        let spec = CommandSpec::new("/usr/bin/pacman", &["-S", "--noconfirm", "--", "extra/firefox"]).root();
        assert_eq!(
            spec.argv(),
            vec!["/usr/bin/pkexec", "/usr/bin/pacman", "-S", "--noconfirm", "--", "extra/firefox"]
        );
        // Nada de "sh -c".
        assert!(!spec.argv().iter().any(|a| a == "sh" || a == "-c" || a.ends_with("/sh") || a.ends_with("/bash")));
    }

    #[test]
    fn argv_con_entorno_root() {
        let mut spec = CommandSpec::new("/usr/bin/apt-get", &["install", "-y", "--", "vlc"]).root();
        spec.root_env = vec![("DEBIAN_FRONTEND", "noninteractive")];
        assert_eq!(
            spec.argv(),
            vec!["/usr/bin/pkexec", "/usr/bin/env", "DEBIAN_FRONTEND=noninteractive", "/usr/bin/apt-get", "install", "-y", "--", "vlc"]
        );
    }

    #[test]
    fn system_bin_no_acepta_rutas() {
        assert_eq!(system_bin("../bin/sh"), None);
        assert_eq!(system_bin("/bin/sh"), None);
    }

    #[test]
    fn una_lectura_que_no_termina_se_corta() {
        let t0 = std::time::Instant::now();
        let e = run_capture_for(&CommandSpec::new("/usr/bin/sleep", &["30"]), Duration::from_millis(200)).unwrap_err();
        assert!(t0.elapsed() < Duration::from_secs(5), "se esperó {:?}", t0.elapsed());
        assert!(e.contains("sleep"), "{e}");
        let (code, out, _) = run_capture(&CommandSpec::new("/usr/bin/printf", &["hola"])).unwrap();
        assert_eq!((code, out.as_str()), (0, "hola"));
    }

    #[test]
    fn lineas_sin_guardar_la_salida() {
        let mut v = vec![];
        run_lines(&CommandSpec::new("/usr/bin/printf", &["a\\nb c\\n\\nd"]), LOCAL_TIMEOUT, |l| v.push(l.to_string())).unwrap();
        assert_eq!(v, vec!["a", "b c", "", "d"]);
    }

    #[test]
    fn streaming_separa_lineas() {
        let spec = CommandSpec::new("/usr/bin/printf", &["a\\rb\\nc\\n"]);
        let mut lines = vec![];
        let code = run_streaming(&spec, |l, _| lines.push(l.to_string())).unwrap();
        assert_eq!(code, 0);
        assert_eq!(lines, vec!["a", "b", "c"]);
    }
}
