//! Cliente HTTPS. Solo https, certificados verificados (rustls + webpki-roots),
//! sin cookies, sin telemetría, y solo hacia hosts permitidos.

use std::io::Read;
use std::sync::OnceLock;
use std::time::Duration;

/// Hosts a los que la app habla para metadatos (API): Flathub y ODRS
/// (reseñas, el mismo servicio que usan GNOME Software y KDE Discover).
pub const API_HOSTS: &[&str] = &["flathub.org", "dl.flathub.org", "odrs.gnome.org"];
/// Los de la pestaña GitHub: su API y los dos servicios que avisan de archivos
/// maliciosos (CIRCL) y puntúan proyectos (OpenSSF Scorecard).
pub const GITHUB_HOSTS: &[&str] = &["api.github.com", "api.scorecard.dev", "hashlookup.circl.lu"];

const MAX_JSON: u64 = 32 * 1024 * 1024;
pub const MAX_IMAGE: u64 = 12 * 1024 * 1024;

fn agent() -> &'static ureq::Agent {
    static A: OnceLock<ureq::Agent> = OnceLock::new();
    A.get_or_init(|| {
        ureq::AgentBuilder::new()
            .https_only(true)
            .redirects(3)
            .timeout_connect(Duration::from_secs(10))
            .timeout(Duration::from_secs(60))
            .user_agent(concat!("LinuxStore/", env!("CARGO_PKG_VERSION")))
            .build()
    })
}

/// ¿Es una dirección de internet, y no del propio equipo o de la red de casa?
fn public_ip(ip: std::net::IpAddr) -> bool {
    use std::net::IpAddr::*;
    match ip {
        V4(v) => !(v.is_private() || v.is_loopback() || v.is_link_local() || v.is_unspecified() || v.is_broadcast() || v.is_multicast() || v.octets()[0] == 100 && v.octets()[1] & 0xc0 == 64),
        V6(v) => match v.to_ipv4_mapped() {
            Some(v4) => public_ip(V4(v4)),
            None => !(v.is_loopback() || v.is_unspecified() || v.is_multicast() || v.segments()[0] & 0xfe00 == 0xfc00 || v.segments()[0] & 0xffc0 == 0xfe80),
        },
    }
}

/// Para bajar archivos grandes de sitios que elige el usuario (un enlace de
/// un README): sin límite de tiempo total, y sin poder apuntar a su red.
fn file_agent() -> &'static ureq::Agent {
    static A: OnceLock<ureq::Agent> = OnceLock::new();
    A.get_or_init(|| {
        ureq::AgentBuilder::new()
            .https_only(true)
            .redirects(8)
            .timeout_connect(Duration::from_secs(10))
            .timeout_read(Duration::from_secs(30))
            .user_agent(concat!("LinuxStore/", env!("CARGO_PKG_VERSION")))
            .resolver(|addr: &str| -> std::io::Result<Vec<std::net::SocketAddr>> {
                let v: Vec<_> = std::net::ToSocketAddrs::to_socket_addrs(addr)?.filter(|a| public_ip(a.ip())).collect();
                if v.is_empty() {
                    return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "dirección no pública"));
                }
                Ok(v)
            })
            .build()
    })
}

/// Abre una descarga: quien llama lee el cuerpo (o lo suelta sin leerlo).
pub fn open_file(url: &str) -> Result<ureq::Response, String> {
    if https_host(url).is_none() {
        return Err(tr!("Solo https"));
    }
    match file_agent().get(url).call() {
        Ok(r) => Ok(r),
        Err(ureq::Error::Status(404 | 410, _)) => Err(tr!("Ese archivo ya no existe.")),
        Err(e) => Err(tr!("Error de red: {e}", e = e)),
    }
}

/// GET a la API de GitHub y a los servicios de reputación, con el código de
/// la respuesta (404 y los límites de uso significan algo).
pub fn get_status(url: &str, accept: &str) -> Result<(u16, ureq::Response), String> {
    if !host_allowed(url, GITHUB_HOSTS) {
        return Err(tr!("URL no permitida: {url}", url = url));
    }
    match agent().get(url).set("Accept", accept).timeout(Duration::from_secs(20)).call() {
        Ok(r) | Err(ureq::Error::Status(_, r)) => Ok((r.status(), r)),
        Err(e) => Err(tr!("Error de red: {e}", e = e)),
    }
}

/// ¿Sigue estando este proyecto de GitHub? Se mira su página, no la API: no gasta
/// las consultas que da. None si no se ha podido saber.
pub fn on_github(name: &str) -> Option<bool> {
    match agent().head(&format!("https://github.com/{name}")).timeout(Duration::from_secs(20)).call() {
        Ok(_) => Some(true),
        Err(ureq::Error::Status(404, _)) => Some(false),
        Err(_) => None,
    }
}

pub fn body(resp: ureq::Response) -> Result<String, String> {
    let mut s = String::new();
    resp.into_reader().take(MAX_JSON).read_to_string(&mut s).map_err(|e| e.to_string())?;
    Ok(s)
}

/// Host de una URL https://host[:puerto]/... (en minúsculas). None si no es https.
pub fn https_host(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://")?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    if authority.contains('@') || authority.is_empty() {
        return None; // nada de user:pass@host
    }
    let host = authority.split(':').next()?.to_ascii_lowercase();
    if host.is_empty() || !host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-') {
        return None;
    }
    Some(host)
}

pub fn host_allowed(url: &str, allow: &[&str]) -> bool {
    https_host(url).is_some_and(|h| allow.iter().any(|a| *a == h))
}

