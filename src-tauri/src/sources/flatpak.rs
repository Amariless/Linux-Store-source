//! Flathub. Metadatos desde la API pública (https://flathub.org/api/v2);
//! la instalación siempre con `flatpak` y el remoto `flathub` con su
//! verificación GPG. Funciona igual en cualquier distro.
//!
//! Lo que no es propio de Flathub (comprobar el remoto, añadirlo, listar,
//! quitar, actualizar) sirve para cualquier otro repositorio de Flatpak: cada
//! uno es un `Remote` con su dirección y su clave (ver `elementary.rs`).

use crate::keep::Hold;
use super::*;
use crate::exec::{run_capture, run_capture_for, system_bin, valid_flatpak_id, CommandSpec, NETWORK_TIMEOUT};
use crate::{http, pgp};
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

/// Un repositorio de Flatpak del que se instala. Todo es fijo: ni la dirección
/// ni la clave salen de internet.
pub struct Remote {
    pub kind: SourceKind,
    /// Nombre del remoto en `flatpak remotes`.
    pub name: &'static str,
    /// Como se le llama en los avisos.
    pub title: &'static str,
    /// Direcciones con las que se acepta (la primera es la de ahora).
    pub urls: &'static [&'static str],
    /// Descripción oficial del repositorio (dirección y clave).
    pub repo_file: &'static str,
    /// Huella de la clave con la que firma.
    pub key: &'static str,
}

pub static FLATHUB: Remote = Remote {
    kind: SourceKind::Flatpak,
    name: "flathub",
    title: "Flathub",
    urls: &["https://dl.flathub.org/repo/"],
    repo_file: "https://dl.flathub.org/repo/flathub.flatpakrepo",
    key: "6E5C05D979C76DAF93C081354184DD4D907A7CAE",
};

impl Remote {
    fn url_ok(&self, url: &str) -> bool {
        self.urls.iter().any(|u| u.trim_end_matches('/') == url.trim_end_matches('/'))
    }
}

const API: &str = "https://flathub.org/api/v2";

pub struct Flatpak {
    pub remote: &'static Remote,
    details: Mutex<HashMap<String, (Value, Value)>>,
}

pub fn repo_dir(scope: FlatpakScope) -> PathBuf {
    match scope {
        FlatpakScope::System => std::env::var_os("FLATPAK_SYSTEM_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/var/lib/flatpak"))
            .join("repo"),
        FlatpakScope::User => std::env::var_os("FLATPAK_USER_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| crate::paths::data_home().join("flatpak"))
            .join("repo"),
    }
}

/// Comprueba la sección `[remote "…"]` del config de un repo OSTree.
/// Devuelve Err(motivo) si no se puede instalar con seguridad.
pub fn check_remote_config(config: &str, r: &Remote) -> Result<(), String> {
    let sections = parse_ini(config);
    let Some((_, kv)) = sections.iter().find(|(s, _)| s == &format!("remote \"{}\"", r.name)) else {
        return Err(tr!("El remoto «{remote}» no está configurado en esta instalación.", remote = r.name));
    };
    let url = kv.get("url").map(|s| s.as_str()).unwrap_or("");
    if !r.url_ok(url) {
        return Err(tr!("El remoto «{remote}» apunta a «{url}» en vez de {good}.", remote = r.name, url = url, good = r.urls[0]));
    }
    for key in ["gpg-verify", "gpg-verify-summary"] {
        if kv.get(key).and_then(|v| truthy(v)) == Some(false) {
            return Err(tr!("El remoto «{remote}» tiene {key}=false: no se verificarían las firmas.", remote = r.name, key = key));
        }
    }
    if kv.get("xa.disable").and_then(|v| truthy(v)) == Some(true) {
        return Err(tr!("El remoto «{remote}» está desactivado.", remote = r.name));
    }
    Ok(())
}

/// Si se pueden instalar apps de Flathub en este equipo.
#[derive(serde::Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Flathub {
    Ready,
    /// Flatpak está, pero nadie ha añadido Flathub (Debian, Ubuntu…).
    NoRemote,
    NoFlatpak,
    /// Hay un remoto «flathub» que no es de fiar o está desactivado: no se toca.
    Blocked,
}

pub fn flathub_state() -> Flathub {
    if system_bin("flatpak").is_none() {
        return Flathub::NoFlatpak;
    }
    let fp = Flatpak::new();
    if fp.ready_scope().is_some() {
        Flathub::Ready
    } else if fp.named() {
        Flathub::Blocked
    } else {
        Flathub::NoRemote
    }
}

const SCOPES: [FlatpakScope; 2] = [FlatpakScope::System, FlatpakScope::User];

/// La descripción del repositorio es la que se espera: su dirección y, sobre
/// todo, su clave. Si la clave no es la conocida, no se añade.
pub fn check_repo_file(text: &str, r: &Remote) -> Result<(), String> {
    let sections = parse_ini(text);
    let kv = sections.iter().find(|(s, _)| s == "Flatpak Repo").map(|(_, kv)| kv).ok_or_else(|| tr!("El archivo de {store} no tiene el formato esperado.", store = r.title))?;
    let url = kv.get("Url").map(|u| u.as_str()).unwrap_or("");
    if !r.url_ok(url) {
        return Err(tr!("El archivo de {store} apunta a otra dirección: {url}", store = r.title, url = url));
    }
    let key = kv.get("GPGKey").and_then(|k| pgp::decode(k)).unwrap_or_default();
    if pgp::key_fingerprints(&key) != [r.key] {
        return Err(tr!("La clave que ha enviado el servidor no es la de {store}: no se añade.", store = r.title));
    }
    Ok(())
}

