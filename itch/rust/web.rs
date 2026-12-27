//! Lo que se ve sin cuenta: las listas (RSS) y la ficha de cada juego
//! (data.json, que itch.io documenta, y su página para lo que ese no trae).
//!
//! Todo es optativo menos el título y la dirección: si itch.io cambia un
//! detalle, falta ese detalle y no la tienda entera. La última respuesta buena
//! se guarda y se enseña si la siguiente falla.

use super::config;
use super::problema::{Kind, Problem};
use crate::github::readme::{self, Block};
use crate::keep::Hold;
use quick_xml::events::Event;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::Read;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{Duration, SystemTime};

const MAX: u64 = 8 * 1024 * 1024;
const LIST_TTL: u64 = 3600;
/// Hasta esta edad, una lista se enseña al momento y se pone al día por detrás.
const LIST_OLD: u64 = 2 * 86400;

pub fn agent() -> &'static ureq::Agent {
    static A: OnceLock<ureq::Agent> = OnceLock::new();
    A.get_or_init(|| {
        ureq::AgentBuilder::new()
            .https_only(!config::local(&config::get().site))
            .redirects(5)
            // La clave no se manda a donde redirijan, sea donde sea.
            .redirect_auth_headers(ureq::RedirectAuthHeaders::Never)
            .timeout_connect(Duration::from_secs(10))
            .timeout_read(Duration::from_secs(30))
            .user_agent(concat!("LinuxStore/", env!("CARGO_PKG_VERSION")))
            .build()
    })
}

/// itch.io y las páginas de sus autores (algo.itch.io). Nada más.
pub fn is_page(url: &str) -> bool {
    let site = &config::get().site;
    if config::local(site) {
        return url.starts_with(&format!("{site}/"));
    }
    let clean = !url.chars().any(|c| c.is_control() || c.is_whitespace() || "\"<>\\^`{|}'".contains(c));
    let own = crate::http::https_host(site).unwrap_or_default();
    clean && !own.is_empty() && crate::http::https_host(url).is_some_and(|h| h == own || h.ends_with(&format!(".{own}")))
}

/// Un tropiezo suyo (5xx, o que pida ir más despacio) suele durar un momento.
fn patient(url: &str, key: Option<&str>) -> Result<ureq::Response, Problem> {
    let mut r = ask(url, key);
    for wait in [1200, 3000] {
        if !matches!(&r, Err(e) if e.kind == Kind::Server) {
            break;
        }
        std::thread::sleep(Duration::from_millis(wait));
        r = ask(url, key);
    }
    r
}

fn get(url: &str) -> Result<String, Problem> {
    let r = patient(url, None)?;
    // Algunos géneros tienen otra dirección («genre-» en vez de «tag-») e itch.io
    // redirige a ella sin el número de página: siempre saldría la primera.
    let to = r.get_url().to_string();
    let r = match url.split_once("?page=") {
        Some((_, n)) if n != "1" && to != url && !to.contains("page=") && is_page(&to) => ask(&format!("{to}?page={n}"), None)?,
        _ => r,
    };
    read_all(r, url)
}

fn read_all(r: ureq::Response, url: &str) -> Result<String, Problem> {
    let mut b = Vec::new();
    r.into_reader().take(MAX + 1).read_to_end(&mut b).map_err(Problem::net)?;
    if b.len() as u64 > MAX {
        return Err(Problem::format(format!("> {} MB: {url}", MAX >> 20)));
    }
    Ok(String::from_utf8_lossy(&b).into_owned())
}

/// `key`: la de la sesión, solo para la API.
fn ask(url: &str, key: Option<&str>) -> Result<ureq::Response, Problem> {
    ask_once(url, key).inspect_err(|e| crate::note!("[itch.io] {url}: {e}"))
}

fn ask_once(url: &str, key: Option<&str>) -> Result<ureq::Response, Problem> {
    if !is_page(url) {
        return Err(Problem::format(url));
    }
    // El límite es para todo, no por trozo: una respuesta que gotea no acabaría
    // nunca.
    let mut q = agent().get(url).timeout(Duration::from_secs(45));
    if let Some(k) = key {
        q = q.set("Authorization", &format!("Bearer {k}"));
    }
    match q.call() {
        Ok(r) => Ok(r),
        // Con un HTML no es la API la que dice que no, sino lo que hay delante.
        Err(ureq::Error::Status(401 | 403, r)) if key.is_some() && !r.content_type().contains("html") => Err(Problem::login()),
        Err(ureq::Error::Status(c @ (500..=599 | 429), _)) => Err(Problem::server(c)),
        Err(ureq::Error::Status(404 | 410, _)) => Err(Problem::new(Kind::Game, tr!("Este juego ya no está en itch.io.")).with("HTTP 404")),
        Err(ureq::Error::Status(c, _)) => Err(Problem::format(format!("HTTP {c} {url}"))),
        Err(e) => Err(Problem::net(e)),
    }
}

fn cache(url: &str) -> PathBuf {
    let d = crate::paths::cache_dir().join("itch");
    let _ = std::fs::create_dir_all(&d);
    d.join(sha1_smol::Sha1::from(url).digest().to_string())
}

/// Se ha pedido refrescar: lo guardado antes de esto (en milisegundos) está
/// caducado, aunque sigue valiendo si itch.io falla.
static SINCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn expire() {
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    SINCE.store(now, std::sync::atomic::Ordering::SeqCst);
}

fn age(p: &std::path::Path) -> Option<u64> {
    let at = std::fs::metadata(p).ok()?.modified().ok()?;
    if at.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_millis() < SINCE.load(std::sync::atomic::Ordering::SeqCst) as u128 {
        return Some(u64::MAX);
    }
    SystemTime::now().duration_since(at).ok().map(|d| d.as_secs())
}

/// Pide una dirección y la interpreta. Si algo falla, lo último que se entendió
/// y por qué no es lo de ahora.
fn fetch<T>(url: &str, ttl: u64, read: impl Fn(&str) -> Option<T>) -> Result<(T, Option<Problem>), Problem> {
    let p = cache(url);
    let kept = || std::fs::read_to_string(&p).ok().and_then(|t| read(&t));
    if age(&p).is_some_and(|a| a < ttl) {
        if let Some(v) = kept() {
            return Ok((v, None));
        }
    }
    let r = get(url).and_then(|t| read(&t).map(|v| (t, v)).ok_or_else(|| Problem::format(url)));
    match r {
        Ok((t, v)) => {
            // Solo se guarda lo que se ha entendido.
            let _ = crate::appimage::write_atomic(&p, t.as_bytes(), 0o600);
            Ok((v, None))
        }
        Err(e) => kept().map(|v| (v, Some(e.clone()))).ok_or(e),
    }
}

/// Listas y fichas guardadas hace más de un mes.
pub fn prune() {
    let Ok(rd) = std::fs::read_dir(crate::paths::cache_dir().join("itch")) else { return };
    for p in rd.flatten().map(|e| e.path()).filter(|p| age(p).is_some_and(|a| a > 30 * 86400)) {
        let _ = std::fs::remove_file(p);
    }
}

