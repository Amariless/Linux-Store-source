//! El comprobador de itch.io: mira si el servicio sigue como lo espera Linux
//! Store y lo dice en palabras sencillas. Es un ajuste, apagado de fábrica.
//!
//! Va aparte del código que comprueba, a propósito: si itch.io cambia y rompe
//! la pestaña, esto tiene que seguir en pie para decir qué ha pasado. Lee por su
//! cuenta la configuración y las páginas, y cada comprobación va por su lado: si
//! una revienta, cuenta como fallo y las demás siguen. Solo mira: sin cuenta, y
//! sin tocar los juegos ni lo que ya está bajado.
//!
//! Lo mismo, para quien programa: itch/pruebas/comprobar.py.

use crate::http::https_host;
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tauri::Emitter;

const MAX: u64 = 8 << 20;
const MAX_ZIP: u64 = 200 << 20;
/// Un juego fijo, para mirar las páginas aunque fallen las listas.
const FIXED: &str = "https://supertuxkart.itch.io/supertuxkart";

/// Por qué falla algo. `Later`: es del momento (red, o un error suyo).
#[derive(Debug, Clone)]
enum Bad {
    Later(String),
    Changed(String),
}
use Bad::{Changed, Later};
type Check = Result<String, Bad>;

fn changed<T>(why: impl Into<String>) -> Result<T, Bad> {
    Err(Changed(why.into()))
}

// ---------- Lo que se espera ----------

/// itch.json tal cual, sin interpretar: el que trae la app, con el arreglo a
/// distancia y lo del usuario encima, si se entienden.
fn expected() -> Value {
    let built: Value = serde_json::from_str(include_str!("../../itch/itch.json")).unwrap_or_default();
    let own = std::fs::read_to_string(crate::paths::config_dir().join("itch.json")).ok();
    let number = |t: &str| serde_json::from_str::<Value>(t).ok()?["revision"].as_u64().map(|n| n as u32);
    let fix = crate::fixes::saved("itch", built["revision"].as_u64().unwrap_or(0) as u32, number).map(|f| f.1);
    let mut v = built;
    for more in [fix, own].into_iter().flatten().filter_map(|t| serde_json::from_str(&t).ok()) {
        crate::fixes::merge(&mut v, more);
    }
    v
}

fn list(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect()
}

// ---------- Pedir ----------

struct Web {
    agent: ureq::Agent,
    site: String,
    /// Reintentos que quedan: uno por tropiezo, sin alargarlo si está caído.
    again: std::cell::Cell<u32>,
}

impl Web {
    fn new(site: &str) -> Self {
        let agent = ureq::AgentBuilder::new()
            .https_only(!crate::fixes::local(site))
            .redirects(5)
            .timeout_connect(Duration::from_secs(10))
            .timeout_read(Duration::from_secs(20))
            .user_agent(concat!("LinuxStore/", env!("CARGO_PKG_VERSION")))
            .build();
        Web { agent, site: site.trim_end_matches('/').into(), again: 3.into() }
    }

    fn bytes(&self, url: &str, max: u64, secs: u64) -> Result<Vec<u8>, Bad> {
        // Sin prisas: es el servidor de otros.
        std::thread::sleep(Duration::from_millis(if crate::fixes::local(&self.site) { 5 } else { 350 }));
        let r = self.once(url, max, secs);
        if matches!(r, Err(Later(_))) && self.again.get() > 0 {
            self.again.set(self.again.get() - 1);
            std::thread::sleep(Duration::from_secs(2));
            return self.once(url, max, secs);
        }
        r
    }