pub fn build_remote_add(bin: &str, r: &Remote, file: &str) -> CommandSpec {
    CommandSpec::new(bin, &["remote-add", "--user", "--if-not-exists", "--from", r.name, file])
}

/// Añade el repositorio para este usuario (no hace falta ser administrador),
/// solo si su clave es la conocida. `probe`: en una instalación aparte, para
/// preguntar por él sin tocar la del usuario.
pub fn add_remote(r: &'static Remote, probe: Option<&std::path::Path>) -> Result<(), String> {
    let bin = system_bin("flatpak").ok_or_else(|| tr!("flatpak no está instalado"))?;
    let body = http::get_bytes_from(r.repo_file, r.repo_file, 64 * 1024)?;
    let text = String::from_utf8_lossy(&body);
    check_repo_file(&text, r)?;
    let file = crate::paths::cache_dir().join(format!("{}{}.flatpakrepo", r.name, if probe.is_some() { "-consulta" } else { "" }));
    std::fs::write(&file, text.as_bytes()).map_err(|e| e.to_string())?;
    let mut spec = build_remote_add(&bin, r, &file.to_string_lossy());
    if let Some(dir) = probe {
        spec = spec.env("FLATPAK_USER_DIR", dir.to_string_lossy());
    }
    let out = run_capture_for(&spec, NETWORK_TIMEOUT);
    let _ = std::fs::remove_file(&file);
    let (code, _, err) = out?;
    if code != 0 {
        return Err(tr!("No se pudo añadir {store}: {e}", store = r.title, e = err.trim()));
    }
    if probe.is_some() {
        return Ok(());
    }
    Flatpak::with(r).verify_scope(FlatpakScope::User).map(|_| ())
}

/// HTML sencillo de AppStream (<p>, <ul><li>) a párrafos de texto plano.
pub fn html_to_paragraphs(html: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut chars = html.chars().peekable();
    let flush = |cur: &mut String, out: &mut Vec<String>| {
        let t = cur.split_whitespace().collect::<Vec<_>>().join(" ");
        if !t.is_empty() && t != "•" {
            out.push(t);
        }
        cur.clear();
    };
    while let Some(c) = chars.next() {
        if c == '<' {
            let mut tag = String::new();
            for t in chars.by_ref() {
                if t == '>' {
                    break;
                }
                tag.push(t);
            }
            let name = tag.trim_start_matches('/').split_whitespace().next().unwrap_or("").to_ascii_lowercase();
            match name.as_str() {
                "p" | "ul" | "ol" | "br" | "br/" => flush(&mut cur, &mut out),
                "li" => {
                    flush(&mut cur, &mut out);
                    if !tag.starts_with('/') {
                        cur.push_str("• ");
                    }
                }
                _ => {}
            }
        } else if c == '&' {
            let mut ent = String::new();
            while let Some(&n) = chars.peek() {
                if n == ';' || ent.len() > 8 {
                    break;
                }
                ent.push(n);
                chars.next();
            }
            if chars.peek() == Some(&';') {
                chars.next();
            }
            cur.push(match ent.as_str() {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" | "#39" => '\'',
                "nbsp" => ' ',
                _ => ' ',
            });
        } else {
            cur.push(c);
        }
    }
    flush(&mut cur, &mut out);
    out
}

/// Resumen legible de los permisos de una app (metadata.permissions).
pub fn permissions_summary(perm: &Value) -> (Vec<String>, Vec<String>) {
    let mut list = vec![];
    let mut warn = vec![];
    let arr = |k: &str| -> Vec<String> {
        perm.get(k)
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
            .unwrap_or_default()
    };
    for s in arr("shared") {
        if s == "network" {
            list.push(tr!("Acceso a la red"));
        }
    }
    for s in arr("sockets") {
        list.push(match s.as_str() {
            "x11" | "fallback-x11" => tr!("Ventanas X11"),
            "wayland" => tr!("Ventanas Wayland"),
            "pulseaudio" => tr!("Sonido"),
            "system-bus" => {
                warn.push(tr!("Acceso completo al bus de sistema D-Bus."));
                tr!("Bus de sistema D-Bus")
            }
            "session-bus" => {
                warn.push(tr!("Acceso completo al bus de sesión D-Bus."));
                tr!("Bus de sesión D-Bus")
            }
            "ssh-auth" => tr!("Agente SSH"),
            "cups" => tr!("Impresión"),
            "pcsc" => tr!("Tarjetas inteligentes"),
            other => tr!("Socket: {other}", other = other),
        });
    }
    for d in arr("devices") {
        if d == "all" {
            warn.push(tr!("Acceso a todos los dispositivos (cámara, USB...)."));
        }
        list.push(tr!("Dispositivos: {d}", d = d));
    }
    for f in arr("filesystems") {
        let base = f.split(':').next().unwrap_or("");
        if matches!(base, "host" | "host-os" | "host-etc" | "home" | "~") {
            warn.push(tr!("Acceso a archivos: {f}", f = f));
        }
        list.push(tr!("Archivos: {f}", f = f));
    }
    (list, warn)
}

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string()
}

