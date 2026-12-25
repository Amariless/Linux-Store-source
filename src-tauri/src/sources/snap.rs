//! Snap Store, solo donde ya está snap. El catálogo y lo instalado se leen
//! del socket local de snapd (que los pide a la tienda y comprueba las
//! firmas); los cambios se hacen con la orden `snap`.

use super::*;
use crate::exec::{system_bin, CommandSpec};
use crate::meter::Meter;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

const SOCKET: &str = "/run/snapd.socket";
/// Lanzadores de las apps instaladas.
pub const DESKTOP_DIR: &str = "/var/lib/snapd/desktop/applications";
/// Clave raíz de Canonical, con la que empieza la cadena de firmas que
/// comprueba snapd (viene dentro del propio programa).
const ROOT_KEY: &str = "-CvQKAwRQ5h3Ffn10FILJoEZUXOv6km9FwA80-Rcj-f-6jadQ89VRswHNiEB9Lxk";

pub struct Snap {
    bin: Option<String>,
}

#[derive(Deserialize, Default, Debug)]
#[serde(rename_all = "kebab-case", default)]
struct Publisher {
    username: String,
    display_name: String,
    validation: String,
}

#[derive(Deserialize, Default, Debug)]
#[serde(default)]
struct Media {
    #[serde(rename = "type")]
    kind: String,
    url: String,
    width: u32,
    height: u32,
}

#[derive(Deserialize, Default, Debug)]
#[serde(rename_all = "kebab-case", default)]
struct Program {
    desktop_file: Option<String>,
}

/// Un snap, de la tienda o instalado (con los campos que se usan).
#[derive(Deserialize, Default, Debug)]
#[serde(rename_all = "kebab-case", default)]
pub struct Item {
    id: String,
    name: String,
    title: String,
    summary: String,
    description: String,
    version: String,
    channel: String,
    confinement: String,
    #[serde(rename = "type")]
    kind: String,
    status: String,
    license: String,
    website: String,
    icon: String,
    download_size: u64,
    installed_size: u64,
    publisher: Publisher,
    common_ids: Vec<String>,
    media: Vec<Media>,
    apps: Vec<Program>,
}

#[derive(Deserialize)]
struct Reply<T> {
    result: T,
}

/// Una operación de snapd en marcha.
#[derive(Deserialize, Default, Debug)]
#[serde(default)]
pub struct Change {
    id: String,
    kind: String,
    tasks: Vec<Task>,
}

#[derive(Deserialize, Default, Debug)]
#[serde(default)]
struct Task {
    kind: String,
    summary: String,
    status: String,
    progress: Done,
}

#[derive(Deserialize, Default, Debug)]
#[serde(default)]
struct Done {
    done: u64,
    total: u64,
}

/// Nombre de snap: minúsculas, cifras y guiones sueltos, con alguna letra.
pub fn valid_snap_name(s: &str) -> bool {
    (2..=40).contains(&s.len())
        && s.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-'))
        && s.bytes().any(|b| b.is_ascii_lowercase())
        && !s.starts_with('-')
        && !s.ends_with('-')
        && !s.contains("--")
}