// ---------- Listas ----------

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub url: String,
    pub title: String,
    pub author: String,
    pub text: String,
    pub cover: Option<String>,
    /// Como lo escribe itch.io («$4.99»); None si es gratis.
    pub price: Option<String>,
    /// El mismo, en número y con su moneda, para comparar.
    pub amount: f64,
    pub currency: String,
    /// Con rebaja: el precio de antes y el tanto por ciento.
    pub full: Option<String>,
    pub off: u32,
    pub updated: Option<String>,
    /// linux, windows, mac, android, web.
    pub platforms: Vec<String>,
    /// La nota (de 0 a 5) y cuántos votos, si ya se sabe: ver «Notas».
    pub rating: Option<(f64, u64)>,
    /// Es para adultos. None: no se sabe.
    pub adult: Option<bool>,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Filter {
    pub tools: bool,
    pub order: String,
    pub price: String,
    /// Tiene que llevarlas todas.
    pub tags: Vec<String>,
    /// Vale cualquiera de ellas; ninguna es todas.
    pub platforms: Vec<String>,
    /// La página de un autor: todo lo suyo, sin los demás filtros.
    pub author: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct List {
    pub items: Vec<Item>,
    pub more: bool,
    /// No se ha podido poner al día: es de antes.
    pub stale: Option<Problem>,
}

const PER_PAGE: usize = 36;

fn slug(s: &str) -> bool {
    !s.is_empty() && s.len() <= 60 && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Lo que hay que pedir para ver esas plataformas. Varias en la misma dirección
/// son «a la vez» y aquí se quiere «cualquiera», así que se pide una lista por
/// cada una; con todas (o ninguna) no se filtra.
fn wanted<'a>(c: &'a config::Config, f: &Filter) -> Vec<Option<&'a (String, String)>> {
    let some: Vec<_> = c.platforms.iter().filter(|p| f.platforms.contains(&p.0)).map(Some).collect();
    if some.is_empty() || some.len() == c.platforms.len() {
        vec![None]
    } else {
        some
    }
}

/// La dirección de una lista.
fn list_url(c: &config::Config, f: &Filter, platform: Option<&str>, page: u32) -> String {
    let mut u = format!("{}/{}", c.site, if f.tools { "tools" } else { "games" });
    let mut add = |s: String| u.push_str(&format!("/{s}"));
    if !f.order.is_empty() && c.orders.contains(&f.order) {
        add(f.order.clone());
    }
    if !f.price.is_empty() && c.prices.contains(&f.price) {
        add(f.price.clone());
    }
    if let Some(p) = platform.filter(|p| slug(p)) {
        add(p.into());
    }
    // Los géneros, como etiquetas: «genre-» solo conoce algunos y con el resto
    // (cartas, lucha, carreras…) devuelve la lista sin filtrar, sin avisar.
    // Por orden: si no, itch.io redirige y se pierde el número de página.
    let tags: std::collections::BTreeSet<_> = f.tags.iter().filter(|t| slug(t)).take(10).map(|t| format!("tag-{t}")).collect();
    tags.into_iter().for_each(add);
    format!("{u}.xml?page={}", page.clamp(1, 200))
}

fn clean(s: &str) -> String {
    s.chars().filter(|c| !matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}') && (!c.is_control() || *c == '\n')).collect::<String>().trim().to_string()
}

/// Texto sin etiquetas.
fn plain(html: &str) -> String {
    let mut out = String::new();
    let mut tag = false;
    for c in html.chars() {
        match c {
            '<' => tag = true,
            '>' if tag => tag = false,
            c if !tag => out.push(c),
            _ => {}
        }
    }
    clean(&readme::unescape(&out)).split_whitespace().collect::<Vec<_>>().join(" ")
}

fn author_of(url: &str) -> String {
    crate::http::https_host(url).and_then(|h| h.split('.').next().map(String::from)).unwrap_or_default()
}

/// Una imagen de itch.io (img.itch.zone hoy). Se pide sin cookies y pasa por
/// media://, así que basta con que sea https.
fn image(u: &str) -> Option<String> {
    let u = u.trim();
    (u.len() < 1000 && crate::http::https_host(u).is_some_and(|h| h.ends_with("itch.zone") || h.ends_with("itch.io"))).then(|| u.to_string())
}

/// El número de un precio como lo escribe itch.io: «$4.99», «€4,99», «1,299.00».
pub fn amount(v: &str) -> f64 {
    let n: String = v.chars().filter(|c| c.is_ascii_digit() || matches!(c, '.' | ',')).collect();
    let n = n.trim_matches(['.', ',']);
    // El último separador es el de los decimales si deja uno o dos detrás.
    let (whole, cents) = match n.rfind(['.', ',']) {
        Some(i) if n.len() - i <= 3 => (&n[..i], &n[i + 1..]),
        _ => (n, ""),
    };
    format!("{}.{cents}0", whole.replace(['.', ','], "")).parse().unwrap_or(0.0)
}