/// Capturas de Flathub: miniatura (~752 px de ancho) para el carrusel y la
/// versión grande (~1920 px) para ampliar. Flathub las sirve redimensionadas
/// desde su CDN, mucho más rápido que el original del autor.
pub fn pick_shots(app: &Value) -> Vec<Shot> {
    let mut out = vec![];
    let Some(arr) = app.get("screenshots").and_then(|x| x.as_array()) else { return out };
    for sc in arr.iter().take(8) {
        let sizes: Vec<(i64, i64, String)> = sc
            .get("sizes")
            .and_then(|x| x.as_array())
            .map(|v| {
                v.iter()
                    .map(|z| (s(z, "width").parse().unwrap_or(0), s(z, "height").parse().unwrap_or(0), s(z, "src")))
                    .filter(|(_, _, u)| http::host_allowed(u, http::API_HOSTS))
                    .collect()
            })
            .unwrap_or_default();
        let near = |target: i64| sizes.iter().min_by_key(|(w, _, _)| (w - target).abs()).cloned();
        if let (Some((w, h, thumb)), Some((_, _, full))) = (near(752), near(1920)) {
            out.push(Shot { thumb, full, w: w.max(0) as u32, h: h.max(0) as u32 });
        }
    }
    out
}

/// El icono más grande de Flathub (suele haber uno al doble de tamaño).
fn big_icon(app: &Value) -> Option<String> {
    let n = |v: &Value, k: &str| v[k].as_u64().unwrap_or(1).clamp(1, 4096);
    let icons = app.get("icons")?.as_array()?.iter();
    icons.filter(|i| http::host_allowed(i["url"].as_str().unwrap_or(""), http::API_HOSTS)).max_by_key(|i| n(i, "width") * n(i, "scale")).and_then(|i| i["url"].as_str()).map(String::from)
}

/// `?locale=es`: Flathub devuelve nombre, resumen y descripción traducidos
/// cuando los hay (y en inglés si no).
fn locale_query() -> String {
    crate::paths::lang().map(|l| format!("?locale={l}")).unwrap_or_default()
}

/// Una página de la búsqueda de Flathub. Con tipos (y no un JSON genérico) se
/// salta lo que no se usa, que es casi todo: descripciones, capturas…
#[derive(serde::Deserialize)]
struct Page {
    #[serde(default)]
    hits: Vec<MaybeHit>,
    #[serde(default, rename = "totalPages")]
    total_pages: u64,
}

/// Una ficha con un campo raro se salta ella sola, no la página entera.
#[derive(serde::Deserialize)]
#[serde(untagged)]
enum MaybeHit {
    Hit(Box<Hit>),
    Other(serde::de::IgnoredAny),
}

#[derive(serde::Deserialize, Default)]
#[serde(default)]
pub struct Hit {
    app_id: String,
    name: Option<String>,
    summary: Option<String>,
    icon: Option<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
    developer_name: Option<String>,
    main_categories: Option<OneOrMany>,
    keywords: Option<Vec<String>>,
    localized_keywords: Option<Vec<String>>,
    arches: Option<Vec<String>>,
    installs_last_month: Option<f64>,
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum OneOrMany {
    One(String),
    Many(Vec<String>),
}

/// Mapea un resultado de la API de búsqueda a una entrada del índice.
pub fn hit_to_entry(h: Hit) -> Option<AppEntry> {
    let id = h.app_id;
    if !valid_flatpak_id(&id) {
        return None;
    }
    let cats = match h.main_categories {
        Some(OneOrMany::One(s)) => vec![s],
        Some(OneOrMany::Many(v)) => v,
        None => vec![],
    };
    // Palabras clave originales y traducidas: se encuentra en los dos idiomas.
    let keywords = [h.keywords, h.localized_keywords].into_iter().flatten().flatten().collect::<Vec<_>>().join(" ");
    Some(AppEntry {
        source: "flatpak".into(),
        name: h.name.filter(|n| !n.is_empty()).unwrap_or_else(|| id.clone()),
        summary: h.summary.unwrap_or_default(),
        category: crate::appstream::main_category(&cats),
        icon: h.icon.filter(|i| http::host_allowed(i, http::API_HOSTS)),
        repo: Some(FLATHUB.name.into()),
        desktop: h.kind.as_deref() != Some("console-application"),
        popularity: ((h.installs_last_month.unwrap_or(0.0) + 1.0).log10() / 6.0).clamp(0.0, 1.0),
        keywords: format!("{id} {keywords} {}", h.developer_name.as_deref().unwrap_or_default()),
        developer: h.developer_name,
        appstream_id: Some(id.clone()),
        id,
        ..Default::default()
    })
}

/// Pide una página del catálogo. Un corte de red puntual se reintenta.
fn fetch_page(n: u64) -> Result<Page, String> {
    let body = serde_json::json!({ "query": "", "hits_per_page": 250, "page": n });
    let url = format!("{API}/search{}", locale_query());
    let mut wait = 1;
    loop {
        match http::post_typed(&url, &body) {
            Err(_) if wait <= 4 => std::thread::sleep(std::time::Duration::from_secs(wait)),
            r => return r,
        }
        wait *= 2;
    }
}

/// Entradas de una página que sirven para la arquitectura de este equipo.
fn page_entries(p: Page) -> Vec<AppEntry> {
    let arch = std::env::consts::ARCH;
    p.hits
        .into_iter()
        .filter_map(|h| match h {
            MaybeHit::Hit(h) => Some(*h),
            MaybeHit::Other(_) => None,
        })
        .filter(|h| h.arches.as_ref().is_none_or(|a| a.iter().any(|x| x == arch)))
        .filter_map(hit_to_entry)
        .collect()
}

// Sin --noninteractive: esa opción usa la transacción "silenciosa" de flatpak,
// que no informa del progreso. Con -y y la salida en una tubería, flatpak
// imprime una línea por cada cambio ("Installing 1/2… ███ 45%").
pub fn build_install(bin: &str, scope: FlatpakScope, r: &Remote, id: &str) -> CommandSpec {
    CommandSpec::new(bin, &["install", scope.flag(), "-y", "--", r.name, id])
}
/// Instalar desde un .flatpakref: flatpak añade su repositorio con la clave
/// GPG que trae y verifica todo con ella.
pub fn build_install_ref(bin: &str, scope: FlatpakScope, path: &str) -> CommandSpec {
    CommandSpec::new(bin, &["install", scope.flag(), "-y", "--noninteractive", "--from", path])
}

impl Flatpak {
    pub fn install_ref_step(&self, scope: FlatpakScope, path: &str) -> Result<CommandSpec, String> {
        Ok(build_install_ref(&self.bin()?, scope, path))
    }
}

/// Quita los componentes (runtimes, controladores) que ya no usa ninguna app.
/// flatpak los deja al desinstalar, y suelen ocupar mucho más que la app.
/// Cuenta con las apps de «user» y respeta los fijados con `flatpak pin`.
pub fn build_clean(bin: &str, scope: FlatpakScope) -> CommandSpec {
    CommandSpec::new(bin, &["uninstall", scope.flag(), "-y", "--unused"]).optional()
}
pub fn build_remove(bin: &str, scope: FlatpakScope, id: &str) -> CommandSpec {
    CommandSpec::new(bin, &["uninstall", scope.flag(), "-y", "--", id])
}
/// Los datos (~/.var/app) no se tocan: solo los borra --delete-data.
pub fn build_repair(bin: &str, scope: FlatpakScope, r: &Remote, id: &str) -> CommandSpec {
    CommandSpec::new(bin, &["install", scope.flag(), "--reinstall", "-y", "--", r.name, id])
}
pub fn build_update(bin: &str, scope: FlatpakScope, id: Option<&str>) -> CommandSpec {
    let mut c = CommandSpec::new(bin, &["update", scope.flag(), "-y"]);
    if let Some(id) = id {
        c = c.arg("--").arg(id);
    }
    c
}

impl Default for Flatpak {
    fn default() -> Self {
        Self::new()
    }
}

impl Flatpak {
    pub fn new() -> Self {
        Self::with(&FLATHUB)
    }