/// Valor para una consulta: todo lo que no sea letra o cifra, codificado.
fn encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b == b'-' { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Separa cabecera y cuerpo de una respuesta HTTP y comprueba el código.
fn parse_http(raw: &[u8]) -> Result<&[u8], String> {
    let bad = || tr!("Respuesta de snapd no válida");
    let cut = raw.windows(4).position(|w| w == b"\r\n\r\n").ok_or_else(bad)?;
    let head = String::from_utf8_lossy(&raw[..cut]);
    let code = head.split_whitespace().nth(1).and_then(|c| c.parse::<u16>().ok()).ok_or_else(bad)?;
    let body = &raw[cut + 4..];
    if code == 200 {
        return Ok(body);
    }
    let v: serde_json::Value = serde_json::from_slice(body).unwrap_or_default();
    Err(v["result"]["message"].as_str().map(str::to_string).unwrap_or_else(|| format!("snapd: HTTP {code}")))
}

/// Consulta a snapd. Con HTTP/1.0 contesta de una vez y cierra.
fn get<T: serde::de::DeserializeOwned>(path: &str, secs: u64) -> Result<T, String> {
    // Sin snaps instalados, snapd se apaga solo y vuelve al llamarlo: si la
    // consulta cae justo en medio, se repite.
    let raw = ask(path, secs).or_else(|_| {
        std::thread::sleep(Duration::from_millis(600));
        ask(path, secs)
    });
    let raw = raw.map_err(|_| tr!("El servicio de snap no responde. Actívalo con «sudo systemctl enable --now snapd.socket»."))?;
    serde_json::from_slice::<Reply<T>>(parse_http(&raw)?).map(|r| r.result).map_err(|e| format!("snapd: {e}"))
}

fn ask(path: &str, secs: u64) -> std::io::Result<Vec<u8>> {
    let mut s = UnixStream::connect(SOCKET)?;
    let limit = Some(Duration::from_secs(secs));
    s.set_read_timeout(limit)?;
    s.set_write_timeout(limit)?;
    s.write_all(format!("GET /v2/{path} HTTP/1.0\r\nHost: localhost\r\n\r\n").as_bytes())?;
    let mut raw = vec![];
    s.take(32 << 20).read_to_end(&mut raw)?;
    Ok(raw)
}

fn category(c: &str) -> Option<&'static str> {
    Some(match c {
        "games" => "Game",
        "development" | "devices-and-iot" => "Development",
        "education" | "books-and-reference" => "Education",
        "science" => "Science",
        "art-and-design" | "photo-and-video" => "Graphics",
        "music-and-audio" | "entertainment" => "AudioVideo",
        "productivity" | "finance" => "Office",
        "social" | "news-and-weather" => "Network",
        "utilities" | "personalisation" | "health-and-fitness" => "Utility",
        "security" | "server-and-cloud" => "System",
        _ => return None,
    })
}

fn paragraphs(s: &str) -> Vec<String> {
    s.split("\n\n").map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).take(40).collect()
}

/// Se puede ofrecer: una app publicada, gratuita y no en modo de pruebas.
fn offered(i: &Item) -> bool {
    valid_snap_name(&i.name) && i.kind == "app" && i.status == "available" && matches!(i.confinement.as_str(), "strict" | "classic")
}

fn https(s: &str) -> Option<String> {
    s.starts_with("https://").then(|| s.to_string())
}

fn entry(i: Item, cat: Option<&str>) -> AppEntry {
    let shots: Vec<String> = i.media.iter().filter(|m| m.kind == "screenshot").filter_map(|m| https(&m.url)).take(6).collect();
    let appstream_id = i.common_ids.first().filter(|c| c.contains('.') && c.len() < 200).map(|c| c.trim_end_matches(".desktop").to_string());
    // La tienda no dice cuáles son de terminal: sin capturas ni ficha de app,
    // no salen en Explorar (buscando, sí).
    let desktop = cat != Some("server-and-cloud") && !i.icon.is_empty() && (appstream_id.is_some() || !shots.is_empty());
    let extra = AppstreamExtra {
        launchable: Some(odrs_id(&i)),
        description: paragraphs(&i.description),
        screenshots: shots,
        homepage: https(&i.website),
        license: Some(i.license).filter(|l| !l.is_empty() && l != "unset"),
        developer: Some(i.publisher.display_name).filter(|d| !d.is_empty()),
        ..Default::default()
    };
    AppEntry {
        source: "snap".into(),
        developer: extra.developer.clone(),
        name: if i.title.is_empty() { i.name.clone() } else { i.title },
        keywords: format!("{} {}", i.name, i.publisher.username),
        id: i.name,
        summary: i.summary,
        version: i.version,
        category: cat.and_then(category).map(String::from),
        icon: https(&i.icon),
        repo: Some("snapcraft".into()),
        desktop,
        appstream_id,
        extra: serde_json::to_string(&extra).ok(),
        ..Default::default()
    }
}

/// Id con el que ODRS guarda las reseñas de un snap.
fn odrs_id(i: &Item) -> String {
    format!("io.snapcraft.{}-{}", i.name, i.id)
}

pub fn build_install(bin: &str, name: &str, classic: bool) -> CommandSpec {
    let c = CommandSpec::new(bin, &["install"]);
    (if classic { c.arg("--classic") } else { c }).arg(name).root()
}

impl Snap {
    pub fn new() -> Self {
        Snap { bin: system_bin("snap") }
    }

