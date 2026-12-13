//! Valoraciones y reseñas de ODRS (odrs.gnome.org), el servicio abierto que
//! usan GNOME Software y KDE Discover.
//!
//! Leer no envía ningún identificador. Escribir o borrar una reseña propia sí
//! necesita uno («user_hash»): es un número aleatorio que se crea la primera
//! vez que publicas y se guarda en tu equipo; no sale de nada tuyo (ni cuenta,
//! ni correo, ni machine-id). Votar o denunciar reseñas no se ofrece: el
//! servidor aplica esos votos a otra reseña de la app (fallo de ODRS).

use crate::http;
use crate::model::Review;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::Read;

const API: &str = "https://odrs.gnome.org/1.0/reviews/api";

/// Todas las valoraciones (un JSON de ~2 MB): id -> votos de 1 a 5 estrellas.
pub fn fetch_ratings() -> Result<Vec<(String, [u32; 5])>, String> {
    let v = http::get_json(&format!("{API}/ratings"))?;
    parse_ratings(&v)
}

pub fn parse_ratings(v: &Value) -> Result<Vec<(String, [u32; 5])>, String> {
    let obj = v.as_object().ok_or_else(|| tr!("Respuesta de ODRS inesperada"))?;
    let n = |r: &Value, k: &str| r.get(k).and_then(|x| x.as_u64()).unwrap_or(0).min(u32::MAX as u64) as u32;
    Ok(obj
        .iter()
        .filter(|(k, _)| k.len() <= 255)
        .map(|(k, r)| (k.clone(), [n(r, "star1"), n(r, "star2"), n(r, "star3"), n(r, "star4"), n(r, "star5")]))
        .filter(|(_, s)| s.iter().any(|x| *x > 0))
        .collect())
}

/// Idioma del sistema para ODRS (es_ES), sin la codificación.
pub fn locale() -> String {
    let l = std::env::var("LC_MESSAGES").or_else(|_| std::env::var("LANG")).unwrap_or_default();
    let l = l.split(['.', '@']).next().unwrap_or("").to_string();
    if l.is_empty() || l == "C" || l == "POSIX" {
        "en_US".into()
    } else {
        l
    }
}

/// Reseñas de un paquete. ODRS amplía la búsqueda por su cuenta (mezcla
/// Flatpak, Snap y distro), así que se filtran: solo las de `keys`.
pub fn fetch_reviews(keys: &[String], distro: &str) -> Result<Vec<Review>, String> {
    let Some((first, rest)) = keys.split_first() else { return Ok(vec![]) };
    let body = json!({
        "app_id": first,
        "compat_ids": rest,
        "locale": locale(),
        "distro": distro,
        "version": "unknown",
        "limit": 100,
    });
    let v = http::post_json(&format!("{API}/fetch"), &body)?;
    let mine = load_identity().map(|i| i.reviews.iter().map(|r| r.id).collect::<Vec<_>>()).unwrap_or_default();
    let mut list = parse_reviews(&v, keys);
    for r in &mut list {
        r.mine = mine.contains(&r.id);
    }
    // Las tuyas, primero.
    list.sort_by_key(|r| !r.mine);
    Ok(list)
}

/// Identidad anónima para publicar en ODRS y las reseñas publicadas con ella.
#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Identity {
    pub user_hash: String,
    #[serde(default)]
    pub reviews: Vec<MyReview>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct MyReview {
    pub id: i64,
    pub app_id: String,
}

fn identity_path() -> std::path::PathBuf {
    crate::paths::data_home().join("linux-store").join("odrs.json")
}

pub fn load_identity() -> Option<Identity> {
    let t = std::fs::read_to_string(identity_path()).ok()?;
    serde_json::from_str::<Identity>(&t).ok().filter(|i| valid_hash(&i.user_hash))
}

fn valid_hash(h: &str) -> bool {
    h.len() == 40 && h.bytes().all(|b| b.is_ascii_hexdigit())
}

fn save_identity(i: &Identity) -> Result<(), String> {
    let p = identity_path();
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let t = serde_json::to_string_pretty(i).map_err(|e| e.to_string())?;
    let tmp = p.with_extension("tmp");
    std::fs::write(&tmp, t).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, &p).map_err(|e| e.to_string())
}

