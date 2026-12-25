//! El registro: qué ha fallado y cuándo, en un archivo que se puede abrir desde
//! los avisos y desde Ajustes. Se queda en este equipo. Ni claves ni el nombre
//! de la carpeta personal llegan a él: está pensado para poder enseñárselo a otro.

use crate::keep::Hold;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Al llegar aquí se empieza otro y se guarda el anterior.
const MAX: u64 = 512 * 1024;
const LINE: usize = 2000;

/// Escribe una línea en el registro, y en la terminal si la hay.
#[macro_export]
macro_rules! note {
    ($($a:tt)*) => { $crate::journal::write(&format!($($a)*)) };
}

pub fn folder() -> PathBuf {
    let d = crate::paths::state_home().join("linux-store");
    let _ = std::fs::create_dir_all(&d);
    d
}

fn file(d: &Path) -> PathBuf {
    d.join("registro.log")
}

/// Sin lo que no debe salir de aquí: claves y sesiones, y quién es el usuario.
fn clean(text: &str, home: &str) -> String {
    const SECRET: [&str; 9] = ["api_key", "apikey", "x-api-key", "access_token", "token", "secret", "client_secret", "password", "authorization"];
    let mut out = String::new();
    let mut hide = false;
    for w in text.split_inclusive(|c: char| c.is_whitespace() || matches!(c, '&' | '?' | ',' | ';' | '{' | '}')) {
        let low = w.to_lowercase();
        let end = w.trim_end_matches(|c: char| c.is_whitespace() || matches!(c, '&' | '?' | ',' | ';' | '{' | '}'));
        if hide && !end.is_empty() && low.trim() != "bearer" {
            out.push_str("***");
            out.push_str(&w[end.len()..]);
            hide = false;
            continue;
        }
        // «code» solo en una dirección: «exit code: 1» no es ningún secreto.
        let name = |i: usize| low.get(..i).map(|s| s.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-')).is_some_and(|s| SECRET.contains(&s) || s == "code" && low[i..].starts_with('='));
        match end.find(['=', ':']).filter(|i| name(*i)) {
            Some(i) if end.len() > i + 1 => {
                out.push_str(&w[..=i]);
                out.push_str("***");
                out.push_str(&w[end.len()..]);
            }
            found => {
                hide = hide || found.is_some() || low.trim() == "bearer";
                out.push_str(w);
            }
        }
    }
    let out = if home.len() > 1 { out.replace(home, "~") } else { out };
    out.chars().map(|c| if c == '\n' { '⏎' } else if c.is_control() { ' ' } else { c }).take(LINE).collect()
}

fn add(d: &Path, line: &str) -> std::io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    static BUSY: Mutex<()> = Mutex::new(());
    let _g = BUSY.hold();
    let p = file(d);
    if std::fs::metadata(&p).is_ok_and(|m| m.len() > MAX) {
        std::fs::rename(&p, d.join("registro-anterior.log"))?;
    }
    // De una vez: dos ventanas de la tienda no mezclan sus líneas.
    std::fs::OpenOptions::new().create(true).append(true).mode(0o600).open(p)?.write_all(format!("{line}\n").as_bytes())
}

pub fn write(text: &str) {
    let line = clean(text, &std::env::var("HOME").unwrap_or_default());
    eprintln!("{line}");
    // Las pruebas no escriben en el registro de nadie.
    if !cfg!(test) {
        let _ = add(&folder(), &format!("{} {line}", crate::repair::when()));
    }
}

/// También los fallos que no se esperaban.
pub fn watch() {
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |i| {
        write(&format!("[fallo] {i}"));
        usual(i);
    }));
}

/// Un fallo de la interfaz.
#[tauri::command]
pub async fn note_ui(text: String) {
    write(&format!("[interfaz] {}", text.chars().take(LINE).collect::<String>()));
}

#[tauri::command]
pub async fn open_journal() -> Result<(), String> {
    crate::itch::show_folder(&folder()).map_err(|e| e.text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sin_secretos() {
        for (t, r) in [
            ("HTTP 503 https://itch.io/games.xml?page=2", "HTTP 503 https://itch.io/games.xml?page=2"),
            ("GET https://api.itch.io/x?api_key=abc123&page=1", "GET https://api.itch.io/x?api_key=***&page=1"),
            ("Authorization: Bearer abc123 fin", "Authorization: Bearer *** fin"),
            ("{\"token\":\"abc123\",\"a\":1}", "{\"token\":***,\"a\":1}"),
            ("x-api-key: abc123", "x-api-key: ***"),
            ("exit code: 1; /cb?code=abc", "exit code: 1; /cb?code=***"),
            ("no se pudo leer /home/ana/.config/x", "no se pudo leer ~/.config/x"),
            ("dos\nlíneas", "dos⏎líneas"),
        ] {
            assert_eq!(clean(t, "/home/ana"), r, "{t}");
        }
    }

    #[test]
    fn da_la_vuelta() {
        let d = std::env::temp_dir().join(format!("ls-registro-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(file(&d), vec![b'x'; MAX as usize + 1]).unwrap();
        add(&d, "nueva").unwrap();
        add(&d, "otra").unwrap();
        assert_eq!(std::fs::read_to_string(file(&d)).unwrap(), "nueva\notra\n");
        assert!(d.join("registro-anterior.log").exists());
        let _ = std::fs::remove_dir_all(d);
    }
}