    fn bin(&self) -> Result<String, String> {
        self.bin.clone().ok_or_else(|| tr!("snap no está instalado"))
    }

    /// La ficha al día, de la tienda.
    fn store(name: &str) -> Result<Item, String> {
        if !valid_snap_name(name) {
            return Err(tr!("Nombre de paquete no válido: {id}", id = name));
        }
        get::<Vec<Item>>(&format!("find?name={name}"), 30)?.into_iter().next().ok_or_else(|| tr!("«{id}» no está en el catálogo de {source}", id = name, source = "snap"))
    }

    fn local() -> Result<Vec<Item>, String> {
        get("snaps", 30)
    }

    fn step(&self, verb: &str, id: &str) -> Result<Vec<CommandSpec>, String> {
        if !valid_snap_name(id) {
            return Err(tr!("Nombre de paquete no válido: {id}", id = id));
        }
        Ok(vec![CommandSpec::new(self.bin()?, &[verb, id]).root()])
    }
}

impl Source for Snap {
    fn kind(&self) -> SourceKind {
        SourceKind::Snap
    }

    fn available(&self) -> bool {
        self.bin.is_some()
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

    /// Lo más destacado de cada categoría: la tienda no da la lista entera.
    /// Lo demás llega al buscar (`search_online`).
    fn load_batches(&self, sink: Sink) -> Result<(), String> {
        #[derive(Deserialize)]
        struct Cat {
            name: String,
        }
        let mut cats: Vec<Cat> = get("categories", 30)?;
        // «featured» repite las demás y no dice de qué categoría son.
        cats.sort_by_key(|c| c.name == "featured");
        let mut seen = HashSet::new();
        let mut last = Ok(());
        for c in &cats {
            match get::<Vec<Item>>(&format!("find?category={}&scope=wide", encode(&c.name)), 60) {
                Ok(l) => sink(l.into_iter().filter(|i| offered(i) && seen.insert(i.name.clone())).map(|i| entry(i, Some(&c.name))).collect())?,
                Err(e) => last = Err(e),
            }
        }
        // Una categoría que falla no quita las demás, pero el catálogo no ha
        // llegado entero: lo que ya había no se borra.
        last
    }

    fn search_online(&self, query: &str) -> Option<Result<Vec<AppEntry>, String>> {
        // Por autor no se le puede preguntar.
        if query.starts_with(crate::index::BY) {
            return None;
        }
        let q: String = query.trim().chars().take(80).collect();
        Some(get::<Vec<Item>>(&format!("find?q={}&scope=wide", encode(&q)), 20).map(|l| l.into_iter().filter(offered).map(|i| entry(i, None)).collect()))
    }

    fn installed(&self) -> Result<Vec<InstalledApp>, String> {
        Ok(Self::local()?
            .into_iter()
            .filter(|i| i.kind == "app" && valid_snap_name(&i.name))
            .map(|i| InstalledApp {
                source: "snap".into(),
                name: if i.title.is_empty() { i.name.clone() } else { i.title },
                id: i.name,
                version: i.version,
                size: Some(i.installed_size).filter(|s| *s > 0),
                scope: None,
                icon: None,
                summary: i.summary,
                can_open: false,
                eol: None,
            })
            .collect())
    }

    fn updates(&self) -> Result<(Vec<UpdateInfo>, Vec<String>), String> {
        let have: HashMap<String, String> = Self::local()?.into_iter().map(|i| (i.name, i.version)).collect();
        let list = get::<Vec<Item>>("find?select=refresh", 60)?
            .into_iter()
            .filter(|i| valid_snap_name(&i.name))
            .map(|i| UpdateInfo {
                source: "snap".into(),
                name: if i.title.is_empty() { i.name.clone() } else { i.title },
                current: have.get(&i.name).cloned().unwrap_or_default(),
                id: i.name,
                new: i.version,
                size: Some(i.download_size).filter(|s| *s > 0),
                ..Default::default()
            })
            .collect();
        Ok((list, vec![tr!("Las apps de snap también se actualizan solas.")]))
    }

    fn verify(&self) -> VerifyReport {
        #[derive(Deserialize)]
        struct Info {
            #[serde(default)]
            confinement: String,
        }
        let mut problems = vec![];
        let mut notes = vec![tr!("snapd verifica la firma de cada paquete y de quien lo publica.")];
        match get::<Info>("system-info", 10) {
            Err(e) => problems.push(e),
            Ok(i) if i.confinement != "strict" => notes.push(tr!("En esta distro el aislamiento de las apps de snap es solo parcial.")),
            Ok(_) => {}
        }
        if !Path::new(crate::exec::PKEXEC).exists() {
            problems.push(tr!("No está pkexec (polkit): no se pueden pedir permisos de administrador."));
        }
        VerifyReport::from_problems(problems, notes)
    }

    fn detail(&self, e: &AppEntry) -> Result<AppDetail, String> {
        let mut d = native_detail(e, &SourceKind::Snap.label());
        // Sin red vale lo que ya se sabe.
        if let Ok(i) = Self::store(&e.id) {
            d.screenshots = i.media.iter().filter(|m| m.kind == "screenshot" && m.url.starts_with("https://")).take(10).map(|m| Shot { thumb: m.url.clone(), full: m.url.clone(), w: m.width, h: m.height }).collect();
            d.description = paragraphs(&i.description);
            d.download_size = Some(i.download_size).filter(|s| *s > 0);
            d.verified_developer = matches!(i.publisher.validation.as_str(), "verified" | "starred");
            d.entry.version = i.version;
        }
        if let Some(i) = Self::local().ok().and_then(|l| l.into_iter().find(|i| i.name == e.id)) {
            d.installed_size = Some(i.installed_size).filter(|s| *s > 0);
            d.installed_version = Some(i.version);
        }
        Ok(d)
    }

    fn plan_install(&self, e: &AppEntry, _: &ActionOptions) -> Result<InstallPlan, String> {
        let i = Self::store(&e.id)?;
        if !offered(&i) {
            return Err(tr!("Esta app de snap no se puede instalar desde aquí: es de pago o está en modo de pruebas."));
        }
        let classic = i.confinement == "classic";
        let mut warnings = vec![];
        if classic {
            warnings.push(tr!("Se instala sin aislar (modo «classic»): puede acceder a todo tu usuario, como un programa normal."));
        }
        let by = if i.publisher.display_name.is_empty() { &i.publisher.username } else { &i.publisher.display_name };
        let by = match i.publisher.validation.as_str() {
            "verified" | "starred" => tr!("Publicado por {name} (cuenta verificada)", name = by),
            _ => tr!("Publicado por {name} (cuenta sin verificar)", name = by),
        };
        let size = Some(i.download_size).filter(|s| *s > 0);
        Ok(InstallPlan {
            source: "snap".into(),
            source_label: SourceKind::Snap.label(),
            origin: tr!("Snap Store, canal «{channel}»", channel = i.channel),
            origin_url: Some(format!("https://snapcraft.io/{}", i.name)),
            signing: SigningInfo { method: tr!("Firma de la Snap Store (la verifica snapd)"), keys: vec![ROOT_KEY.into()], detail: Some(by) },
            download_size: size,
            installed_size: None,
            packages: vec![PlanPackage { name: i.name.clone(), version: i.version.clone(), size, repo: Some("snapcraft".into()) }],
            permissions: vec![],
            warnings,
            commands: vec![build_install(&self.bin()?, &i.name, classic).argv()],
            needs_root: true,
            scope: None,
            version: i.version,
            name: e.name.clone(),
            id: i.name,
        })
    }

    fn install_steps(&self, e: &AppEntry, _: &ActionOptions) -> Result<Vec<CommandSpec>, String> {
        let i = Self::store(&e.id)?;
        if !offered(&i) {
            return Err(tr!("Esta app de snap no se puede instalar desde aquí: es de pago o está en modo de pruebas."));
        }
        Ok(vec![build_install(&self.bin()?, &i.name, i.confinement == "classic")])
    }

    fn remove_steps(&self, id: &str, _: &ActionOptions) -> Result<Vec<CommandSpec>, String> {
        self.step("remove", id)
    }

    fn update_steps(&self, id: Option<&str>, _: &ActionOptions) -> Result<Vec<CommandSpec>, String> {
        match id {
            Some(id) => self.step("refresh", id),
            None => Ok(vec![CommandSpec::new(self.bin()?, &["refresh"]).root()]),
        }
    }

    fn repair_steps(&self, _: &str, _: &ActionOptions) -> Result<Vec<CommandSpec>, String> {
        Err(tr!("Los archivos de una app de snap no se pueden estropear: están en una imagen de solo lectura."))
    }

    fn desktop_files(&self, ids: &[String]) -> HashMap<String, Vec<PathBuf>> {
        Self::local()
            .unwrap_or_default()
            .into_iter()
            .filter(|i| ids.contains(&i.name))
            .map(|i| (i.name, i.apps.into_iter().filter_map(|a| a.desktop_file).filter(|p| p.starts_with(DESKTOP_DIR) && !p.contains("..")).map(PathBuf::from).collect()))
            .collect()
    }

    fn tracker(&self) -> Box<dyn Tracker + '_> {
        Box::new(SnapTracker { read: || get("changes?select=in-progress", 5).unwrap_or_default(), change: None, meter: Meter::default() })
    }
}