/// Identidad existente o una nueva, aleatoria (/dev/urandom).
fn identity() -> Result<Identity, String> {
    if let Some(i) = load_identity() {
        return Ok(i);
    }
    let mut b = [0u8; 20];
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).map_err(|e| tr!("No se pudo generar el identificador: {e}", e = e))?;
    let i = Identity { user_hash: b.iter().map(|x| format!("{x:02x}")).collect(), reviews: vec![] };
    save_identity(&i)?;
    Ok(i)
}

/// Lo que se publica. Se valida aquí con las mismas reglas que el servidor.
pub struct NewReview<'a> {
    pub app_id: &'a str,
    pub stars: u8,
    pub summary: &'a str,
    pub description: &'a str,
    pub user_display: &'a str,
    pub version: &'a str,
    pub distro: &'a str,
}

pub fn check(r: &NewReview) -> Result<(), String> {
    let (s, d) = (r.summary.trim(), r.description.trim());
    if !(1..=5).contains(&r.stars) {
        return Err(tr!("Elige de 1 a 5 estrellas."));
    }
    if s.chars().count() < 2 || s.chars().count() > 70 {
        return Err(tr!("El título debe tener entre 2 y 70 caracteres."));
    }
    if d.chars().count() < 2 || d.chars().count() > 3000 {
        return Err(tr!("El texto debe tener entre 2 y 3000 caracteres."));
    }
    if s.contains('<') || d.contains('<') {
        return Err(tr!("ODRS no acepta el carácter «<»."));
    }
    if r.user_display.chars().count() > 60 {
        return Err(tr!("El nombre es demasiado largo (máximo 60)."));
    }
    if r.version.trim().is_empty() {
        return Err(tr!("Solo se pueden reseñar apps instaladas."));
    }
    Ok(())
}

fn ok_or_error(v: &Value) -> Result<(), String> {
    if v.get("success").and_then(|x| x.as_bool()) == Some(true) {
        Ok(())
    } else {
        let msg = v.get("msg").and_then(|x| x.as_str()).unwrap_or("unexpected response");
        Err(match msg {
            "already reviewed this app" => tr!("Ya publicaste una reseña de esta app."),
            "review contains taboo word" => tr!("ODRS rechazó la reseña por una palabra no permitida."),
            "account has been disabled due to abuse" => tr!("ODRS ha bloqueado este identificador."),
            _ => tr!("ODRS rechazó la operación: {msg}", msg = msg),
        })
    }
}

/// Publica una reseña. Devuelve su id en ODRS.
pub fn submit(r: &NewReview) -> Result<i64, String> {
    check(r)?;
    let mut me = identity()?;
    let name = r.user_display.trim();
    let body = json!({
        "app_id": r.app_id,
        "locale": locale(),
        "summary": r.summary.trim(),
        "description": r.description.trim(),
        "user_hash": me.user_hash,
        "version": r.version.trim(),
        "distro": r.distro,
        "rating": r.stars as u32 * 20,
        // "Unknown" es el valor que ODRS guarda como anónimo.
        "user_display": if name.is_empty() { "Unknown" } else { name },
    });
    let v = http::post_json_with_errors(&format!("{API}/submit"), &body)?;
    ok_or_error(&v)?;
    let id = v.get("review_id").and_then(|x| x.as_i64()).ok_or_else(|| tr!("ODRS no devolvió el id de la reseña"))?;
    me.reviews.push(MyReview { id, app_id: r.app_id.to_string() });
    save_identity(&me)?;
    Ok(id)
}