    pub fn with(remote: &'static Remote) -> Self {
        Flatpak { remote, details: Mutex::new(HashMap::new()) }
    }

    /// Instalación en la que el remoto está y se verifica.
    pub fn ready_scope(&self) -> Option<FlatpakScope> {
        SCOPES.into_iter().find(|s| self.verify_scope(*s).is_ok())
    }

    /// Hay un remoto con ese nombre, sea o no de fiar.
    pub fn named(&self) -> bool {
        let section = format!("[remote \"{}\"]", self.remote.name);
        SCOPES.iter().any(|s| std::fs::read_to_string(repo_dir(*s).join("config")).is_ok_and(|c| c.lines().any(|l| l.trim() == section)))
    }

    pub fn keyring(&self, scope: FlatpakScope) -> PathBuf {
        repo_dir(scope).join(format!("{}.trustedkeys.gpg", self.remote.name))
    }

    /// Se busca cada vez: puede instalarse con la tienda abierta.
    pub fn bin(&self) -> Result<String, String> {
        system_bin("flatpak").ok_or_else(|| tr!("flatpak no está instalado"))
    }

    pub fn verify_scope(&self, scope: FlatpakScope) -> Result<Vec<String>, String> {
        let dir = repo_dir(scope);
        let cfg = std::fs::read_to_string(dir.join("config"))
            .map_err(|_| tr!("No hay instalación Flatpak de {a} configurada.", a = if scope == FlatpakScope::System { "sistema" } else { "usuario" }))?;
        check_remote_config(&cfg, self.remote)?;
        let keyring = std::fs::read(self.keyring(scope)).unwrap_or_default();
        let keys = pgp::key_fingerprints(&keyring);
        if keys.is_empty() {
            return Err(tr!("No se encontró la clave GPG de {store} para esta instalación: no se puede verificar.", store = self.remote.title));
        }
        Ok(keys)
    }

    fn fetch_detail(&self, id: &str) -> Result<(Value, Value), String> {
        if !valid_flatpak_id(id) {
            return Err(tr!("App-id no válido"));
        }
        if let Some(d) = self.details.hold().get(id) {
            return Ok(d.clone());
        }
        let app = http::get_json(&format!("{API}/appstream/{id}{}", locale_query()))?;
        let summary = http::get_json(&format!("{API}/summary/{id}")).unwrap_or(Value::Null);
        let pair = (app, summary);
        self.details.hold().insert(id.to_string(), pair.clone());
        Ok(pair)
    }

    pub fn installed_scope(&self, id: &str) -> Option<FlatpakScope> {
        self.installed().ok()?.into_iter().find(|a| a.id == id).and_then(|a| a.scope.as_deref().and_then(FlatpakScope::parse))
    }
}

impl Flatpak {
    /// Flatpak no admite la misma app de dos repositorios a la vez.
    pub fn check_free(&self, id: &str) -> Result<(), String> {
        let (code, out, _) = run_capture(&CommandSpec::new(self.bin()?, &["list", "--app", "--columns=application,origin"]))?;
        let other = out.lines().filter_map(|l| l.split_once('\t')).find(|(a, o)| a.trim() == id && o.trim() != self.remote.name);
        match other.filter(|_| code == 0) {
            Some((_, o)) => Err(tr!("Ya la tienes instalada desde el remoto «{remote}» de Flatpak. Desinstálala antes de instalarla desde aquí.", remote = o.trim())),
            None => Ok(()),
        }
    }