/// None si eso no es una lista de itch.io, o no ha llegado entera.
fn parse_rss(xml: &str) -> Option<Vec<Item>> {
    if !xml.contains("<rss") || !xml.contains("</rss>") {
        return None;
    }
    let mut r = quick_xml::Reader::from_str(xml);
    r.config_mut().check_end_names = false;
    let (mut out, mut path) = (vec![], Vec::<String>::new());
    let mut cur: Option<Item> = None;
    let mut full_title = String::new();
    let mut text = String::new();
    loop {
        match r.read_event() {
            Ok(Event::Start(e)) => {
                let n = String::from_utf8_lossy(e.local_name().as_ref()).to_ascii_lowercase();
                if n == "item" {
                    cur = Some(Item::default());
                    full_title.clear();
                }
                path.push(n);
                text.clear();
            }
            Ok(Event::Text(t)) => text.push_str(&String::from_utf8_lossy(&t)),
            Ok(Event::GeneralRef(t)) => text.push_str(&readme::unescape(&format!("&{};", String::from_utf8_lossy(&t)))),
            Ok(Event::CData(t)) => text.push_str(&String::from_utf8_lossy(&t)),
            Ok(Event::End(_)) => {
                let n = path.pop().unwrap_or_default();
                let v = clean(&text);
                text.clear();
                let Some(it) = cur.as_mut() else { continue };
                match n.as_str() {
                    "title" => full_title = v,
                    "plaintitle" => it.title = v,
                    "link" => it.url = v,
                    "guid" if it.url.is_empty() => it.url = v,
                    "imageurl" => it.cover = image(&v),
                    "currency" => it.currency = v.chars().filter(|c| c.is_ascii_uppercase()).take(3).collect(),
                    "fullprice" => it.full = paid(&v),
                    "discountpercent" => it.off = v.parse().unwrap_or(0),
                    "price" => it.price = (v.chars().any(|c| ('1'..='9').contains(&c))).then_some(v),
                    "description" => it.text = plain(&v),
                    "updatedate" => it.updated = Some(v).filter(|v| !v.is_empty()),
                    p @ ("linux" | "windows" | "osx" | "android" | "html") if path.last().is_some_and(|x| x == "platforms") && v == "yes" => {
                        it.platforms.push(match p { "osx" => "mac", "html" => "web", p => p }.into());
                    }
                    "item" => {
                        let mut it = cur.take().unwrap();
                        if it.title.is_empty() {
                            // «Título [Free] [Linux]».
                            it.title = full_title.split(" [").next().unwrap_or("").to_string();
                        }
                        it.author = author_of(&it.url);
                        it.amount = it.price.as_deref().map_or(0.0, amount);
                        // El dólar canadiense también se escribe «$».
                        if !matches!(it.currency.as_str(), "" | "USD") {
                            for p in [&mut it.price, &mut it.full].into_iter().flatten().filter(|p| p.contains('$')) {
                                p.push_str(&format!(" {}", it.currency));
                            }
                        }
                        tidy(&mut it.price, &mut it.full, &mut it.off);
                        if !it.title.is_empty() && is_page(&it.url) {
                            out.push(it);
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    // Había juegos y no se ha entendido ninguno: ha cambiado el formato.
    (!out.is_empty() || !xml.contains("<item")).then_some(out)
}

/// Todo lo de un autor: su página de itch.io. No dice cuáles son para adultos.
fn of_author(url: &str) -> Result<List, Problem> {
    let url = page_url(url).ok_or_else(|| Problem::format(url))?;
    let (mut items, stale) = fetch(&url, LIST_TTL, parse_cells)?;
    learn(items.iter().filter_map(|i| Some((i.url.clone(), Facts { rating: Some(i.rating?), ..Default::default() }))));
    known(&mut items);
    Ok(List { items, more: false, stale })
}

pub fn list(f: &Filter, page: u32) -> Result<List, Problem> {
    if !f.author.is_empty() {
        return of_author(&f.author);
    }
    let urls: Vec<_> = wanted(config::get(), f).into_iter().map(|p| (list_url(config::get(), f, p.map(|p| p.1.as_str()), page), p.map(|p| p.0.as_str()))).collect();
    let all: Vec<_> = std::thread::scope(|s| {
        let t: Vec<_> = urls.iter().map(|(u, p)| s.spawn(|| one_list(u, *p))).collect();
        // De «Mejor valorados», sin más filtros, la página de siempre trae las
        // notas y el RSS no: así no hay que mirarlas juego a juego.
        if f.order == "top-rated" && f.price.is_empty() && f.tags.is_empty() {
            for (u, _) in &urls {
                let web = u.replacen(".xml?", "?", 1);
                let seen = age(&cache(&web)).is_some_and(|a| a < LIST_OLD);
                let work = move || {
                    if let Ok((v, _)) = fetch(&web, LIST_TTL, parse_cells) {
                        learn(v.into_iter().filter_map(|i| Some((i.url, Facts { rating: Some(i.rating?), at: now(), ..Default::default() }))));
                    }
                };
                // Si ya se apuntaron hace poco, no se espera por ellas.
                if seen {
                    std::thread::spawn(work);
                } else {
                    s.spawn(work);
                }
            }
        }
        t.into_iter().map(|t| t.join().unwrap_or_else(|_| Err(Problem::format("")))).collect()
    });
    let mut l = mix(all)?;
    // itch.io no mezcla lo que es para adultos con lo demás: solo sale al pedir una
    // de sus etiquetas, y entonces lo es todo.
    let adult = is_adult(&f.tags);
    if adult {
        learn(l.items.iter().map(|i| (i.url.clone(), Facts { adult: true, ..Default::default() })));
    }
    l.items.iter_mut().for_each(|i| i.adult = Some(adult));
    known(&mut l.items);
    Ok(l)
}

// ---------- Notas ----------
//
// Las listas de itch.io no traen la nota (salvo «Mejor valorados») ni dicen si un
// juego es para adultos. Está al principio de la página de cada uno, así que se
// leen solo esos primeros KB, de los juegos que se ven y como mucho cada dos
// semanas. Si itch.io dice que ya vale, se deja de preguntar un rato.

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Facts {
    /// None: aún no la ha valorado nadie (o no se ha mirado, si `at` es 0).
    pub rating: Option<(f64, u64)>,
    pub adult: bool,
    /// Cuándo se miró, en segundos desde 1970.
    pub at: u64,
}

const FACTS_TTL: u64 = 14 * 86400;
const FACTS_MAX: usize = 6000;
/// Los primeros KB de la página: la nota está en la cabecera, y el aviso de que es
/// para adultos, justo detrás.
const HEAD: u64 = 40 * 1024;

type Known = std::collections::HashMap<String, Facts>;
static KNOWN: std::sync::Mutex<Option<Known>> = std::sync::Mutex::new(None);
/// Hasta cuándo no se pregunta.
static PAUSE: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

fn now() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn facts_file() -> PathBuf {
    let d = crate::paths::cache_dir().join("itch");
    let _ = std::fs::create_dir_all(&d);
    d.join("notas.json")
}

fn with_known<T>(f: impl FnOnce(&mut Known) -> T) -> T {
    let mut g = KNOWN.hold();
    f(g.get_or_insert_with(|| std::fs::read_to_string(facts_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()))
}

/// Apunta lo que se ha sabido. Que algo sea para adultos no se olvida al mirar la
/// nota en un sitio que no lo dice.
fn learn(new: impl Iterator<Item = (String, Facts)>) {
    let new: Vec<_> = new.collect();
    if new.is_empty() {
        return;
    }
    let text = with_known(|k| {
        for (u, f) in new {
            let old = k.entry(u).or_default();
            old.adult |= f.adult;
            if f.at > 0 {
                (old.rating, old.at) = (f.rating, f.at);
            }
        }
        if k.len() > FACTS_MAX {
            let mut at: Vec<u64> = k.values().map(|f| f.at).collect();
            at.sort_unstable();
            let cut = at[at.len() - FACTS_MAX / 2];
            k.retain(|_, f| f.at >= cut);
        }
        serde_json::to_string(k).unwrap_or_default()
    });
    let _ = crate::appimage::write_atomic(&facts_file(), text.as_bytes(), 0o600);
}

/// Completa las tarjetas con lo que ya se sabe, sin preguntar.
pub fn known(items: &mut [Item]) {
    with_known(|k| {
        for i in items {
            if let Some(f) = k.get(&i.url) {
                i.rating = i.rating.or(f.rating);
                if f.adult || (i.adult.is_none() && f.at > 0) {
                    i.adult = Some(f.adult);
                }
            }
        }
    });
}

pub fn is_adult(tags: &[String]) -> bool {
    tags.iter().any(|t| config::get().adult_tags.contains(t))
}

/// La nota que la página da a los buscadores.
fn rating(html: &str) -> Option<(f64, u64)> {
    html.split("application/ld+json\">").skip(1).find_map(|j| {
        let v: Value = serde_json::from_str(j.split("</script>").next()?).ok()?;
        let r = &v["aggregateRating"];
        let n = |v: &Value| v.as_f64().or_else(|| v.as_str()?.parse().ok());
        let (a, c) = (n(&r["ratingValue"])?, n(&r["ratingCount"])?);
        ((0.0..=5.0).contains(&a) && c >= 1.0).then_some((a, c as u64))
    })
}

fn look(url: &str, tags: bool) -> Result<Facts, Problem> {
    let mut b = Vec::new();
    ask(url, None)?.into_reader().take(HEAD).read_to_end(&mut b).map_err(Problem::net)?;
    let html = String::from_utf8_lossy(&b);
    if !html.contains("<html") {
        return Err(Problem::format(url));
    }
    let mut f = Facts { rating: rating(&html), adult: html.contains(config::get().marks.adult.as_str()), at: now() };
    // Sin el aviso, decide su autor con las etiquetas.
    if tags && !f.adult {
        f.adult = get(&format!("{url}/data.json")).ok().and_then(|t| parse_data(&t, url)).is_some_and(|p| is_adult(&p.tags));
    }
    Ok(f)
}

/// Lo que se sabe de esos juegos. Con `ask`, lo que falte se mira ahora, de tres en
/// tres; los que no se han podido mirar no salen. `tags`: no se sabe si son para
/// adultos (vienen de la búsqueda o de la cuenta), así que se miran del todo.
pub fn facts(urls: &[String], ask: bool, tags: bool) -> Known {
    let fresh = |f: &&Facts| f.at > 0 && now().saturating_sub(f.at) < FACTS_TTL;
    let mut out: Known = with_known(|k| urls.iter().filter_map(|u| Some((u.clone(), k.get(u)?.clone()))).collect());
    let paused = || PAUSE.hold().is_some_and(|t| t > std::time::Instant::now());
    if !ask {
        return out;
    }
    let todo: Vec<&String> = urls.iter().filter(|u| page_url(u).as_ref() == Some(*u) && !out.get(*u).as_ref().is_some_and(fresh)).take(40).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let new: Vec<(String, Facts)> = std::thread::scope(|s| {
        let work = || {
            let mut v = vec![];
            while let Some(u) = todo.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)).filter(|_| !paused()) {
                match look(u, tags) {
                    Ok(f) => v.push((u.to_string(), f)),
                    // Que ya no esté es cosa de ese juego; lo demás, de itch.io.
                    Err(e) if e.kind == Kind::Game => {}
                    Err(_) => *PAUSE.hold() = Some(std::time::Instant::now() + Duration::from_secs(300)),
                }
            }
            v
        };
        let t: Vec<_> = (0..3).map(|_| s.spawn(work)).collect();
        t.into_iter().flat_map(|t| t.join().unwrap_or_default()).collect()
    });
    learn(new.iter().cloned());
    for (u, f) in new {
        let adult = f.adult || out.get(&u).is_some_and(|o| o.adult);
        out.insert(u, Facts { adult, ..f });
    }
    out
}

// ---------- Búsqueda por nombre ----------

/// Lo que itch.io encuentra con ese nombre: la misma consulta que hacía butler
/// (`/search/games` en la biblioteca oficial, go-itchio). Hace falta la sesión.
pub fn search(query: &str, page: u32, key: &str) -> Result<Value, Problem> {
    let c = config::get();
    let base = if config::local(&c.site) { &c.site } else { &c.api };
    // La clave no sale de itch.io, diga lo que diga la configuración.
    if !is_page(&format!("{base}/")) {
        return Err(Problem::format(base));
    }
    let q: String = query.trim().chars().take(100).collect();
    let url = format!("{base}/search/games?query={}&page={}", encode(&q), page.clamp(1, 50));
    let v: Value = serde_json::from_str(&read_all(patient(&url, Some(key))?, base)?).map_err(|_| Problem::format(base))?;
    v["games"].is_array().then_some(v).ok_or_else(|| Problem::format(base))
}

/// Para poner un texto en una dirección.
pub fn encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Junta las listas de cada plataforma: una de cada por turno, que es como
/// saldrían ordenadas juntas, y sin repetir. Si alguna falla, valen las demás.
fn mix(all: Vec<Result<List, Problem>>) -> Result<List, Problem> {
    let (mut lists, mut out, mut failed) = (vec![], List { items: vec![], more: false, stale: None }, None);
    for r in all {
        match r {
            Ok(l) => {
                out.more |= l.more;
                out.stale = out.stale.or(l.stale);
                lists.push(l.items.into_iter());
            }
            Err(e) => failed = Some(e),
        }
    }
    if let (true, Some(e)) = (lists.is_empty(), &failed) {
        return Err(e.clone());
    }
    out.stale = out.stale.or(failed);
    let mut seen = std::collections::HashSet::new();
    loop {
        let row: Vec<_> = lists.iter_mut().filter_map(Iterator::next).collect();
        if row.is_empty() {
            return Ok(out);
        }
        out.items.extend(row.into_iter().filter(|i| seen.insert(i.url.clone())));
    }
}

/// Lo guardado, si aún sirve para enseñarlo ya, mientras se pone al día para la
/// próxima vez. Si al ponerlo al día falla, la siguiente se pregunta y se dice.
fn meanwhile(url: &str) -> Option<Vec<Item>> {
    use std::collections::HashMap;
    /// Las que se están poniendo al día, y las que no han podido (`true`).
    static BUSY: std::sync::Mutex<Option<HashMap<String, bool>>> = std::sync::Mutex::new(None);
    let p = cache(url);
    if !age(&p).is_some_and(|a| (LIST_TTL..LIST_OLD).contains(&a)) {
        return None;
    }
    let v = std::fs::read_to_string(&p).ok().and_then(|t| parse_rss(&t))?;
    let start = {
        let mut g = BUSY.hold();
        let m = g.get_or_insert_default();
        if m.get(url) == Some(&true) {
            m.remove(url);
            return None;
        }
        m.insert(url.into(), false).is_none()
    };
    if start {
        let url = url.to_string();
        std::thread::spawn(move || {
            let ok = matches!(fetch(&url, LIST_TTL, parse_rss), Ok((_, None)));
            let mut g = BUSY.hold();
            let m = g.get_or_insert_default();
            if ok {
                m.remove(&url);
            } else {
                m.insert(url, true);
            }
        });
    }
    Some(v)
}

fn one_list(url: &str, platform: Option<&str>) -> Result<List, Problem> {
    let r = meanwhile(url).map_or_else(|| fetch(url, LIST_TTL, parse_rss), |v| Ok((v, None)));
    // Si el RSS cambia o lo quitan, lo mismo está en la página de siempre.
    let changed = match &r {
        Ok((_, stale)) => stale.as_ref().is_some_and(gone),
        Err(e) => gone(e),
    };
    let other = changed.then(|| fetch(&url.replacen(".xml?", "?", 1), LIST_TTL, parse_cells).ok().filter(|r| r.1.is_none())).flatten();
    let (mut items, stale) = other.map_or(r, Ok)?;
    // Si sale en la lista de Linux, es que lo hay para Linux, aunque sus datos
    // solo digan «web».
    if let Some(p) = platform {
        for i in items.iter_mut().filter(|i| !i.platforms.iter().any(|x| x == p)) {
            i.platforms.push(p.into());
        }
    }
    Ok(List { more: items.len() >= PER_PAGE, items, stale })
}

/// Lo que se pedía ya no está o ha cambiado (no es que itch.io esté caído).
fn gone(p: &Problem) -> bool {
    matches!(p.kind, Kind::Format | Kind::Game)
}

/// Lo que hay entre la etiqueta que lleva `mark` y la siguiente.
fn after(html: &str, mark: &str) -> Option<String> {
    let t = &html[html.find(mark)?..];
    let t = plain(&t[t.find('>')? + 1..].split('<').next()?.replace('>', ""));
    (!t.is_empty()).then_some(t)
}

/// El valor de un atributo: lo que va detrás de `name="`.
fn attr(html: &str, name: &str) -> Option<String> {
    let v = html.split_once(&format!("{name}=\""))?.1.split('"').next()?;
    Some(readme::unescape(v))
}

/// «4.88 average rating from 12,181 total ratings».
fn cell_rating(cell: &str, mark: &str) -> Option<(f64, u64)> {
    let t = attr(&cell[cell.find(mark)?..], "data-tooltip")?;
    let mut w = t.split_whitespace();
    let a = w.next()?.parse().ok().filter(|a| (0.0..=5.0).contains(a))?;
    let n = w.find_map(|w| w.replace([',', '.'], "").parse().ok())?;
    Some((a, n))
}

/// La lista, sacada de la página web en vez del RSS.
fn parse_cells(html: &str) -> Option<Vec<Item>> {
    let m = &config::get().marks;
    if !html.contains("</html>") {
        return None;
    }
    let out: Vec<Item> = html
        .split(m.cell.as_str())
        .skip(1)
        .filter_map(|c| {
            let url = page_url(&attr(c, "href")?)?;
            let price = after(c, &m.cell_price).as_deref().and_then(paid);
            Some(Item {
                title: after(c, &m.cell_title)?,
                author: author_of(&url),
                text: after(c, &m.cell_text).unwrap_or_default(),
                cover: attr(c, "data-lazy_src").or_else(|| attr(c, " src")).as_deref().and_then(image),
                amount: price.as_deref().map_or(0.0, amount),
                // La página no dice la moneda más que con su símbolo.
                currency: if price.as_deref().is_none_or(|p| p.starts_with('$')) { "USD".into() } else { String::new() },
                price,
                rating: cell_rating(c, &m.rating),
                updated: None,
                platforms: [(m.linux.as_str(), "linux"), ("icon-windows", "windows"), ("icon-apple", "mac"), ("icon-android", "android"), ("web_flag", "web")].iter().filter(|p| c.contains(p.0)).map(|p| p.1.to_string()).collect(),
                url,
                ..Default::default()
            })
        })
        .collect();
    (!out.is_empty()).then_some(out)
}

// ---------- Etiquetas ----------

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Tag {
    pub slug: String,
    /// Como la escribe itch.io, en inglés.
    pub name: String,
}

const TAGS: &str = include_str!("../etiquetas.json");
const TAGS_TTL: u64 = 14 * 86400;

fn tags_file() -> PathBuf {
    crate::paths::cache_dir().join("itch-etiquetas.json")
}

fn read_tags(json: &str) -> Option<Vec<Tag>> {
    let v: Vec<(String, String)> = serde_json::from_str(json).ok()?;
    let v: Vec<_> = v.into_iter().filter(|t| slug(&t.0) && !t.1.is_empty()).map(|(slug, name)| Tag { slug, name }).collect();
    (!v.is_empty()).then_some(v)
}

/// Las que trae la app, o las últimas que se han traído.
pub fn tags() -> Vec<Tag> {
    std::fs::read_to_string(tags_file()).ok().and_then(|t| read_tags(&t)).or_else(|| read_tags(TAGS)).unwrap_or_default()
}

/// De «/games/tag-rpg», «/game-assets/tag-16x16» o «/games/genre-action»: rpg,
/// 16x16, action.
fn tag_slug(href: &str) -> Option<String> {
    let s = href.split(['?', '#']).next()?.rsplit('/').next()?;
    let s = s.strip_prefix("tag-").or_else(|| s.strip_prefix("genre-")).unwrap_or(s);
    slug(s).then(|| s.to_string())
}

/// Todas las del desplegable de la página (por orden alfabético).
fn parse_all_tags(html: &str) -> Vec<Tag> {
    let Some((_, t)) = html.split_once(config::get().marks.tags.as_str()) else { return vec![] };
    let t = t.split("</select>").next().unwrap_or("");
    t.split("<option ").skip(1).filter_map(|o| Some(Tag { slug: tag_slug(&attr(o, "value")?)?, name: plain(o.split_once('>')?.1.split("</").next()?) })).filter(|t| !t.name.is_empty()).collect()
}

/// Las de una página, por orden de uso.
fn parse_tag_page(html: &str) -> Vec<String> {
    let mark = config::get().marks.tag.as_str();
    let hits = html.match_indices(mark).filter_map(|(i, _)| {
        let tag = &html[html[..i].rfind('<')?..];
        tag_slug(&attr(&tag[..tag.find('>')?], "href")?)
    });
    hits.collect()
}

/// Las más usadas delante; las que no salen por uso, detrás.
fn order_tags(all: Vec<Tag>, used: &[String]) -> Vec<Tag> {
    let at: std::collections::HashMap<_, _> = used.iter().enumerate().rev().map(|(i, s)| (s.as_str(), i)).collect();
    let mut all = all;
    all.sort_by_key(|t| at.get(t.slug.as_str()).copied().unwrap_or(usize::MAX));
    let mut seen = std::collections::HashSet::new();
    all.retain(|t| seen.insert(t.slug.clone()));
    all
}

fn fetch_tags(pause: Duration) -> Result<Vec<Tag>, Problem> {
    let url = |n: usize| format!("{}/tags?page={n}", config::get().site);
    let first = get(&url(1))?;
    let all = parse_all_tags(&first);
    let mut used = parse_tag_page(&first);
    for n in 2..=60 {
        if used.is_empty() || used.len() >= all.len() {
            break;
        }
        std::thread::sleep(pause);
        let more = parse_tag_page(&get(&url(n))?);
        if more.is_empty() {
            break;
        }
        used.extend(more);
    }
    if used.is_empty() {
        return Err(Problem::format(url(1)));
    }
    Ok(order_tags(all, &used))
}

/// Si hace días que no se miran, las trae otra vez, sin prisa. Una lista
/// mucho más corta es que la página ha cambiado: se queda la buena.
pub fn refresh_tags() -> Result<Option<Vec<Tag>>, Problem> {
    static BUSY: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let Ok(_one) = BUSY.try_lock() else { return Ok(None) };
    // Cuándo se miró por última vez, saliera bien o mal. La primera vez basta
    // con las que trae la app.
    let p = tags_file();
    let tried = p.with_extension("mirado");
    let old = age(&tried);
    if old.is_some_and(|a| a < TAGS_TTL) {
        return Ok(None);
    }
    let _ = std::fs::create_dir_all(crate::paths::cache_dir());
    let _ = std::fs::write(&tried, "");
    if old.is_none() {
        return Ok(None);
    }
    let have = tags();
    let v = fetch_tags(Duration::from_millis(if config::local(&config::get().site) { 0 } else { 1500 }))?;
    if v.len() * 10 < have.len() * 8 {
        return Err(Problem::format(format!("/tags: {} < {}", v.len(), have.len())));
    }
    let t: Vec<_> = v.iter().map(|t| (&t.slug, &t.name)).collect();
    let _ = crate::appimage::write_atomic(&p, serde_json::to_string(&t).unwrap_or_default().as_bytes(), 0o600);
    Ok((v != have).then_some(v))
}

// ---------- Ficha ----------

#[derive(Serialize, Clone, Debug, Default)]
pub struct File {
    pub name: String,
    /// Como lo escribe itch.io («891 MB»).
    pub size: String,
    pub linux: bool,
    /// Se puede bajar sin comprar el juego.
    pub demo: bool,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Page {
    pub id: i64,
    pub url: String,
    pub title: String,
    pub author: String,
    pub author_url: Option<String>,
    pub cover: Option<String>,
    /// La portada a su tamaño original.
    pub cover_full: Option<String>,
    pub price: Option<String>,
    /// Con rebaja: el precio de antes y el tanto por ciento.
    pub full: Option<String>,
    pub off: u32,
    /// Dónde se compra.
    pub buy: String,
    /// Se juega en su página, en el navegador.
    pub web: bool,
    /// Gratis, pero el autor acepta un pago voluntario.
    pub suggested: Option<String>,
    pub tags: Vec<String>,
    /// (miniatura, imagen grande)
    pub shots: Vec<(String, String)>,
    // Lo de aquí abajo sale de la página: puede faltar.
    pub description: Vec<Block>,
    pub files: Vec<File>,
    pub rating: Option<(f64, u64)>,
    /// Es para adultos: lo dicen sus etiquetas o su página avisa.
    pub adult: bool,
    pub facts: Vec<(&'static str, String)>,
    /// La página no se ha podido leer: la ficha sale con lo básico.
    pub partial: bool,
    pub stale: Option<Problem>,
}

fn paid(v: &str) -> Option<String> {
    v.chars().any(|c| ('1'..='9').contains(&c)).then(|| v.to_string())
}

/// La rebaja, solo si la hay y dice algo: gratis antes y ahora no es una rebaja.
fn tidy(price: &mut Option<String>, full: &mut Option<String>, off: &mut u32) {
    if !(1..=100).contains(off) || full.is_none() || full == price {
        (*full, *off) = (None, 0);
    }
}

fn parse_data(json: &str, url: &str) -> Option<Page> {
    let v: Value = serde_json::from_str(json).ok()?;
    let s = |v: &Value| v.as_str().map(clean).filter(|s| !s.is_empty());
    let author = &v["authors"][0];
    let shots: Vec<_> = v["screenshots"].as_array().into_iter().flatten().filter_map(|x| image(x.as_str()?)).take(30).map(|u| (u.clone(), u)).collect();
    let mut price = s(&v["price"]).as_deref().and_then(paid);
    let mut full = s(&v["original_price"]).as_deref().and_then(paid);
    let mut off = v["sale"]["rate"].as_f64().filter(|r| (0.0..=100.0).contains(r)).unwrap_or(0.0) as u32;
    tidy(&mut price, &mut full, &mut off);
    Some(Page {
        full,
        off,
        buy: format!("{url}{}", config::get().purchase),
        id: v["id"].as_i64().filter(|i| *i > 0)?,
        url: url.into(),
        title: s(&v["title"])?,
        author: s(&author["name"]).unwrap_or_else(|| author_of(url)),
        author_url: s(&author["url"]).filter(|u| is_page(u) || is_page(&format!("{u}/"))),
        cover: v["cover_image"].as_str().and_then(image),
        price,
        suggested: s(&v["suggested_price"]).as_deref().and_then(paid),
        tags: v["tags"].as_array().into_iter().flatten().filter_map(|t| t.as_str()).filter(|t| slug(t)).map(String::from).take(30).collect(),
        shots,
        ..Default::default()
    })
}

/// Lo que hay dentro del `<div …>` cuyo atributo class contiene `class`.
fn inner<'a>(html: &'a str, class: &str) -> Option<&'a str> {
    let at = html.match_indices(class).map(|m| m.0).find(|i| {
        let open = html[..*i].rfind('<').unwrap_or(0);
        html[open..*i].starts_with("<div") && !html[open..*i].contains('>')
    })?;
    let start = at + html[at..].find('>')? + 1;
    let body = &html[start..];
    let (mut depth, mut i) = (1usize, 0usize);
    while let Some(j) = body[i..].find('<') {
        let t = &body[i + j..];
        if t.starts_with("</div") {
            depth -= 1;
            if depth == 0 {
                return Some(&body[..i + j]);
            }
        } else if t.starts_with("<div") {
            depth += 1;
        }
        i += j + 1;
    }
    None
}

/// Filas «nombre | valor» de la ficha que se enseñan, con su nombre aquí.
const FACTS: &[(&str, &str)] = &[
    ("Status", tk!("Estado")),
    ("Genre", tk!("Género")),
    ("Made with", tk!("Hecho con")),
    ("Average session", tk!("Partida media")),
    ("Languages", tk!("Idiomas")),
    ("License", tk!("Licencia")),
];

/// La portada en grande: la que la página da para compartirla.
fn big_cover(html: &str) -> Option<String> {
    let tag = html.split("<meta ").skip(1).map(|t| t.split('>').next().unwrap_or("")).find(|t| t.contains("og:image\""))?;
    image(&attr(tag, "content")?)
}

/// Lo básico de la ficha, sacado de la página si data.json ya no está.
fn parse_basic(html: &str, url: &str) -> Option<Page> {
    let m = &config::get().marks;
    let id = html.split_once(m.id.as_str())?.1.split('"').next()?.parse().ok().filter(|i: &i64| *i > 0)?;
    let title = after(html, "<title")?;
    let shots = html.split(m.shot.as_str()).skip(1).filter_map(|t| image(&attr(t, "src")?)).take(30).map(|u| (u.clone(), u)).collect();
    let mut tags: Vec<String> = html.split("/games/tag-").skip(1).filter_map(|t| t.split('"').next()).filter(|t| slug(t)).map(String::from).collect();
    tags.dedup();
    tags.truncate(30);
    Some(Page {
        id,
        buy: format!("{url}{}", config::get().purchase),
        url: url.into(),
        title: title.rsplit_once(" by ").map_or(title.clone(), |t| t.0.to_string()),
        author: title.rsplit_once(" by ").map_or_else(|| author_of(url), |t| t.1.to_string()),
        author_url: url.rfind('/').map(|i| url[..i].to_string()),
        cover: big_cover(html),
        price: html.split_once("\"price\":\"").and_then(|t| paid(t.1.split('"').next()?)).map(|p| format!("${p}")),
        shots,
        tags,
        ..Default::default()
    })
}

fn parse_page(html: &str, p: &mut Page) {
    let m = &config::get().marks;
    if let Some(d) = inner(html, &m.description) {
        p.description = readme::blocks(d, "itch.io");
        for b in &mut p.description {
            let cells = b.rows.iter_mut().flatten().flatten();
            for s in b.spans.iter_mut().chain(cells) {
                // El intérprete es el de los README: lo relativo lo completa
                // con GitHub y separa descargas. Aquí todo enlace es una web.
                s.link = s.link.take().filter(|l| !l.url.starts_with("https://github.com/itch.io/")).map(|l| readme::Link { kind: "web", id: None, ..l });
            }
        }
    }
    p.cover_full = big_cover(html);
    p.web = html.contains(m.web.as_str());
    // Los de comprar y, en otra lista más abajo, los de la demo.
    let split = html.find(m.demo.as_str()).filter(|_| !m.demo.is_empty()).unwrap_or(html.len());
    for (part, demo) in [(&html[..split], false), (&html[split..], true)] {
        let Some(u) = inner(part, &m.files) else { continue };
        for row in u.split(m.file.as_str()).skip(1) {
            let name = row.split("title=\"").nth(1).and_then(|r| r.split('"').next()).map(readme::unescape).map(|s| clean(&s)).unwrap_or_default();
            let size = row.split(m.file_size.as_str()).nth(1).and_then(|r| r.split_once('>')).map(|r| plain(r.1.split("</span></span>").next().unwrap_or("").split("</span>").next().unwrap_or(""))).unwrap_or_default();
            if !name.is_empty() {
                p.files.push(File { name, size, linux: row.contains(m.linux.as_str()), demo });
            }
        }
    }
    p.rating = rating(html);
    p.adult |= html.contains(m.adult.as_str());
    let info = html.find(m.info.as_str()).map_or("", |i| &html[i..]);
    for row in info.split("<tr>").skip(1).take(30) {
        let mut cells = row.split("</tr>").next().unwrap_or("").split("<td>").skip(1).map(plain);
        if let (Some(k), Some(v)) = (cells.next(), cells.next()) {
            if let Some((_, l)) = FACTS.iter().find(|f| f.0 == k).filter(|_| !v.is_empty() && v.len() < 200) {
                p.facts.push((l, v));
            }
        }
    }
    // Las capturas en grande, si la página las enlaza.
    for a in html.split(m.shot.as_str()).skip(1).take(60).filter_map(|r| r.split("src=\"").nth(1)?.split('"').next()) {
        let a = readme::unescape(a);
        let big = html.find(&format!("src=\"{a}\"")).and_then(|i| html[..i].rfind("href=\"").and_then(|j| html[j + 6..].split('"').next())).and_then(image);
        if let (Some(s), Some(b)) = (p.shots.iter_mut().find(|s| s.0 == a), big) {
            s.1 = b;
        }
    }
}

/// Dirección de la página de un juego, sin parámetros.
fn page_url(url: &str) -> Option<String> {
    let u = url.split(['?', '#']).next()?.trim_end_matches('/');
    is_page(u).then(|| u.to_string())
}

pub fn page(url: &str) -> Result<Page, Problem> {
    let url = page_url(url).ok_or_else(|| Problem::format(url))?;
    let (data, html) = std::thread::scope(|s| {
        let html = s.spawn(|| fetch(&url, LIST_TTL, |t| (t.contains("<html") && t.contains("</html>")).then(|| t.to_string())));
        (fetch(&format!("{url}/data.json"), LIST_TTL, |t| parse_data(t, &url)), html.join())
    });
    // Sin data.json, lo básico también está en la página.
    let changed = match &data {
        Ok((_, stale)) => stale.as_ref().is_some_and(gone),
        Err(e) => gone(e),
    };
    let other = match &html {
        Ok(Ok((t, None))) if changed => parse_basic(t, &url).map(|p| (p, None)),
        _ => None,
    };
    let (mut p, stale) = other.map_or(data, Ok)?;
    p.stale = stale;
    p.adult |= is_adult(&p.tags);
    match html {
        Ok(Ok((t, _))) => {
            parse_page(&t, &mut p);
            learn(std::iter::once((p.url.clone(), Facts { rating: p.rating, adult: p.adult, at: now() })));
        }
        _ => p.partial = true,
    }
    p.partial |= p.description.is_empty() && p.files.is_empty();
    Ok(p)
}

/// Lo justo para la lista de deseados: si sigue estando y su precio.
pub fn brief(url: &str) -> Result<Option<String>, Problem> {
    let url = page_url(url).ok_or_else(|| Problem::format(url))?;
    match get(&format!("{url}/data.json")) {
        Ok(t) => {
            let p = parse_data(&t, &url).ok_or_else(|| Problem::format(&url))?;
            // De paso, si es para adultos: su icono sale en la lista.
            if is_adult(&p.tags) {
                learn(std::iter::once((url, Facts { adult: true, ..Default::default() })));
            }
            Ok(p.price)
        }
        // Sin data.json puede ser que lo hayan quitado de todos: decide la página.
        Err(e) if e.kind == Kind::Game => {
            let t = get(&url)?;
            parse_basic(&t, &url).map(|p| p.price).ok_or_else(|| Problem::format(url))
        }
        Err(e) => Err(e),
    }
}

/// Todas las imágenes de una ficha, para dejarlas pasar por media://.
pub fn images(p: &Page) -> impl Iterator<Item = String> + '_ {
    p.cover.iter().chain(&p.cover_full).cloned().chain(p.shots.iter().flat_map(|s| [s.0.clone(), s.1.clone()])).chain(readme::images(&p.description))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RSS: &str = include_str!("../pruebas/muestras/lista.xml");
    const DATA: &str = include_str!("../pruebas/muestras/data.json");
    const PAGE: &str = include_str!("../pruebas/muestras/pagina.html");

    #[test]
    fn lista() {
        let v = parse_rss(RSS).unwrap();
        assert_eq!(v.len(), 3);
        assert!(v.iter().all(|i| i.url.starts_with("https://") && i.platforms.iter().any(|p| p == "linux") && i.cover.is_some()), "{v:?}");
        assert_eq!((v[0].title.as_str(), v[0].author.as_str(), &v[0].price), ("Juego & Prueba", "autora", &None));
        assert_eq!(v[1].price.as_deref(), Some("$4.99"));
        assert_eq!(v[2].title, "Sin título limpio", "si falta plainTitle, sale del otro");
        assert!(!v[0].text.contains('<'));
    }

    #[test]
    fn precios() {
        for (t, n) in [("$4.99", 4.99), ("€4,99", 4.99), ("$1,299.00", 1299.0), ("¥1200", 1200.0), ("1.299,50 €", 1299.5), ("$5", 5.0), ("", 0.0), ("Free", 0.0), ("$0.00", 0.0)] {
            assert_eq!(amount(t), n, "{t}");
        }
        let item = |x: &str| parse_rss(&format!("<rss><item><plainTitle>a</plainTitle><link>https://a.itch.io/b</link>{x}</item></rss>")).unwrap().remove(0);
        let i = item("<price>$5.00</price><currency>USD</currency><fullPrice>$10.00</fullPrice><discountpercent>50</discountpercent>");
        assert_eq!((i.price.as_deref(), i.amount, i.full.as_deref(), i.off), (Some("$5.00"), 5.0, Some("$10.00"), 50));
        let i = item("<price>$30.00</price><currency>CAD</currency>");
        assert_eq!((i.price.as_deref(), i.amount, i.currency.as_str(), i.full, i.off), (Some("$30.00 CAD"), 30.0, "CAD", None, 0));
        let i = item("<price>$0.00</price><currency>USD</currency><discountpercent>100</discountpercent>");
        assert_eq!((i.price, i.off), (None, 0), "gratis");
    }

    #[test]
    fn varias_plataformas() {
        let l = |urls: &[&str], more| Ok(List { items: urls.iter().map(|u| Item { url: u.to_string(), ..Default::default() }).collect(), more, stale: None });
        let r = mix(vec![l(&["a", "b", "c"], false), l(&["b", "d"], true)]).unwrap();
        assert_eq!(r.items.iter().map(|i| i.url.as_str()).collect::<Vec<_>>(), ["a", "b", "d", "c"]);
        assert!(r.more && r.stale.is_none());
        let r = mix(vec![Err(Problem::server(500)), l(&["a"], false)]).unwrap();
        assert!(r.items.len() == 1 && r.stale.is_some(), "si falla una, salen las otras y se dice");
        assert!(mix(vec![Err(Problem::server(500)), Err(Problem::server(500))]).is_err());
    }

    #[test]
    fn etiquetas() {
        let v = read_tags(TAGS).unwrap();
        assert!(v.len() > 800 && v.iter().any(|t| t.slug == "visual-novel" && t.name == "Visual Novel"), "{}", v.len());
        let html = r#"<select class="tag_selector"><option value="">Find tag</option><option value="/games/tag-2d">2D</option><option value="/game-assets/tag-16x16">16x16</option><option value="/games/genre-rpg">Role &amp; Playing</option></select>
            <div class="tag_cell"><a href="/games/genre-rpg" class="tag_title">RPG</a></div><div class="tag_cell"><a class="tag_title" data-x="1" href="/games/tag-2d">2D</a></div>"#;
        let v = order_tags(parse_all_tags(html), &parse_tag_page(html));
        assert_eq!(v.iter().map(|t| (t.slug.as_str(), t.name.as_str())).collect::<Vec<_>>(), [("rpg", "Role & Playing"), ("2d", "2D"), ("16x16", "16x16")]);
        assert!(parse_all_tags("<html></html>").is_empty() && read_tags("[]").is_none() && read_tags("{").is_none());
        for bad in crate::keep::broken(html) {
            order_tags(parse_all_tags(&bad), &parse_tag_page(&bad));
        }
    }

    /// Vuelve a hacer itch/etiquetas.json: LS_ETIQUETAS=carpeta con 1.html,
    /// 2.html… ya bajadas o, sin ella, de itch.io.
    #[test]
    #[ignore]
    fn etiquetas_nuevas() {
        let v = match std::env::var("LS_ETIQUETAS") {
            Ok(d) => {
                let pages: Vec<_> = (1..60).map_while(|n| std::fs::read_to_string(format!("{d}/{n}.html")).ok()).collect();
                order_tags(parse_all_tags(&pages[0]), &pages.iter().flat_map(|p| parse_tag_page(p)).collect::<Vec<_>>())
            }
            Err(_) => fetch_tags(Duration::from_millis(1500)).unwrap(),
        };
        assert!(v.len() > 700, "{}", v.len());
        let rows: Vec<_> = v.iter().map(|t| serde_json::to_string(&(&t.slug, &t.name)).unwrap()).collect();
        std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/../itch/etiquetas.json"), format!("[\n{}\n]\n", rows.join(",\n"))).unwrap();
        println!("{} etiquetas; las primeras: {:?}", v.len(), &v[..8]);
    }

    /// En los de pago, la demo va en otra lista; los que se juegan en su página
    /// no tienen archivos.
    #[test]
    fn de_pago() {
        let row = |n: &str| format!("<div class=\"upload\"><strong title=\"{n}\" class=\"name\">{n}</strong><span class=\"icon icon-tux\"></span></div>");
        let mut p = parse_data("{\"id\":1,\"title\":\"a\",\"price\":\"$5.00\",\"original_price\":\"$10.00\",\"sale\":{\"rate\":50}}", "https://a.itch.io/b").unwrap();
        assert_eq!((p.price.as_deref(), p.full.as_deref(), p.off, p.buy.as_str()), (Some("$5.00"), Some("$10.00"), 50, "https://a.itch.io/b/purchase"));
        parse_page(&format!("<div class=\"upload_list_widget\">{}</div><div class=\"uploads for_demo\"><div class=\"upload_list_widget\">{}</div></div>", row("todo.zip"), row("demo.zip")), &mut p);
        assert_eq!(p.files.iter().map(|f| (f.name.as_str(), f.demo)).collect::<Vec<_>>(), [("todo.zip", false), ("demo.zip", true)]);
        assert!(!p.web);
        parse_page("<div class=\"html_embed_widget x\"></div>", &mut p);
        assert!(p.web);
    }

    #[test]
    fn lista_que_ha_cambiado() {
        assert!(parse_rss("<html>Hola</html>").is_none());
        assert!(parse_rss("<rss><channel><item><nombre>x</nombre></item></channel></rss>").is_none(), "hay juegos y no se entiende ninguno");
        assert_eq!(parse_rss("<rss><channel></channel></rss>"), Some(vec![]), "una lista vacía es una lista");
        // Un juego raro no se lleva por delante a los demás.
        let v = parse_rss("<rss><item><plainTitle>a</plainTitle><link>javascript:x</link></item><item><plainTitle>b</plainTitle><link>https://a.itch.io/b</link></item></rss>").unwrap();
        assert_eq!(v.len(), 1);
    }

    /// Sin RSS ni data.json, de las páginas sale lo mismo.
    #[test]
    fn reserva() {
        const CELLS: &str = include_str!("../pruebas/muestras/lista.html");
        let v = parse_cells(CELLS).unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!((v[0].title.as_str(), v[0].author.as_str(), v[0].text.as_str(), &v[0].price), ("Juego & Prueba", "autora", "Una prueba.", &None));
        assert_eq!((v[1].url.as_str(), v[1].price.as_deref()), ("https://otro.itch.io/de-pago", Some("$4.99")));
        assert!(v[0].platforms.iter().any(|p| p == "linux") && v[0].cover.is_some());
        assert!(parse_cells("<html>otra cosa</html>").is_none());

        let p = parse_basic(PAGE, "https://autora.itch.io/juego").unwrap();
        let d = parse_data(DATA, "https://autora.itch.io/juego").unwrap();
        assert_eq!((p.id, &p.title, &p.author), (d.id, &d.title, &d.author));
        assert!(p.cover.is_some() && !p.shots.is_empty());
        assert!(parse_basic("<html></html>", "https://a.itch.io/b").is_none());
    }

    #[test]
    fn direcciones() {
        let c = config::get();
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let u = |f: Filter| wanted(c, &f).into_iter().map(|p| list_url(c, &f, p.map(|p| p.1.as_str()), 2)).collect::<Vec<_>>();
        assert_eq!(u(Filter::default()), ["https://itch.io/games.xml?page=2"]);
        let f = Filter { order: "top-rated".into(), price: "free".into(), tags: s(&["puzzle", "horror", "puzzle"]), platforms: s(&["linux"]), ..Default::default() };
        assert_eq!(u(f), ["https://itch.io/games/top-rated/free/platform-linux/tag-horror/tag-puzzle.xml?page=2"], "por orden y sin repetir");
        let f = Filter { order: "../x".into(), tags: s(&["?", "a/b"]), platforms: s(&["linux", "mac", "../x"]), tools: true, ..Default::default() };
        assert_eq!(u(f), ["https://itch.io/tools/platform-linux.xml?page=2", "https://itch.io/tools/platform-osx.xml?page=2"], "cualquiera de ellas, una lista por cada una");
        assert_eq!(u(Filter { platforms: s(&["linux", "windows", "mac", "android", "web"]), ..Default::default() }).len(), 1, "todas es sin filtrar");
        for bad in ["https://itch.io.evil.com/x", "http://a.itch.io/x", "https://a.itch.io@evil.com/", "file:///etc/passwd", "https://evilitch.io/x"] {
            assert!(!is_page(bad), "{bad}");
        }
        assert_eq!(page_url("https://a.itch.io/b/?x=1#y").as_deref(), Some("https://a.itch.io/b"));
    }

    #[test]
    fn ficha() {
        let mut p = parse_data(DATA, "https://autora.itch.io/juego").unwrap();
        assert_eq!((p.id, p.title.as_str(), p.author.as_str(), &p.price), (4661327, "Juego & Prueba", "Autora", &None));
        assert_eq!(p.suggested.as_deref(), Some("$2.00"));
        parse_page(PAGE, &mut p);
        assert_eq!(p.description[0].t, "h");
        assert!(p.description.len() > 2);
        assert!(readme::spans(&p.description).filter_map(|s| s.link.as_ref()).all(|l| l.kind == "web" && !l.url.contains("github.com")));
        assert_eq!(p.files.iter().map(|f| (f.name.as_str(), f.size.as_str(), f.linux)).collect::<Vec<_>>(), [("juego-linux.zip", "891 MB", true), ("juego-win.zip", "900 MB", false)]);
        assert_eq!(p.rating, Some((4.9, 41)));
        assert!(p.facts.iter().any(|f| f.0 == "Estado" && f.1 == "In development"), "{:?}", p.facts);
        assert!(p.shots[0].1.contains("/original/"), "{:?}", p.shots);
        assert!(p.cover_full.is_some());
    }

    /// La nota y el aviso están en los primeros KB; en «Mejor valorados», en cada
    /// tarjeta.
    #[test]
    fn notas() {
        assert_eq!(rating(PAGE), Some((4.9, 41)));
        assert_eq!(rating("<script type=\"application/ld+json\">{\"aggregateRating\":{\"ratingValue\":\"9\",\"ratingCount\":3}}</script>"), None);
        let cell = r#"has_cover"><div class="game_rating" tabindex="0" data-tooltip="4.88 average rating from 12,181 total ratings"><span></span></div>"#;
        assert_eq!(cell_rating(cell, "class=\"game_rating\""), Some((4.88, 12181)));
        for bad in crate::keep::broken(cell) {
            assert!(cell_rating(&bad, "class=\"game_rating\"").is_none_or(|r| (0.0..=5.0).contains(&r.0)));
        }
        assert_eq!(cell_rating("class=\"game_rating\" data-tooltip=\"mucho\"", "class=\"game_rating\""), None);
        assert!(is_adult(&["rpg".into(), "adult".into()]) && !is_adult(&["rpg".into()]) && !is_adult(&[]));
    }

    #[test]
    fn la_clave_no_sale_de_itch() {
        let c = config::get();
        assert!(is_page(&format!("{}/", c.api)), "{}", c.api);
        assert_eq!(encode("juego de ñ&x=1"), "juego%20de%20%C3%B1%26x%3D1");
        assert!(ask("https://api.itch.io.evil.com/search/games", Some("x")).is_err());
    }

    #[test]
    fn ficha_que_ha_cambiado() {
        assert!(parse_data("{\"sorpresa\":true}", "https://a.itch.io/b").is_none());
        assert!(parse_data("<html>", "https://a.itch.io/b").is_none());
        let mut p = parse_data(DATA, "https://a.itch.io/b").unwrap();
        for html in ["", "<html></html>", "<div class=\"formatted_description\"><p>sin cerrar", "<div class=\"game_info_panel_widget\"><tr><td>"] {
            parse_page(html, &mut p);
        }
        assert!(p.description.is_empty());
    }

    /// Contra itch.io de verdad: LS_RED=1 cargo test itch -- --ignored
    #[test]
    #[ignore]
    fn itch_real() {
        let l = list(&Filter { platforms: vec!["linux".into()], ..Default::default() }, 1).unwrap();
        assert!(l.items.len() > 20 && l.stale.is_none());
        let p = page(&l.items[0].url).unwrap();
        println!("{} de {}: {} archivos, {} capturas, {} bloques, {:?} {:?}", p.title, p.author, p.files.len(), p.shots.len(), p.description.len(), p.rating, p.facts);
        assert!(!p.partial && p.files.iter().any(|f| f.linux));
        // Las lecturas de reserva dan lo mismo.
        let cells = parse_cells(&get(&list_url(config::get(), &Filter { platforms: vec!["linux".into()], ..Default::default() }, Some("platform-linux"), 1).replacen(".xml?", "?", 1)).unwrap()).unwrap();
        let same = cells.iter().filter(|c| l.items.iter().any(|i| i.url == c.url && i.title == c.title)).count();
        println!("reserva: {same} de {} iguales; con precio {} y {}", l.items.len(), cells.iter().filter(|c| c.price.is_some()).count(), l.items.iter().filter(|c| c.price.is_some()).count());
        assert!(same > 25, "{same}");
        let b = parse_basic(&get(&p.url).unwrap(), &p.url).unwrap();
        println!("{b:?}");
        assert_eq!((b.id, b.title, b.shots.len()), (p.id, p.title, p.shots.len()));
    }

    #[test]
    fn respuestas_rotas() {
        const CELLS: &str = include_str!("../pruebas/muestras/lista.html");
        let t = std::time::Instant::now();
        let url = "https://autora.itch.io/juego";
        for bad in crate::keep::broken(RSS).iter().chain(&crate::keep::broken(CELLS)).chain(&crate::keep::broken(DATA)).chain(&crate::keep::broken(PAGE)) {
            for v in [parse_rss(bad), parse_cells(bad)].into_iter().flatten().flatten() {
                assert!(!v.title.is_empty() && is_page(&v.url), "{v:?}");
            }
            let mut p = parse_data(bad, url).or_else(|| parse_basic(bad, url)).unwrap_or_default();
            parse_page(bad, &mut p);
        }
        // Una lista cortada no vale: pisaría la última buena con media.
        assert!(parse_rss(&RSS[..RSS.len() * 3 / 4]).is_none() && parse_cells(&CELLS[..CELLS.len() * 3 / 4]).is_none());
        assert!(t.elapsed() < Duration::from_secs(60), "{:?}", t.elapsed());
    }
}