/// Borra una reseña tuya (solo las publicadas desde aquí).
pub fn remove(review_id: i64) -> Result<(), String> {
    let mut me = load_identity().ok_or_else(|| tr!("No hay reseñas tuyas publicadas desde Linux Store."))?;
    let app_id = me.reviews.iter().find(|r| r.id == review_id).map(|r| r.app_id.clone()).ok_or_else(|| tr!("Esa reseña no es tuya."))?;
    // La clave de firma (user_skey) la calcula ODRS para (user_hash, app_id):
    // se obtiene pidiendo las reseñas de esa app con tu identificador.
    let body = json!({"app_id": app_id, "locale": locale(), "distro": "-", "version": "unknown", "limit": 1, "user_hash": me.user_hash});
    let v = http::post_json(&format!("{API}/fetch"), &body)?;
    let skey = v
        .as_array()
        .and_then(|a| a.iter().find_map(|r| r.get("user_skey").and_then(|x| x.as_str())))
        .filter(|k| valid_hash(k))
        .ok_or_else(|| tr!("ODRS no devolvió la clave para borrar"))?
        .to_string();
    let body = json!({"review_id": review_id, "app_id": app_id, "user_hash": me.user_hash, "user_skey": skey});
    let v = http::post_json_with_errors(&format!("{API}/remove"), &body)?;
    ok_or_error(&v)?;
    me.reviews.retain(|r| r.id != review_id);
    save_identity(&me)
}

pub fn parse_reviews(v: &Value, keys: &[String]) -> Vec<Review> {
    let s = |r: &Value, k: &str| r.get(k).and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
    v.as_array()
        .map(|a| {
            a.iter()
                .filter(|r| keys.iter().any(|k| r.get("app_id").and_then(|x| x.as_str()) == Some(k.as_str())))
                .filter(|r| r.get("reported").and_then(|x| x.as_u64()).unwrap_or(0) == 0)
                .map(|r| Review {
                    id: r.get("review_id").and_then(|x| x.as_i64()).unwrap_or(0),
                    mine: false,
                    summary: s(r, "summary"),
                    description: s(r, "description"),
                    stars: ((r.get("rating").and_then(|x| x.as_u64()).unwrap_or(0) + 10) / 20).clamp(1, 5) as u8,
                    user: Some(s(r, "user_display")).filter(|u| !u.is_empty()).unwrap_or_else(|| tr!("Anónimo")),
                    distro: s(r, "distro"),
                    version: s(r, "version"),
                    date: r.get("date_created").and_then(|x| x.as_f64()).unwrap_or(0.0) as i64,
                })
                .filter(|r| !r.summary.is_empty() || !r.description.is_empty())
                .take(40)
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valida_como_el_servidor() {
        let ok = NewReview { app_id: "x", stars: 4, summary: "Muy buena", description: "Funciona bien", user_display: "", version: "1.0", distro: "CachyOS" };
        assert!(check(&ok).is_ok());
        assert!(check(&NewReview { stars: 0, ..ok }).is_err());
        assert!(check(&NewReview { summary: &"a".repeat(71), ..ok }).is_err());
        assert!(check(&NewReview { description: "x", ..ok }).is_err());
        assert!(check(&NewReview { description: "<script>", ..ok }).is_err());
        assert!(check(&NewReview { version: " ", ..ok }).is_err());
        assert!(valid_hash(&"ab".repeat(20)) && !valid_hash("zz") && !valid_hash(&"g".repeat(40)));
    }

    #[test]
    fn valoraciones() {
        let v = json!({"discord.desktop": {"star0": 0, "star1": 1, "star2": 0, "star3": 0, "star4": 2, "star5": 7, "total": 10}, "vacía": {"star0": 3}});
        let r = parse_ratings(&v).unwrap();
        assert_eq!(r, vec![("discord.desktop".to_string(), [1, 0, 0, 2, 7])]);
    }

    #[test]
    fn resenas_solo_del_paquete() {
        let v = json!([
            {"app_id": "firefox.desktop", "summary": "Bien", "description": "Va rápido", "rating": 80, "distro": "Arch Linux", "version": "1", "date_created": 1.0, "user_display": "a", "reported": 0},
            {"app_id": "org.mozilla.Firefox", "summary": "De Flathub", "rating": 20, "reported": 0},
            {"app_id": "firefox.desktop", "summary": "Denunciada", "rating": 20, "reported": 2},
            {"app_id": "firefox.desktop", "summary": "<b>sin nombre</b>", "rating": 100, "reported": 0}
        ]);
        let r = parse_reviews(&v, &["firefox.desktop".to_string()]);
        assert_eq!(r.len(), 2);
        assert_eq!((r[0].stars, r[0].distro.as_str()), (4, "Arch Linux"));
        assert_eq!((r[1].stars, r[1].user.as_str(), r[1].summary.as_str()), (5, "Anónimo", "<b>sin nombre</b>"));
    }
}