    pub fn origin(&self, scope: FlatpakScope) -> String {
        if scope == FlatpakScope::System {
            tr!("Remoto «{remote}» (sistema)", remote = self.remote.name)
        } else {
            tr!("Remoto «{remote}» (usuario)", remote = self.remote.name)
        }
    }

    pub fn signing(&self, keys: &[String], scope: Option<FlatpakScope>) -> SigningInfo {
        SigningInfo {
            method: tr!("Commit OSTree firmado con GPG (verificado por flatpak)"),
            keys: keys.iter().map(|k| pgp::pretty(k)).collect(),
            detail: scope.map(|s| format!("Keyring: {}", self.keyring(s).display())),
        }
    }
}

impl Source for Flatpak {
    fn kind(&self) -> SourceKind {
        self.remote.kind
    }

    fn available(&self) -> bool {
        system_bin("flatpak").is_some()
    }

    fn catalog_stamp(&self) -> Option<String> {
        None
    }

    fn load_catalog(&self) -> Result<Vec<AppEntry>, String> {
        let mut all = vec![];
        self.load_batches(&mut |b| {
            all.extend(b);
            Ok(())
        })?;
        Ok(all)
    }

    /// Flathub devuelve las apps de más a menos instaladas: con la primera
    /// página ya se puede pintar la portada. El resto, de tres en tres.
    fn load_batches(&self, sink: Sink) -> Result<(), String> {
        let first = fetch_page(1)?;
        let total = first.total_pages.min(60);
        let entries = page_entries(first);
        if entries.is_empty() {
            return Err(tr!("Flathub no devolvió aplicaciones"));
        }
        sink(entries)?;
        let next = std::sync::atomic::AtomicU64::new(2);
        // Cola corta: no se acumulan páginas si guardar va más lento que bajar.
        let (tx, rx) = std::sync::mpsc::sync_channel::<Result<Vec<AppEntry>, String>>(1);
        std::thread::scope(|s| {
            for _ in 0..3 {
                let (tx, next) = (tx.clone(), &next);
                s.spawn(move || loop {
                    let n = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if n > total || tx.send(fetch_page(n).map(page_entries)).is_err() {
                        break;
                    }
                });
            }
            drop(tx);
            // Al primer error se suelta `rx` y los demás hilos paran.
            let rx = rx;
            for r in rx.iter() {
                sink(r?)?;
            }
            Ok(())
        })
    }

    fn installed(&self) -> Result<Vec<InstalledApp>, String> {
        let (code, out, err) = run_capture(&CommandSpec::new(
            self.bin()?,
            &["list", "--app", "--columns=application,name,version,installation,origin,size,options"],
        ))?;
        if code != 0 {
            return Err(err);
        }
        Ok(parse_list(&out, self.remote))
    }

    fn updates(&self) -> Result<(Vec<UpdateInfo>, Vec<String>), String> {
        let installed = self.installed()?;
        let mut ups = vec![];
        let mut notes = vec![];
        for scope in [FlatpakScope::System, FlatpakScope::User] {
            if !installed.iter().any(|a| a.scope.as_deref() == Some(scope.as_str())) {
                continue;
            }
            let spec = CommandSpec::new(
                self.bin()?,
                &["remote-ls", scope.flag(), "--updates", "--app", "--columns=application,version,download-size", self.remote.name],
            );
            match run_capture_for(&spec, NETWORK_TIMEOUT) {
                Ok((0, out, _)) => {
                    for l in out.lines() {
                        let t: Vec<&str> = l.split('\t').collect();
                        let id = t.first().copied().unwrap_or("").trim();
                        if !valid_flatpak_id(id) {
                            continue;
                        }
                        let cur = installed.iter().find(|a| a.id == id && a.scope.as_deref() == Some(scope.as_str()));
                        ups.push(UpdateInfo {
                            source: self.remote.kind.as_str().into(),
                            id: id.into(),
                            name: cur.map(|c| c.name.clone()).unwrap_or_else(|| id.into()),
                            current: cur.map(|c| c.version.clone()).unwrap_or_default(),
                            new: t.get(1).map(|s| s.trim().to_string()).unwrap_or_default(),
                            scope: Some(scope.as_str().into()),
                            size: t.get(2).and_then(|s| super::parse_si_size(s.trim())),
                            ..Default::default()
                        });
                    }
                }
                Ok((_, _, err)) => notes.push(format!("Flatpak ({}): {}", scope.as_str(), err.trim())),
                Err(e) => notes.push(e),
            }
        }
        Ok((ups, notes))
    }

    fn verify(&self) -> VerifyReport {
        let mut problems = vec![];
        let mut notes = vec![];
        let mut any = false;
        for scope in [FlatpakScope::System, FlatpakScope::User] {
            match self.verify_scope(scope) {
                Ok(_) => any = true,
                Err(e) => notes.push(format!("{}: {e}", scope.as_str())),
            }
        }
        if !any {
            problems.push(tr!("Ninguna instalación de Flatpak tiene el remoto {store} verificado.", store = self.remote.title));
        }
        VerifyReport::from_problems(problems, notes)
    }

