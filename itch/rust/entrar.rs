//! Entrar con la cuenta de itch.io desde el navegador (OAuth con PKCE). La
//! contraseña se escribe en itch.io, nunca aquí. itch.io devuelve un código a
//! un puerto de este mismo equipo, y butler lo cambia por la sesión.
//! https://itch.io/docs/butler/launcher-integration.html

use super::config;
use super::problema::{Kind, Problem};
use base64::Engine;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Intento en curso: empezar otro (o cancelar) termina el anterior.
static TURN: AtomicU64 = AtomicU64::new(0);

pub fn cancel() {
    TURN.fetch_add(1, Ordering::SeqCst);
}

fn b64(b: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b)
}

fn random() -> Result<String, Problem> {
    let mut b = [0u8; 32];
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).map_err(|e| e.to_string())?;
    Ok(b64(&b))
}

pub struct Code {
    pub code: String,
    pub verifier: String,
    pub redirect: String,
}

/// Los parámetros de «GET /itch?code=…&state=… HTTP/1.1».
fn query(request: &str, path: &str) -> Option<Vec<(String, String)>> {
    let target = request.lines().next()?.strip_prefix("GET ")?.split(' ').next()?;
    let (p, q) = target.split_once('?')?;
    if p != path {
        return None;
    }
    let dec = |s: &str| {
        let b = s.replace('+', " ").into_bytes();
        let (mut out, mut i) = (vec![], 0);
        while i < b.len() {
            match b.get(i + 1..i + 3).filter(|_| b[i] == b'%').and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok()) {
                Some(x) => {
                    out.push(x);
                    i += 3;
                }
                None => {
                    out.push(b[i]);
                    i += 1;
                }
            }
        }
        String::from_utf8_lossy(&out).into_owned()
    };
    Some(q.split('&').filter_map(|kv| kv.split_once('=')).map(|(k, v)| (dec(k), dec(v))).collect())
}

/// Abre el navegador y espera (cinco minutos) a que vuelva con el código.
pub fn browser(open: impl FnOnce(&str) -> Result<(), String>) -> Result<Code, Problem> {
    let o = &config::get().oauth;
    if o.client_id.is_empty() {
        return Err(Problem::login());
    }
    let turn = TURN.fetch_add(1, Ordering::SeqCst) + 1;
    let l = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    l.set_nonblocking(true).map_err(|e| e.to_string())?;
    let port = l.local_addr().map_err(|e| e.to_string())?.port();
    let (verifier, state) = (random()?, random()?);
    let challenge = b64(&Sha256::digest(verifier.as_bytes()));
    let redirect = format!("http://127.0.0.1:{port}{}", o.redirect_path);
    let enc = |s: &str| s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect::<String>();
    open(&format!(
        "{}?client_id={}&scope={}&redirect_uri={}&response_type=code&state={state}&code_challenge={challenge}&code_challenge_method=S256",
        o.authorize,
        enc(&o.client_id),
        enc(&o.scope),
        enc(&redirect)
    ))?;
    let until = Instant::now() + Duration::from_secs(300);
    while Instant::now() < until {
        if TURN.load(Ordering::SeqCst) != turn {
            return Err(Problem::new(Kind::Cancelled, tr!("Cancelado.")));
        }
        let Ok((mut s, _)) = l.accept() else {
            std::thread::sleep(Duration::from_millis(150));
            continue;
        };
        let _ = s.set_nonblocking(false);
        let _ = s.set_read_timeout(Some(Duration::from_secs(3)));
        let mut buf = [0u8; 8192];
        let n = s.read(&mut buf).unwrap_or(0);
        let q = query(&String::from_utf8_lossy(&buf[..n]), &o.redirect_path);
        let get = |k: &str| q.as_ref().and_then(|q| q.iter().find(|x| x.0 == k)).map(|x| x.1.clone());
        // Quien no traiga el mismo «state» no viene de lo que se ha abierto.
        let ours = get("state").is_some_and(|x| x == state);
        let text = match (ours, get("code")) {
            (true, Some(_)) => tr!("Listo. Ya puedes cerrar esta página y volver a Linux Store."),
            (true, None) => tr!("No se ha dado permiso. Puedes cerrar esta página."),
            _ => "404".into(),
        };
        let body = format!("<!doctype html><meta charset=utf-8><title>Linux Store</title><body style=\"font:18px system-ui;display:grid;place-items:center;height:90vh\"><p>{text}</p>");
        let _ = s.write_all(format!("HTTP/1.1 {}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", if ours { "200 OK" } else { "404 Not Found" }, body.len()).as_bytes());
        if ours {
            return match get("code") {
                Some(code) => Ok(Code { code, verifier, redirect }),
                None => Err(Problem::new(Kind::Cancelled, tr!("No se ha dado permiso en itch.io.")).with(get("error").unwrap_or_default())),
            };
        }
    }
    Err(Problem::new(Kind::Cancelled, tr!("Se ha acabado el tiempo para entrar. Vuelve a intentarlo.")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn respuesta_del_navegador() {
        let q = query("GET /itch?code=a%2Bb+c&state=x HTTP/1.1\r\nHost: x\r\n", "/itch").unwrap();
        assert_eq!(q, [("code".to_string(), "a+b c".to_string()), ("state".into(), "x".into())]);
        for bad in ["GET /otra?code=a HTTP/1.1", "POST /itch?code=a HTTP/1.1", "GET /itch HTTP/1.1", "", "GET /itch?%zz=%"] {
            assert!(query(bad, "/itch").is_none_or(|q| q.iter().all(|x| x.0 != "code")), "{bad}");
        }
    }

    #[test]
    fn azar() {
        assert!(random().unwrap() != random().unwrap() && random().unwrap().len() == 43);
    }
}