/// `snap` no escribe el progreso sin una terminal: se pregunta a snapd.
struct SnapTracker<F> {
    read: F,
    change: Option<String>,
    meter: Meter,
}

impl<F: FnMut() -> Vec<Change>> Tracker for SnapTracker<F> {
    fn line(&mut self, _: &str) -> Progress {
        (None, None)
    }

    fn tick(&mut self) -> Progress {
        let list = (self.read)();
        // La primera que aparece tras empezar es la nuestra.
        let ours = |c: &&Change| match &self.change {
            Some(id) => c.id == *id,
            None => ["install", "refresh", "remove"].iter().any(|k| c.kind.starts_with(k)),
        };
        let Some(c) = list.iter().rfind(ours) else { return (None, None) };
        self.change = Some(c.id.clone());
        let now = Instant::now();
        // Mientras no empieza, una descarga dice «0 de 1».
        let (down, rest): (Vec<&Task>, Vec<&Task>) = c.tasks.iter().partition(|t| t.kind == "download-snap");
        let total: u64 = down.iter().map(|t| t.progress.total).filter(|t| *t > 1).sum();
        if total > self.meter.total() {
            self.meter.plan([(String::new(), total)], total);
        }
        let label = c.tasks.iter().find(|t| t.status == "Doing").map(|t| t.summary.clone());
        if down.iter().any(|t| t.status != "Done") {
            self.meter.downloaded(down.iter().filter(|t| t.progress.total > 1).map(|t| t.progress.done).sum(), now);
            return if total > 0 { (Some(self.meter.fraction()), Some(self.meter.download_label())) } else { (None, Some(tr!("Descargando paquetes"))) };
        }
        self.meter.installing(now);
        let share = rest.iter().filter(|t| t.status == "Done").count() as f32 / rest.len().max(1) as f32;
        self.meter.single(share);
        let pkg = label.as_deref().and_then(|l| l.split('"').nth(1)).unwrap_or("");
        let phase = match c.kind.as_str() {
            k if k.starts_with("remove") => tk!("Desinstalando {pkg}"),
            k if k.starts_with("refresh") => tk!("Actualizando {pkg}"),
            _ => tk!("Instalando {pkg}"),
        };
        let p = if self.meter.planned() { self.meter.fraction() } else { share };
        (Some(p), if pkg.is_empty() { None } else { doing(phase, pkg) })
    }