    fn detail(&self, entry: &AppEntry) -> Result<AppDetail, String> {
        let (app, summary) = self.fetch_detail(&entry.id)?;
        let shots = pick_shots(&app);
        let version = app
            .get("releases")
            .and_then(|r| r.as_array())
            .and_then(|r| r.first())
            .map(|r| s(r, "version"))
            .unwrap_or_default();
        let branch = summary.get("branches").and_then(|b| b.get("stable"));
        let installed = self.installed().unwrap_or_default();
        let mut e = entry.clone();
        if !version.is_empty() {
            e.version = version;
        }
        Ok(AppDetail {
            icon_big: big_icon(&app),
            source_label: SourceKind::Flatpak.label(),
            description: html_to_paragraphs(&s(&app, "description")),
            screenshots: shots,
            homepage: app.get("urls").map(|u| s(u, "homepage")).filter(|h| h.starts_with("https://")),
            license: Some(s(&app, "project_license")).filter(|x| !x.is_empty()),
            developer: Some(s(&app, "developer_name")).filter(|x| !x.is_empty()),
            download_size: branch.and_then(|b| b.get("download_size")).and_then(|x| x.as_u64()),
            installed_size: branch.and_then(|b| b.get("installed_size")).and_then(|x| x.as_u64()),
            installed_version: installed.iter().find(|a| a.id == entry.id).map(|a| a.version.clone()),
            verified_developer: app
                .get("metadata")
                .and_then(|m| m.get("flathub::verification::verified"))
                .is_some_and(|v| v.as_bool() == Some(true) || v.as_str() == Some("true")),
            entry: e,
            alternatives: vec![],
            borrowed_from: None,
            can_open: false,
            ..Default::default()
        })
    }

    fn plan_install(&self, entry: &AppEntry, opts: &ActionOptions) -> Result<InstallPlan, String> {
        let scope = opts.scope.unwrap_or(FlatpakScope::System);
        let keys = self.verify_scope(scope)?;
        self.check_free(&entry.id)?;
        let d = self.detail(entry)?;
        let (_, summary) = self.fetch_detail(&entry.id)?;
        let meta = summary.get("metadata").cloned().unwrap_or(Value::Null);
        let (permissions, mut warnings) = permissions_summary(meta.get("permissions").unwrap_or(&Value::Null));
        if !d.verified_developer {
            warnings.push(tr!("El desarrollador no está verificado en Flathub (la app puede estar empaquetada por terceros)."));
        }
        let runtime = s(&meta, "runtime");
        let mut packages = vec![PlanPackage { name: entry.id.clone(), version: d.entry.version.clone(), size: d.download_size, repo: Some(self.remote.name.into()) }];
        if !runtime.is_empty() {
            packages.push(PlanPackage { name: tr!("{runtime} (runtime, si no está ya)", runtime = runtime), version: String::new(), size: None, repo: Some(self.remote.name.into()) });
        }
        Ok(InstallPlan {
            source: "flatpak".into(),
            source_label: SourceKind::Flatpak.label(),
            id: entry.id.clone(),
            name: entry.name.clone(),
            version: d.entry.version.clone(),
            origin: self.origin(scope),
            origin_url: Some(self.remote.urls[0].into()),
            signing: self.signing(&keys, Some(scope)),
            download_size: d.download_size,
            installed_size: d.installed_size,
            packages,
            permissions,
            warnings,
            commands: self.install_steps(entry, opts)?.iter().map(|c| c.argv()).collect(),
            // En sistema, flatpak pide la autorización con su propio polkit.
            needs_root: scope == FlatpakScope::System,
            scope: Some(scope.as_str().into()),
        })
    }

    fn install_steps(&self, entry: &AppEntry, opts: &ActionOptions) -> Result<Vec<CommandSpec>, String> {
        if !valid_flatpak_id(&entry.id) {
            return Err(tr!("App-id no válido: {a}", a = entry.id));
        }
        let scope = opts.scope.unwrap_or(FlatpakScope::System);
        Ok(vec![build_install(&self.bin()?, scope, self.remote, &entry.id)])
    }

    fn remove_steps(&self, id: &str, opts: &ActionOptions) -> Result<Vec<CommandSpec>, String> {
        if !valid_flatpak_id(id) {
            return Err(tr!("App-id no válido: {id}", id = id));
        }
        let scope = opts.scope.or_else(|| self.installed_scope(id)).unwrap_or(FlatpakScope::System);
        let bin = self.bin()?;
        Ok(vec![build_remove(&bin, scope, id), build_clean(&bin, scope)])
    }

    fn repair_steps(&self, id: &str, opts: &ActionOptions) -> Result<Vec<CommandSpec>, String> {
        if !valid_flatpak_id(id) {
            return Err(tr!("App-id no válido: {id}", id = id));
        }
        let scope = opts.scope.or_else(|| self.installed_scope(id)).unwrap_or(FlatpakScope::System);
        Ok(vec![build_repair(&self.bin()?, scope, self.remote, id)])
    }

    fn update_steps(&self, id: Option<&str>, opts: &ActionOptions) -> Result<Vec<CommandSpec>, String> {
        let bin = self.bin()?;
        match id {
            Some(id) => {
                if !valid_flatpak_id(id) {
                    return Err(tr!("App-id no válido: {id}", id = id));
                }
                let scope = opts.scope.or_else(|| self.installed_scope(id)).unwrap_or(FlatpakScope::System);
                Ok(vec![build_update(&bin, scope, Some(id))])
            }
            None => {
                let inst = self.installed().unwrap_or_default();
                let mut v = vec![];
                for scope in [FlatpakScope::System, FlatpakScope::User] {
                    if inst.iter().any(|a| a.scope.as_deref() == Some(scope.as_str())) {
                        v.push(build_update(&bin, scope, None));
                    }
                }
                Ok(v)
            }
        }
    }

    fn can_interrupt(&self) -> bool {
        true
    }