    fn once(&self, url: &str, max: u64, secs: u64) -> Result<Vec<u8>, Bad> {
        let r = match self.agent.get(url).timeout(Duration::from_secs(secs)).call() {
            Ok(r) => r,
            Err(ureq::Error::Status(c @ (500..=599 | 429), _)) => return Err(Later(format!("HTTP {c} {url}"))),
            Err(ureq::Error::Status(c, _)) => return changed(format!("HTTP {c} {url}")),
            Err(e) => return Err(Later(e.to_string())),
        };
        let mut b = vec![];
        r.into_reader().take(max + 1).read_to_end(&mut b).map_err(|e| Later(format!("{e} {url}")))?;
        if b.len() as u64 > max { changed(format!("> {} MB: {url}", max >> 20)) } else { Ok(b) }
    }

    fn text(&self, url: &str) -> Result<String, Bad> {
        Ok(String::from_utf8_lossy(&self.bytes(url, MAX, 40)?).into_owned())
    }

    /// Una dirección sacada de una lista: solo si es de itch.io.
    fn game(&self, url: &str) -> Option<String> {
        let (url, own) = (url.trim().trim_end_matches('/'), https_host(&self.site));
        let ok = if crate::fixes::local(&self.site) { url.starts_with(&format!("{}/", self.site)) } else { https_host(url).is_some_and(|h| own.is_some_and(|o| h == o || h.ends_with(&format!(".{o}")))) };
        ok.then(|| url.to_string())
    }

    /// Los juegos de una lista RSS: (dirección, todo lo suyo).
    fn feed(&self, path: &str) -> Result<Vec<(String, String)>, Bad> {
        let t = self.text(&format!("{}/{path}", self.site))?;
        let v: Vec<_> = t.split("<item>").skip(1).map(|i| (between(i, "<link>", "</link>").unwrap_or_default().to_string(), i.to_string())).collect();
        if v.is_empty() { changed(format!("0 <item>: {path}")) } else { Ok(v) }
    }
}

fn between<'a>(t: &'a str, a: &str, b: &str) -> Option<&'a str> {
    t.split_once(a)?.1.split_once(b).map(|x| x.0)
}

// ---------- Las comprobaciones ----------

/// Lo que se va sabiendo de una comprobación a la siguiente.
#[derive(Default)]
struct Seen {
    /// La lista sin filtrar: un filtro que ya no existe no da error, devuelve esta.
    all: Vec<String>,
    game: Option<String>,
}

fn rss(w: &Web, seen: &mut Seen, path: &str, linux: bool) -> Check {
    let v = w.feed(path)?;
    // No todos los juegos traen todo: basta con que lo traiga alguno.
    let lost: Vec<_> = ["<plainTitle>", "<link>", "<imageurl>", "<price>", "<currency>", if linux { "<linux>" } else { "<platforms>" }].into_iter().filter(|p| !v.iter().any(|i| i.1.contains(p))).collect();
    if !lost.is_empty() {
        return changed(format!("{path}: - {}", lost.join(" ")));
    }
    let links: Vec<_> = v.into_iter().map(|i| i.0).collect();
    if seen.all.is_empty() && path == "games/platform-linux.xml?page=1" {
        seen.all = links.clone();
    } else if links == seen.all {
        return changed(format!("{path} = games/platform-linux.xml"));
    }
    let n = links.len();
    seen.game = seen.game.take().or_else(|| links.iter().find_map(|l| w.game(l)));
    Ok(n.to_string())
}

fn has(t: &str, marks: &Value, names: &[&str]) -> Result<(), Bad> {
    let lost: Vec<_> = names.iter().map(|n| marks[*n].as_str().unwrap_or("?")).filter(|m| !t.contains(m)).collect();
    if lost.is_empty() { Ok(()) } else { changed(format!("- {}", lost.join(" "))) }
}

fn first(seen: &Seen) -> Result<&str, Bad> {
    seen.game.as_deref().ok_or_else(|| Changed(NO_GAME.into()))
}
const NO_GAME: &str = "0 <item>";

