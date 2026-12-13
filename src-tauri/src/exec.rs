//! Construcción y ejecución de comandos.
//!
//! Reglas duras:
//! - Nunca se pasa por un shell. Programa con ruta absoluta + `Vec<String>`.
//! - Los argumentos variables son solo nombres de paquete o app-ids que han
//!   pasado por los validadores de este módulo.
//! - Root solo con `pkexec` (polkit). El entorno se limpia.

use std::path::Path;
use std::process::{Command, Stdio};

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
}

impl CommandSpec {
    pub fn new(program: impl Into<String>, args: &[&str]) -> Self {
        CommandSpec {
            program: program.into(),
            args: args.iter().map(|s| s.to_string()).collect(),
            privileged: false,
            root_env: vec![],
        }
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
            if let Ok(v) = std::env::var(k) {
                c.env(k, v);
            }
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

/// Ejecuta sin privilegios y devuelve (código, stdout, stderr). Para lecturas.
pub fn run_capture(spec: &CommandSpec) -> Result<(i32, String, String), String> {
    if spec.privileged {
        return Err(tr!("run_capture no admite comandos privilegiados"));
    }
    let out = spec
        .to_command()
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| tr!("No se pudo ejecutar {a}: {e}", a = spec.program, e = e))?;
    Ok((
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    ))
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

#[cfg(test)]
mod tests {
    use super::*;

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
    fn streaming_separa_lineas() {
        let spec = CommandSpec::new("/usr/bin/printf", &["a\\rb\\nc\\n"]);
        let mut lines = vec![];
        let code = run_streaming(&spec, |l, _| lines.push(l.to_string())).unwrap();
        assert_eq!(code, 0);
        assert_eq!(lines, vec!["a", "b", "c"]);
    }
}