    /// flatpak corre como tu usuario (el sistema lo toca su ayudante con
    /// polkit), así que se le puede pedir que pare sin contraseña. Cada app se
    /// despliega de forma atómica (OSTree): lo terminado se queda y lo que
    /// estaba a medias no llega a aplicarse.
    fn interrupt(&self, pid: u32) -> Result<(), String> {
        if !crate::exec::own_child_named(pid, "flatpak") {
            return Err(tr!("No se encontró el proceso de flatpak de esta tarea."));
        }
        let kill = crate::exec::system_bin("kill").ok_or_else(|| tr!("No se encontró /usr/bin/kill."))?;
        let (code, _, err) = crate::exec::run_capture(&crate::exec::CommandSpec::new(kill, &["-s", "INT", &pid.to_string()]))?;
        if code == 0 {
            Ok(())
        } else {
            Err(tr!("No se pudo parar flatpak: {a}", a = err.trim()))
        }
    }

    fn tracker(&self) -> Box<dyn Tracker + '_> {
        Box::new(track::FlatpakTracker::default())
    }
}

/// Motivo por el que una app instalada ya no se mantiene, si Flathub la ha
/// dado por terminada. Las que solo han cambiado de nombre se mudan al
/// actualizar: de esas no hay nada que avisar.
fn abandoned(options: &str) -> Option<String> {
    let (_, reason) = options.split_once("eol=")?;
    (!reason.contains(",eol-rebase=")).then(|| reason.trim().to_string())
}