fn data(w: &Web, seen: &Seen) -> Check {
    let v: Value = serde_json::from_str(&w.text(&format!("{}/data.json", first(seen)?))?).map_err(|e| Changed(format!("data.json: {e}")))?;
    let lost: Vec<_> = ["id", "title", "authors", "cover_image"].into_iter().filter(|k| v.get(k).is_none()).collect();
    if lost.is_empty() { Ok(v["title"].as_str().unwrap_or("").chars().take(60).collect()) } else { changed(format!("data.json: - {}", lost.join(" "))) }
}

fn basic(w: &Web, m: &Value, seen: &Seen) -> Check {
    let t = w.text(seen.game.as_deref().unwrap_or(FIXED))?;
    has(&t, m, &["id"])?;
    if t.contains("<title") { Ok("id, <title>".into()) } else { changed("- <title>") }
}

fn tags(w: &Web, m: &Value) -> Check {
    let t = w.text(&format!("{}/tags", w.site))?;
    has(&t, m, &["tags", "tag"])?;
    let all = between(&t, m["tags"].as_str().unwrap_or("?"), "</select>").map_or(0, |x| x.matches("<option value=\"").count());
    if all > 700 { Ok(all.to_string()) } else { changed(format!("/tags: {all}")) }
}

fn rating(w: &Web, m: &Value) -> Check {
    let t = w.text(&format!("{}/games/top-rated", w.site))?;
    has(&t, m, &["rating"])?;
    if t.split(m["rating"].as_str().unwrap_or("?")).skip(1).any(|x| x.split('>').next().is_some_and(|a| a.bytes().any(|b| b.is_ascii_digit()))) { Ok("top-rated".into()) } else { changed("top-rated: 0-5?") }
}

/// Lo que es para adultos sale solo si se pide, y su página lo avisa.
fn adult(w: &Web, c: &Value) -> Check {
    let tag = list(&c["adult_tags"]).into_iter().next().unwrap_or_default();
    let v = w.feed(&format!("games/tag-{tag}.xml"))?;
    let plain = w.feed("games.xml")?;
    let both = v.iter().filter(|a| plain.iter().any(|b| b.0 == a.0)).count();
    if both > 0 {
        return changed(format!("games.xml: {both} × {tag}"));
    }
    let Some(u) = v.iter().find_map(|i| w.game(&i.0)) else { return changed(format!("tag-{tag}: <link>")) };
    has(&w.text(&u)?, &c["marks"], &["adult"])?;
    Ok(tag)
}

/// Baja el butler probado a una carpeta aparte, mira que sea el mismo archivo y
/// solo entonces lo arranca, para ver si contesta a todo lo que se le pide.
fn butler(w: &Web, c: &Value) -> Check {
    let b = &c["butler"];
    let Some(arch) = crate::itch::butler::channel() else { return changed(std::env::consts::ARCH) };
    let (base, version) = (b["base"].as_str().unwrap_or_default(), b["version"].as_str().unwrap_or_default());
    if https_host(base).is_none() && !crate::fixes::local(base) {
        return changed(base);
    }
    let zip = w.bytes(&format!("{base}/{arch}/{version}/archive/default"), MAX_ZIP, 300)?;
    let sum: String = Sha256::digest(&zip).iter().map(|b| format!("{b:02x}")).collect();
    if b["sha256"][arch] != sum.as_str() {
        return changed(format!("butler {version}: SHA-256 {sum}"));
    }
    let dir = crate::paths::cache_dir().join(format!("itch-comprobar-{}", std::process::id()));
    let r = (|| {
        let bad = |e: String| Changed(format!("butler {version}: {e}"));
        for (name, data) in crate::itch::butler::unzip(&zip).ok_or_else(|| bad("zip".into()))? {
            crate::appimage::write_atomic(&dir.join(name), &data, 0o755).map_err(bad)?;
        }
        crate::itch::butler::self_test(&dir.join("butler")).map_err(|p| bad(p.detail.unwrap_or(p.text)))
    })();
    let _ = std::fs::remove_dir_all(&dir);
    r.map(|_| version.into())
}