pub fn get_json(url: &str) -> Result<serde_json::Value, String> {
    if !host_allowed(url, API_HOSTS) {
        return Err(tr!("URL no permitida: {url}", url = url));
    }
    let resp = agent().get(url).call().map_err(|e| tr!("Error de red: {e}", e = e))?;
    let mut s = String::new();
    resp.into_reader()
        .take(MAX_JSON)
        .read_to_string(&mut s)
        .map_err(|e| e.to_string())?;
    serde_json::from_str(&s).map_err(|e| tr!("Respuesta inválida: {e}", e = e))
}

/// POST de JSON que lee la respuesta directamente en `T`, sin guardar antes
/// el texto entero.
pub fn post_typed<T: serde::de::DeserializeOwned>(url: &str, body: &serde_json::Value) -> Result<T, String> {
    if !host_allowed(url, API_HOSTS) {
        return Err(tr!("URL no permitida: {url}", url = url));
    }
    let resp = agent()
        .post(url)
        .set("Content-Type", "application/json")
        .send_string(&body.to_string())
        .map_err(|e| tr!("Error de red: {e}", e = e))?;
    serde_json::from_reader(std::io::BufReader::new(resp.into_reader().take(MAX_JSON))).map_err(|e| tr!("Respuesta inválida: {e}", e = e))
}

pub fn post_json(url: &str, body: &serde_json::Value) -> Result<serde_json::Value, String> {
    post_typed(url, body)
}

/// Como post_json, pero si el servidor responde con un error 4xx que trae
/// JSON (ODRS: {"success": false, "msg": "..."}), devuelve ese JSON para que
/// se pueda mostrar el motivo.
pub fn post_json_with_errors(url: &str, body: &serde_json::Value) -> Result<serde_json::Value, String> {
    if !host_allowed(url, API_HOSTS) {
        return Err(tr!("URL no permitida: {url}", url = url));
    }
    let resp = match agent().post(url).set("Content-Type", "application/json").send_string(&body.to_string()) {
        Ok(r) => r,
        Err(ureq::Error::Status(code, r)) if (400..500).contains(&code) => r,
        Err(e) => return Err(tr!("Error de red: {e}", e = e)),
    };
    let mut s = String::new();
    resp.into_reader().take(MAX_JSON).read_to_string(&mut s).map_err(|e| e.to_string())?;
    serde_json::from_str(&s).map_err(|e| tr!("Respuesta inválida: {e}", e = e))
}

/// Descarga un archivo cuya dirección empieza por `base`. GitHub redirige sus
/// archivos a otro servidor: lo que se baja así debe ir firmado.
pub fn get_bytes_from(url: &str, base: &str, max: u64) -> Result<Vec<u8>, String> {
    if !url.starts_with(base) || https_host(url).is_none() {
        return Err(tr!("URL no permitida: {url}", url = url));
    }
    let resp = agent().get(url).timeout(Duration::from_secs(600)).call().map_err(|e| tr!("Error de red: {e}", e = e))?;
    let mut buf = Vec::new();
    resp.into_reader().take(max + 1).read_to_end(&mut buf).map_err(|e| e.to_string())?;
    if buf.len() as u64 > max {
        return Err(tr!("El archivo es demasiado grande"));
    }
    Ok(buf)
}

/// Descarga una imagen. El llamador decide si la URL es de confianza.
pub fn get_image(url: &str) -> Result<(Vec<u8>, String), String> {
    if https_host(url).is_none() {
        return Err(tr!("Solo https"));
    }
    let resp = agent().get(url).call().map_err(|e| tr!("Error de red: {e}", e = e))?;
    let ct = resp.content_type().to_ascii_lowercase();
    if !ct.starts_with("image/") {
        return Err(tr!("No es una imagen ({ct})", ct = ct));
    }
    let mut buf = Vec::new();
    resp.into_reader()
        .take(MAX_IMAGE + 1)
        .read_to_end(&mut buf)
        .map_err(|e| e.to_string())?;
    if buf.len() as u64 > MAX_IMAGE {
        return Err(tr!("Imagen demasiado grande"));
    }
    Ok((buf, ct))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_https_y_hosts_permitidos() {
        assert!(host_allowed("https://flathub.org/api/v2/search", API_HOSTS));
        assert!(host_allowed("https://dl.flathub.org/media/x.png", API_HOSTS));
        assert!(host_allowed("https://FLATHUB.org:443/api", API_HOSTS));
        assert!(!host_allowed("http://flathub.org/api", API_HOSTS));
        assert!(!host_allowed("https://flathub.org.evil.com/api", API_HOSTS));
        assert!(!host_allowed("https://evil.com/flathub.org", API_HOSTS));
        assert!(!host_allowed("https://flathub.org@evil.com/", API_HOSTS));
        assert!(!host_allowed("https://user:pw@flathub.org/", API_HOSTS));
        assert!(!host_allowed("ftp://flathub.org/", API_HOSTS));
        assert!(!host_allowed("https://", API_HOSTS));
        assert!(!host_allowed("https://fla thub.org/", API_HOSTS));
    }

    #[test]
    fn solo_direcciones_publicas() {
        for ip in ["127.0.0.1", "192.168.1.1", "10.0.0.1", "169.254.169.254", "100.64.0.1", "0.0.0.0", "::1", "fe80::1", "fd00::1", "::ffff:127.0.0.1"] {
            assert!(!public_ip(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["140.82.121.4", "1.1.1.1", "2606:50c0:8000::153"] {
            assert!(public_ip(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn host_parse() {
        assert_eq!(https_host("https://a.b.c/x?y#z").as_deref(), Some("a.b.c"));
        assert_eq!(https_host("https://a.b.c?y").as_deref(), Some("a.b.c"));
        assert_eq!(https_host("http://a.b.c"), None);
    }
}