/// Lo instalado que viene de `r`. Lo que no es de ningún repositorio con
/// tienda propia (otro remoto, un .flatpak suelto) cuenta como de Flathub.
pub fn parse_list(out: &str, r: &Remote) -> Vec<InstalledApp> {
    out.lines()
        .filter_map(|l| {
            let t: Vec<&str> = l.split('\t').map(|x| x.trim()).collect();
            if t.len() < 4 || !valid_flatpak_id(t[0]) {
                return None;
            }
            let own = [&super::elementary::ELEMENTARY].into_iter().find(|o| t.get(4) == Some(&o.name)).map_or(FLATHUB.kind, |o| o.kind);
            if own != r.kind {
                return None;
            }
            Some(InstalledApp {
                source: r.kind.as_str().into(),
                id: t[0].into(),
                name: if t[1].is_empty() { t[0].into() } else { t[1].into() },
                version: t[2].into(),
                size: t.get(5).and_then(|s| super::parse_si_size(s)),
                scope: FlatpakScope::parse(t[3]).map(|s| s.as_str().into()),
                icon: None,
                summary: String::new(),
                can_open: false,
                eol: t.get(6).and_then(|o| abandoned(o)),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const OK: &str = "[core]\nrepo_version=1\n\n[remote \"flathub\"]\nurl=https://dl.flathub.org/repo/\ngpg-verify=true\ngpg-verify-summary=true\n";

    #[test]
    fn archivo_de_flathub() {
        let ok = include_str!("../../tests/salidas/flathub.flatpakrepo");
        assert_eq!(check_repo_file(ok, &FLATHUB), Ok(()));
        assert!(check_repo_file(&ok.replace("https://dl.flathub.org/", "https://example.org/"), &FLATHUB).is_err());
        // Otra clave, o ninguna: no se añade.
        assert!(check_repo_file(&ok.replace("GPGKey=mQINBFlD2sABEADs", "GPGKey=mQINBFlD2sABEADt"), &FLATHUB).is_err());
        assert!(check_repo_file(&ok.replace("GPGKey=", "X="), &FLATHUB).is_err());
        assert_eq!(build_remote_add("flatpak", &FLATHUB, "/x").args, ["remote-add", "--user", "--if-not-exists", "--from", "flathub", "/x"]);
    }

    #[test]
    fn config_remoto() {
        assert!(check_remote_config(OK, &FLATHUB).is_ok());
        // Sin claves gpg-verify explícitas: por defecto flatpak verifica.
        assert!(check_remote_config("[remote \"flathub\"]\nurl=https://dl.flathub.org/repo\n", &FLATHUB).is_ok());
        assert!(check_remote_config(&OK.replace("gpg-verify=true", "gpg-verify=false"), &FLATHUB).is_err());
        assert!(check_remote_config(&OK.replace("gpg-verify-summary=true", "gpg-verify-summary=false"), &FLATHUB).is_err());
        assert!(check_remote_config(&OK.replace("https://dl.flathub.org/repo/", "http://dl.flathub.org/repo/"), &FLATHUB).is_err());
        assert!(check_remote_config(&OK.replace("https://dl.flathub.org/repo/", "https://evil.example/repo/"), &FLATHUB).is_err());
        assert!(check_remote_config("[core]\nrepo_version=1\n", &FLATHUB).is_err());
        assert!(check_remote_config(&format!("{OK}xa.disable=true\n"), &FLATHUB).is_err());
    }

    #[test]
    fn comandos_fijos() {
        assert_eq!(
            build_install("/usr/bin/flatpak", FlatpakScope::System, &FLATHUB, "org.gimp.GIMP").argv(),
            vec!["/usr/bin/flatpak", "install", "--system", "-y", "--", "flathub", "org.gimp.GIMP"]
        );
        assert_eq!(
            build_remove("/usr/bin/flatpak", FlatpakScope::User, "org.gimp.GIMP").argv(),
            vec!["/usr/bin/flatpak", "uninstall", "--user", "-y", "--", "org.gimp.GIMP"]
        );
        let clean = build_clean("/usr/bin/flatpak", FlatpakScope::System);
        assert_eq!(clean.argv(), vec!["/usr/bin/flatpak", "uninstall", "--system", "-y", "--unused"]);
        assert!(clean.optional);
        assert_eq!(
            build_update("/usr/bin/flatpak", FlatpakScope::System, None).argv(),
            vec!["/usr/bin/flatpak", "update", "--system", "-y"]
        );
        // Flatpak gestiona su propio polkit: nunca pasa por pkexec.
        assert!(!build_install("/usr/bin/flatpak", FlatpakScope::System, &FLATHUB, "org.a.B").privileged);
    }

    #[test]
    fn rechaza_ids_maliciosos() {
        let f = Flatpak::new();
        let mk = |id: &str| AppEntry { id: id.into(), ..Default::default() };
        let o = ActionOptions { scope: Some(FlatpakScope::User) };
        assert_eq!(f.install_steps(&mk("org.gimp.GIMP"), &o).is_ok(), f.available());
        for bad in ["--from=https://evil/x.flatpakref", "org.gimp.GIMP;rm", "org gimp GIMP", "app/org.gimp.GIMP/x86_64/stable", "http://x.y.z"] {
            assert!(f.install_steps(&mk(bad), &o).is_err(), "{bad}");
            assert!(f.remove_steps(bad, &o).is_err(), "{bad}");
        }
    }

    #[test]
    fn hits_de_la_api() {
        let h = serde_json::json!({
            "app_id": "org.mozilla.firefox", "name": "Firefox", "summary": "Browser",
            "icon": "https://dl.flathub.org/media/icons/128x128/org.mozilla.firefox.png",
            "main_categories": "network", "installs_last_month": 210416, "type": "desktop-application",
            "keywords": ["Browser"]
        });
        let e = hit_to_entry(serde_json::from_value(h).unwrap()).unwrap();
        assert_eq!(e.category.as_deref(), Some("Network"));
        assert!(e.icon.is_some());
        assert!(e.popularity > 0.8);
        // Icono fuera de Flathub o id inválido.
        let bad = serde_json::json!({"app_id": "org.x.Y", "icon": "https://tracker.example/i.png"});
        assert!(hit_to_entry(serde_json::from_value(bad).unwrap()).unwrap().icon.is_none());
        assert!(hit_to_entry(serde_json::from_value(serde_json::json!({"app_id": "--help"})).unwrap()).is_none());
    }

    #[test]
    fn html_a_texto() {
        let p = html_to_paragraphs("<p>Hola &amp; <b>adiós</b></p><ul><li>Uno</li><li>Dos</li></ul><p>&lt;script&gt;</p>");
        assert_eq!(p, vec!["Hola & adiós", "• Uno", "• Dos", "<script>"]);
    }

    #[test]
    fn permisos() {
        let perm = serde_json::json!({"shared": ["network"], "filesystems": ["home", "xdg-download"], "devices": ["all"], "sockets": ["wayland"]});
        let (list, warn) = permissions_summary(&perm);
        assert!(list.contains(&"Acceso a la red".to_string()));
        assert_eq!(warn.len(), 2);
    }

    #[test]
    fn lista_instaladas() {
        let v = parse_list("app.zen_browser.zen\tZen\t1.24\tsystem\tflathub\t440,7\u{a0}MB\nbasura\norg.x.Y\tY\t1\tuser\tappcenter\t1 MB\n", &FLATHUB);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].size, Some(440_700_000));
        assert_eq!(v[0].scope.as_deref(), Some("system"));
        assert_eq!(v[0].eol, None);
        let l = |o: &str| parse_list(&format!("org.a.B\tB\t1\tuser\tflathub\t1 MB\t{o}\n"), &FLATHUB)[0].eol.clone();
        assert_eq!(l("user,current,eol=No longer maintained, sorry.").as_deref(), Some("No longer maintained, sorry."));
        assert_eq!(l("user,current,eol=Renamed.,eol-rebase=app/org.b.C/x86_64/stable"), None);
        assert_eq!(l("user,current"), None);
    }

    #[test]
    fn clave_real_de_flathub_si_existe() {
        // En un sistema con Flathub, el keyring debe dar exactamente una huella de 40 hex.
        if let Ok(data) = std::fs::read("/var/lib/flatpak/repo/flathub.trustedkeys.gpg") {
            let k = pgp::key_fingerprints(&data);
            assert_eq!(k.len(), 1);
            assert_eq!(k[0].len(), 40);
        }
    }
}

#[cfg(test)]
mod system_tests {
    use super::*;

    #[test]
    #[ignore]
    fn sistema_real() {
        let f = Flatpak::new();
        if !f.available() {
            return;
        }
        println!("verify: {:?}", f.verify());
        println!("claves system: {:?}", f.verify_scope(FlatpakScope::System).map(|k| k.iter().map(|x| pgp::pretty(x)).collect::<Vec<_>>()));
        let t = std::time::Instant::now();
        let cat = f.load_catalog().unwrap();
        println!("catálogo Flathub: {} apps en {:?}", cat.len(), t.elapsed());
        let e = cat.iter().find(|e| e.id == "org.gimp.GIMP").unwrap();
        let plan = f.plan_install(e, &ActionOptions { scope: Some(FlatpakScope::User) }).unwrap();
        println!("plan: {} v{} {:?} desc={:?} inst={:?}", plan.origin, plan.version, plan.signing.keys, plan.download_size, plan.installed_size);
        println!("permisos: {:?}\navisos: {:?}", plan.permissions, plan.warnings);
        println!("instaladas: {}", f.installed().unwrap().len());
    }
}