fn latest(w: &Web, c: &Value) -> Check {
    let v = w.text(&format!("{}/linux-amd64/LATEST", c["butler"]["base"].as_str().unwrap_or_default()))?;
    let v: String = v.trim().chars().take(60).collect();
    if v.split('.').count() == 3 && v.bytes().all(|b| b.is_ascii_digit() || b == b'.') { Ok(v) } else { changed(format!("LATEST: {v}")) }
}

fn isolate() -> Check {
    let Some(b) = crate::exec::system_bin("bwrap") else { return changed("bwrap: 404") };
    match crate::exec::run_capture_for(&crate::exec::CommandSpec::new(b, &["--ro-bind", "/", "/", "true"]), Duration::from_secs(10)) {
        Ok((0, ..)) => Ok("bwrap".into()),
        Ok((_, _, e)) | Err(e) => changed(format!("bwrap: {}", e.trim())),
    }
}

// ---------- El resultado ----------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Part {
    Lists,
    Filters,
    Pages,
    Ratings,
    Butler,
    Isolate,
}
const PARTS: [Part; 6] = [Part::Lists, Part::Filters, Part::Pages, Part::Ratings, Part::Butler, Part::Isolate];

impl Part {
    fn name(self) -> String {
        match self {
            Part::Lists => tr!("Listas de juegos"),
            Part::Filters => tr!("Filtros y géneros"),
            Part::Pages => tr!("Páginas de los juegos"),
            Part::Ratings => tr!("Notas y juegos para adultos"),
            Part::Butler => tr!("Instalar y actualizar juegos"),
            Part::Isolate => tr!("Abrir los juegos aislados"),
        }
    }
    /// Qué se nota si falla.
    fn effect(self) -> String {
        match self {
            Part::Lists => tr!("La pestaña de itch.io sale vacía o con la última copia guardada."),
            Part::Filters => tr!("Algún filtro o género no funciona. El resto de la pestaña va bien."),
            Part::Pages => tr!("La página de cada juego sale incompleta o no se abre."),
            Part::Ratings => tr!("Los juegos salen sin nota, o los que son para adultos salen sin tapar."),
            Part::Butler => tr!("No se pueden instalar ni actualizar juegos de itch.io."),
            Part::Isolate => tr!("Los juegos se abren sin aislar, o no se abren hasta que lo quites en sus opciones."),
        }
    }
}