    fn live(&mut self) -> Live {
        self.meter.live(Instant::now())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIREFOX: &str = include_str!("../../tests/salidas/snap-firefox.json");

    fn firefox() -> Item {
        serde_json::from_str::<Reply<Vec<Item>>>(FIREFOX).unwrap().result.remove(0)
    }

    #[test]
    fn nombres() {
        for ok in ["firefox", "0ad", "notepad-plus-plus", "bw"] {
            assert!(valid_snap_name(ok), "{ok}");
        }
        for bad in ["", "a", "--classic", "-x", "x-", "a--b", "Foo", "a b", "a;id", "../x", "123", "a_b"] {
            assert!(!valid_snap_name(bad), "{bad}");
        }
        assert_eq!(encode("a b&c=ñ"), "a%20b%26c%3D%C3%B1");
    }

    #[test]
    fn respuestas_http() {
        assert_eq!(parse_http(b"HTTP/1.0 200 OK\r\nA: b\r\n\r\n{}").unwrap(), b"{}");
        let e = parse_http(b"HTTP/1.0 404 Not Found\r\n\r\n{\"type\":\"error\",\"result\":{\"message\":\"snap not found\"}}").unwrap_err();
        assert_eq!(e, "snap not found");
        assert!(parse_http(b"basura").is_err());
    }

    #[test]
    fn ficha_real() {
        let i = firefox();
        assert!(offered(&i));
        assert_eq!(odrs_id(&i), "io.snapcraft.firefox-3wdHCAVyZEmYsCMFDE9qt92UV8rC8Wdk");
        let e = entry(i, Some("productivity"));
        assert_eq!((e.id.as_str(), e.category.as_deref(), e.desktop), ("firefox", Some("Office"), true));
        assert_eq!(e.appstream_id.as_deref(), Some("org.mozilla.firefox"), "se junta con la de Flathub");
        assert!(e.icon.unwrap().starts_with("https://dashboard.snapcraft.io/"));
        assert!(!offered(&Item { confinement: "devmode".into(), ..firefox() }));
        assert!(!offered(&Item { status: "priced".into(), ..firefox() }));
        assert!(!entry(Item { common_ids: vec![], media: vec![], ..firefox() }, None).desktop, "de terminal");
    }

    #[test]
    fn comandos_fijos() {
        assert_eq!(build_install("/usr/bin/snap", "code", true).argv(), ["/usr/bin/pkexec", "/usr/bin/snap", "install", "--classic", "code"]);
        assert_eq!(build_install("/usr/bin/snap", "firefox", false).argv(), ["/usr/bin/pkexec", "/usr/bin/snap", "install", "firefox"]);
        let s = Snap { bin: Some("/usr/bin/snap".into()) };
        assert!(s.remove_steps("--purge", &Default::default()).is_err());
        assert!(s.update_steps(Some("a b"), &Default::default()).is_err());
        assert_eq!(s.update_steps(None, &Default::default()).unwrap()[0].args, ["refresh"]);
    }

    #[test]
    fn progreso() {
        let task = |kind: &str, status: &str, done, total| Task { kind: kind.into(), summary: format!("{kind} \"firefox\""), status: status.into(), progress: Done { done, total } };
        let change = |down: Task, mount: &str| Change { id: "7".into(), kind: "install-snap".into(), tasks: vec![down, task("mount-snap", mount, 0, 1), task("link-snap", "Do", 0, 1)] };
        let mut steps = vec![
            vec![],
            vec![change(task("download-snap", "Doing", 0, 1), "Do")],
            vec![change(task("download-snap", "Doing", 50 << 20, 100 << 20), "Do")],
            // Una actualización automática que empieza en medio no cuenta.
            vec![change(task("download-snap", "Done", 1, 1), "Doing"), Change { id: "8".into(), kind: "refresh-snap".into(), tasks: vec![] }],
        ]
        .into_iter();
        let mut t = SnapTracker { read: move || steps.next().unwrap(), change: None, meter: Meter::default() };
        assert_eq!(t.tick(), (None, None));
        assert_eq!(t.tick().0, None, "aún no se sabe cuánto ocupa");
        let (half, label) = t.tick();
        assert!(label.unwrap().contains("50"), "bytes descargados");
        let (p, label) = t.tick();
        assert_eq!(label.as_deref(), Some("Instalando firefox"));
        assert!(p > half, "{p:?} {half:?}");
    }

    /// Con snapd en marcha (en un contenedor): lee el catálogo de verdad.
    #[test]
    #[ignore]
    fn en_este_sistema() {
        let s = Snap::new();
        println!("VERIFY {:?}", s.verify());
        let c = s.load_catalog().unwrap();
        println!("CATALOGO {} escritorio={}", c.len(), c.iter().filter(|e| e.desktop).count());
        println!("BUSCAR {:?}", s.search_online("video editor").unwrap().unwrap().iter().map(|e| e.id.clone()).collect::<Vec<_>>());
        println!("INSTALADOS {:?}", s.installed());
        println!("UPDATES {:?}", s.updates());
        let e = AppEntry { id: "code".into(), name: "code".into(), ..Default::default() };
        println!("PLAN {:?}", s.plan_install(&e, &Default::default()).unwrap());
        println!("FICHA {:?}", s.detail(&e).unwrap().screenshots);
    }
}