struct Done {
    part: Part,
    name: String,
    /// La lee la app de otra manera si falla: la comprobación que lo dice.
    spare: Option<&'static str>,
    /// Es el plan B: si falla, no se nota mientras lo normal funcione.
    backup: bool,
    result: Check,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Line {
    pub name: String,
    /// ok, warn (algo ha cambiado pero no se nota) o bad.
    pub state: &'static str,
    pub effect: String,
    pub todo: String,
    pub details: Vec<String>,
}

#[derive(Serialize, Clone, Debug)]
pub struct Report {
    pub state: &'static str,
    pub head: String,
    pub parts: Vec<Line>,
    /// Todo, para copiarlo.
    pub text: String,
}

fn explain(done: &[Done]) -> (&'static str, String, Vec<Line>) {
    let works = |name: &str| done.iter().any(|d| d.name == name && d.result.is_ok());
    let no_lists = done.iter().filter(|d| d.part == Part::Lists && !d.backup).all(|d| d.result.is_err());
    let covered = |d: &Done| d.backup || d.spare.is_some_and(works) || no_lists && matches!(&d.result, Err(Changed(w)) if w == NO_GAME);
    let parts: Vec<Line> = PARTS
        .into_iter()
        .map(|p| {
            let bad: Vec<(&Done, &Bad)> = done.iter().filter(|d| d.part == p).filter_map(|d| Some((d, d.result.as_ref().err()?))).collect();
            let serious: Vec<_> = bad.iter().filter(|(d, _)| !covered(d)).collect();
            let details = bad.iter().map(|(d, Later(w) | Changed(w))| format!("{}: {w}", d.name)).collect();
            let (state, effect) = match (bad.is_empty(), serious.is_empty()) {
                (true, _) => ("ok", String::new()),
                (_, true) => ("warn", tr!("Nada por ahora: Linux Store lo lee de otra manera.")),
                // Sin listas, los filtros fallan por lo mismo.
                _ if p == Part::Filters && no_lists => ("bad", Part::Lists.effect()),
                _ => ("bad", p.effect()),
            };
            let todo = if state == "ok" {
                String::new()
            } else if p == Part::Isolate {
                tr!("Instala el paquete «bubblewrap» con el gestor de tu distro. Si ya lo tienes, es tu sistema el que no lo permite.")
            } else if bad.iter().all(|b| matches!(b.1, Later(_))) {
                tr!("Nada: suele arreglarse solo. Vuelve a comprobarlo dentro de un rato.")
            } else {
                tr!("Mira si hay una versión nueva de Linux Store. Si ya tienes la última, copia el informe y mándalo en un aviso de GitHub.")
            };
            Line { name: p.name(), state, effect, todo, details }
        })
        .collect();
    let mut serious = done.iter().filter(|d| !covered(d)).filter_map(|d| Some((d.part, d.result.as_ref().err()?))).peekable();
    let (state, head) = if serious.peek().is_none() {
        if parts.iter().all(|p| p.state == "ok") { ("ok", tr!("itch.io funciona bien con Linux Store.")) } else { ("warn", tr!("itch.io funciona, pero ha cambiado algo. Aún no se nota.")) }
    } else {
        let v: Vec<_> = serious.collect();
        let rest: Vec<_> = v.iter().filter(|x| x.0 != Part::Isolate).collect();
        if rest.is_empty() {
            ("bad", tr!("itch.io funciona, pero este equipo no puede aislar los juegos."))
        } else if rest.iter().all(|x| matches!(x.1, Later(_))) {
            ("bad", tr!("itch.io falla ahora mismo, pero parece pasajero."))
        } else {
            ("bad", tr!("itch.io ha cambiado y una parte ya no funciona con Linux Store."))
        }
    };
    (state, head, parts)
}

fn report(state: &'static str, head: String, parts: Vec<Line>, done: &[Done], extra: Option<String>) -> Report {
    let mut t = vec![format!("Linux Store {} · itch.io · {}", env!("CARGO_PKG_VERSION"), std::env::consts::ARCH), String::new(), head.clone()];
    t.extend(extra.map(|e| format!("  {e}")));
    for p in &parts {
        t.push(String::new());
        t.push(format!("{} {}", match p.state { "ok" => "✓", "warn" => "!", _ => "✗" }, p.name));
        if p.state != "ok" {
            t.push(format!("  {} {}", tr!("Qué se nota:"), p.effect));
            t.push(format!("  {} {}", tr!("Qué hacer:"), p.todo));
        }
    }
    if !done.is_empty() {
        t.push(String::new());
        t.push(tr!("Detalles técnicos"));
        t.extend(done.iter().map(|d| match &d.result {
            Ok(v) => format!("✓ {}: {v}", d.name),
            Err(Later(w) | Changed(w)) => format!("✗ {}: {w}", d.name),
        }));
    }
    Report { state, head, parts, text: t.join("\n") + "\n" }
}

// ---------- Hacerlo ----------

/// Cambia al empezar otra o al parar: la que estuviera en marcha lo deja.
static TURN: AtomicU64 = AtomicU64::new(0);

/// Mira todo. `step`: por cuál va y cuántas son; con false, se para.
fn check(butler_too: bool, mut step: impl FnMut(usize, usize) -> bool) -> Option<Report> {
    let c = expected();
    let w = Web::new(c["site"].as_str().unwrap_or("https://itch.io"));
    // Lo primero, si contesta: si no, lo demás fallaría todo por lo mismo.
    if let Err(e) = w.text(&w.site) {
        let (Later(why) | Changed(why)) = &e;
        let head = if why.starts_with("HTTP 5") || why.starts_with("HTTP 429") {
            tr!("itch.io no funciona ahora mismo. Es cosa suya y suele pasarse solo.")
        } else if matches!(e, Changed(_)) {
            tr!("itch.io contesta, pero no deja entrar a Linux Store.")
        } else if w.once("https://flathub.org/", MAX, 20).is_err() {
            tr!("No hay conexión a internet, así que no se puede comprobar.")
        } else {
            tr!("Hay internet, pero itch.io no contesta: puede estar caído o bloqueado en tu red.")
        };
        return Some(report("bad", head, vec![], &[], Some(why.clone())));
    }

    type Job<'a> = (Part, String, Option<&'static str>, bool, Box<dyn Fn(&mut Seen) -> Check + 'a>);
    let (w, c, m) = (&w, &c, &c["marks"]);
    let (cells, pages) = ("cells", "page id");
    let mut jobs: Vec<Job> = vec![];
    let feed = |part, path: String, linux| -> Job { (part, path.clone(), Some(cells), false, Box::new(move |s: &mut Seen| rss(w, s, &path, linux))) };
    for o in list(&c["orders"]) {
        jobs.push(feed(Part::Lists, format!("games{}{o}/platform-linux.xml?page=1", if o.is_empty() { "" } else { "/" }), true));
    }
    jobs.push(feed(Part::Lists, "tools/platform-linux.xml?page=1".into(), true));
    jobs.push((Part::Lists, cells.into(), None, true, Box::new(move |_| {
        let t = w.text(&format!("{}/games/platform-linux?page=1", w.site))?;
        has(&t, m, &["cell", "cell_title", "cell_text", "linux"])?;
        Ok(t.matches(m["cell"].as_str().unwrap_or("?")).count().to_string())
    })));
    for p in list(&c["prices"]).into_iter().filter(|p| !p.is_empty()) {
        jobs.push(feed(Part::Filters, format!("games/{p}/platform-linux.xml?page=1"), true));
    }
    for p in c["platforms"].as_array().into_iter().flatten().filter_map(|p| p[1].as_str()).filter(|p| *p != "platform-linux") {
        jobs.push(feed(Part::Filters, format!("games/{p}.xml?page=1"), false));
    }
    // Un género, uno que solo existe como etiqueta y dos a la vez (por orden).
    for g in ["action", "card-game", "2d/tag-horror"] {
        jobs.push(feed(Part::Filters, format!("games/platform-linux/tag-{g}.xml?page=1"), true));
    }
    // Si falla, valen las que trae la app.
    jobs.push((Part::Filters, "tags".into(), None, true, Box::new(move |_| tags(w, m))));
    jobs.push((Part::Pages, "data.json".into(), Some(pages), false, Box::new(move |s| data(w, s))));
    jobs.push((Part::Pages, "page".into(), None, false, Box::new(move |s| {
        has(&w.text(first(s)?)?, m, &["description", "files", "file", "info"]).map(|_| "description, files".into())
    })));
    jobs.push((Part::Pages, pages.into(), None, true, Box::new(move |s| basic(w, m, s))));
    jobs.push((Part::Ratings, "rating".into(), None, false, Box::new(move |_| rating(w, m))));
    jobs.push((Part::Ratings, "adult".into(), None, false, Box::new(move |_| adult(w, c))));
    // Una versión más nueva no hace falta: la app usa la probada.
    jobs.push((Part::Butler, "butler LATEST".into(), None, true, Box::new(move |_| latest(w, c))));
    if butler_too {
        jobs.push((Part::Butler, "butler".into(), None, false, Box::new(move |_| butler(w, c))));
    }
    jobs.push((Part::Isolate, "bubblewrap".into(), None, false, Box::new(|_| isolate())));

    let (total, mut seen, mut done) = (jobs.len(), Seen::default(), vec![]);
    for (n, (part, name, spare, backup, f)) in jobs.into_iter().enumerate() {
        if !step(n, total) {
            return None;
        }
        let result = catch_unwind(AssertUnwindSafe(|| f(&mut seen))).unwrap_or_else(|_| changed("panic"));
        done.push(Done { part, name, spare, backup, result });
    }
    let (state, head, parts) = explain(&done);
    Some(report(state, head, parts, &done, None))
}

/// Comprueba itch.io. Va avisando con «itch-check» ([por cuál va, cuántas son]).
/// None: se ha parado, o ha empezado otra.
#[tauri::command]
pub async fn itch_check(app: tauri::AppHandle) -> Result<Option<Report>, String> {
    let mine = TURN.fetch_add(1, Ordering::SeqCst) + 1;
    tauri::async_runtime::spawn_blocking(move || {
        check(true, |n, total| {
            let go = TURN.load(Ordering::SeqCst) == mine;
            if go {
                let _ = app.emit("itch-check", (n, total));
            }
            go
        })
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn itch_check_stop() {
    TURN.fetch_add(1, Ordering::SeqCst);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn done(part: Part, name: &str, spare: Option<&'static str>, backup: bool, result: Check) -> Done {
        Done { part, name: name.into(), spare, backup, result }
    }

    #[test]
    fn dice_lo_que_se_nota() {
        let ok = || Ok("1".to_string());
        let state = |v: &[Done], p: usize| explain(v).2[p].state;
        let v = [done(Part::Lists, "games", Some("cells"), false, ok()), done(Part::Isolate, "bubblewrap", None, false, ok())];
        assert_eq!((explain(&v).0, explain(&v).2.len()), ("ok", PARTS.len()));
        // Falla el RSS y vale la página: no se nota.
        let v = [done(Part::Lists, "games", Some("cells"), false, changed("x")), done(Part::Lists, "cells", None, true, ok())];
        assert_eq!((explain(&v).0, state(&v, 0)), ("warn", "warn"));
        // Fallan las dos, y sin listas no hay juego con el que mirar las páginas.
        let v = [done(Part::Lists, "games", Some("cells"), false, changed("x")), done(Part::Lists, "cells", None, true, changed("x")), done(Part::Pages, "page", None, false, changed(NO_GAME))];
        assert_eq!((explain(&v).0, state(&v, 0), state(&v, 2)), ("bad", "bad", "warn"));
        // Un tropiezo suyo no se cuenta como un cambio.
        let head = |r: Bad, p| explain(&[done(p, "x", None, false, Err(r))]).1;
        assert_ne!(head(Later("HTTP 503".into()), Part::Lists), head(Changed("x".into()), Part::Lists));
        assert_ne!(head(Changed("x".into()), Part::Isolate), head(Changed("x".into()), Part::Lists));
        let v = [done(Part::Butler, "butler", None, false, changed("SHA-256 abc"))];
        let r = report("bad", "Mal".into(), explain(&v).2, &v, None);
        assert!(r.text.contains("✗ butler: SHA-256 abc") && r.text.contains("Mal"), "{}", r.text);
    }

    #[test]
    fn solo_paginas_de_itch() {
        let w = Web::new("https://itch.io/");
        assert_eq!(w.game("https://a.itch.io/b/").as_deref(), Some("https://a.itch.io/b"));
        for u in ["http://a.itch.io/b", "https://evil.com/itch.io", "https://aitch.io/x", "file:///etc/passwd", ""] {
            assert!(w.game(u).is_none(), "{u}");
        }
        assert!(Web::new("http://127.0.0.1:9").game("https://a.itch.io/b").is_none());
    }

    /// Una vuelta entera contra itch.io de verdad: baja butler (20 MB).
    #[test]
    #[ignore]
    fn itch_de_verdad() {
        let r = check(true, |_, _| true).unwrap();
        println!("{}", r.text);
        assert_ne!(r.parts.len(), 0);
    }
}
