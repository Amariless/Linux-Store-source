//! Catálogo de proyectos que traen algo instalable, reunido de antemano por
//! `scripts/github-catalog.py` y compilado dentro de la app. Sin cuenta,
//! GitHub solo deja 60 consultas por hora: no llega para saber de cientos de
//! proyectos qué publican, si lo firman o qué icono usan. Da la portada, las
//! categorías y los filtros sin red; la ficha de cada proyecto sí pregunta a
//! GitHub, así que ahí los datos son los de ahora.

use super::assets::{Host, Kind};
use super::Repo;
use crate::distro::Family;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Entry {
    /// «dueño/nombre».
    r: String,
    d: String,
    s: u64,
    f: u64,
    /// Descargas de lo instalable de su última versión.
    dl: u64,
    /// Creado, último cambio y última versión.
    c: String,
    p: String,
    v: String,
    /// Lenguajes y su porcentaje.
    pub l: Vec<(String, f64)>,
    t: Vec<String>,
    /// Formatos para x86_64 y para ARM de 64 bits.
    x: Vec<String>,
    a: Vec<String>,
    /// Publica firmas junto a los archivos; GitHub guarda un certificado.
    pub sg: bool,
    pub ct: bool,
    cat: Option<String>,
    pub fh: Option<String>,
    i: Option<String>,
    av: Option<String>,
    li: Option<String>,
    fk: bool,
    /// Archivado por su autor.
    ar: bool,
    /// Icono en la web de AppImageHub.
    hi: Option<String>,
    /// Está en AppImageHub, y solo por eso está en el catálogo.
    #[serde(skip)]
    hub: bool,
    #[serde(skip)]
    only_hub: bool,
}

#[derive(Deserialize)]
struct Head {
    date: String,
    colors: HashMap<String, String>,
    /// Los de AppImageHub que ya estaban en el otro archivo.
    #[serde(default)]
    known: HashSet<String>,
}

/// Un archivo de datos: la cabecera y un proyecto por línea.
fn read(text: &str) -> (Head, Vec<Entry>) {
    let mut lines = text.lines();
    let head = lines.next().and_then(|l| serde_json::from_str(l).ok()).unwrap_or(Head { date: String::new(), colors: HashMap::new(), known: HashSet::new() });
    (head, lines.filter_map(|l| serde_json::from_str(l).ok()).filter(|e: &Entry| super::parse_repo(&e.r).as_deref() == Some(&e.r)).collect())
}

/// Dos años sin cambios ni versiones: nadie lo está cuidando.
pub fn old(last: &str, today: i64) -> bool {
    super::day(last).is_some_and(|d| today - d > 730)
}

struct Catalog {
    head: Head,
    list: Vec<Entry>,
    by_name: HashMap<String, usize>,
}

fn catalog() -> &'static Catalog {
    static C: OnceLock<Catalog> = OnceLock::new();
    C.get_or_init(|| {
        let (mut head, mut list) = read(include_str!("../../data/github.jsonl"));
        let (hub, extra) = read(include_str!("../../data/appimagehub.jsonl"));
        for e in list.iter_mut() {
            e.hub = hub.known.contains(&e.r.to_ascii_lowercase());
        }
        list.extend(extra.into_iter().map(|e| Entry { hub: true, only_hub: true, ..e }));
        for (k, v) in hub.colors {
            head.colors.entry(k).or_insert(v);
        }
        list.shrink_to_fit();
        let by_name = list.iter().enumerate().map(|(i, e)| (e.r.to_ascii_lowercase(), i)).collect();
        Catalog { head, list, by_name }
    })
}

pub fn find(repo: &str) -> Option<&'static Entry> {
    let c = catalog();
    c.by_name.get(&repo.to_ascii_lowercase()).map(|i| &c.list[*i])
}

/// Colores con los que GitHub pinta cada lenguaje.
pub fn colors() -> &'static HashMap<String, String> {
    &catalog().head.colors
}

impl Entry {
    /// Formatos que se pueden instalar en este equipo.
    fn kinds(&self, host: Host) -> Vec<Kind> {
        let list = match host.arch {
            "x86_64" => &self.x,
            "aarch64" => &self.a,
            _ => return vec![],
        };
        list.iter()
            .filter_map(|k| match k.as_str() {
                "appimage" => Some(Kind::AppImage),
                "deb" if host.family == Family::Debian => Some(Kind::Deb),
                "rpm" if matches!(host.family, Family::Fedora | Family::Suse) => Some(Kind::Rpm),
                "pacman" if host.family == Family::Arch => Some(Kind::Pacman),
                "bundle" if host.flatpak => Some(Kind::Bundle),
                _ => None,
            })
            .collect()
    }

    /// El de la app: el de Flathub o el que tiene en el propio proyecto.
    pub fn icon(&self) -> Option<String> {
        let flathub = self.fh.as_ref().filter(|id| crate::exec::valid_flatpak_id(id)).map(|id| format!("https://dl.flathub.org/repo/appstream/x86_64/icons/128x128/{id}.png"));
        let hub = || self.hi.as_ref().map(|p| format!("https://appimage.github.io/database/{}", p.split('/').map(super::encode).collect::<Vec<_>>().join("/")));
        flathub.or_else(|| self.i.clone().filter(|u| crate::http::host_allowed(u, &["raw.githubusercontent.com"]))).or_else(hub)
    }

    fn abandoned(&self, today: i64) -> bool {
        self.ar || old(self.p.as_str().max(&self.v), today)
    }

    fn repo(&self, host: Host, today: i64) -> Repo {
        let (owner, name) = self.r.split_once('/').unwrap_or_default();
        let mut r = Repo {
            full_name: self.r.clone(),
            name: name.into(),
            owner: owner.into(),
            description: self.d.clone(),
            avatar: self.av.clone().map(|u| format!("{u}?s=160")),
            stars: self.s,
            forks: self.f,
            license: self.li.clone(),
            language: self.l.first().map(|l| l.0.clone()),
            created: self.c.clone(),
            pushed: self.p.clone(),
            fork: self.fk,
            archived: self.ar,
            topics: self.t.clone(),
            url: format!("https://github.com/{}", self.r),
            ..Default::default()
        };
        self.enrich(&mut r, host, today);
        r
    }

    /// Lo que la API no dice de una lista de proyectos.
    pub fn enrich(&self, r: &mut Repo, host: Host, today: i64) {
        r.icon = self.icon();
        r.downloads = Some(self.dl).filter(|n| *n > 0);
        r.languages = self.l.clone();
        r.kinds = self.kinds(host);
        r.released = Some(self.v.clone()).filter(|v| !v.is_empty());
        r.signed = self.sg || self.ct;
        r.attested = self.ct;
        r.hub = self.hub;
        r.abandoned = self.abandoned(today);
        r.flathub = self.fh.clone();
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Filter {
    pub category: Option<String>,
    pub language: Option<String>,
    pub signed: bool,
    pub unsigned: bool,
    /// Solo lo que está en AppImageHub.
    pub hub: bool,
    /// active | abandoned, o vacío (todo).
    pub state: String,
    /// downloads | stars | rising | updated | new
    pub order: String,
    pub offset: usize,
    pub limit: usize,
}

#[derive(Serialize)]
pub struct Page {
    pub repos: Vec<Repo>,
    pub total: usize,
    /// Cuántos hay con y sin mantenimiento, con los demás filtros.
    pub active: usize,
    pub abandoned: usize,
    /// Lenguajes de lo que hay con los demás filtros, del más usado al menos.
    pub languages: Vec<(String, usize)>,
    /// De cuándo son los datos.
    pub date: String,
}

pub fn browse(f: &Filter, host: Host, today: i64) -> Page {
    let mut v: Vec<&Entry> = catalog()
        .list
        .iter()
        .filter(|e| if f.hub { e.hub && e.kinds(host).contains(&Kind::AppImage) } else { !e.only_hub })
        .filter(|e| !e.fk && !e.kinds(host).is_empty() && (!f.signed || e.sg || e.ct) && (!f.unsigned || !(e.sg || e.ct)) && f.category.as_ref().is_none_or(|c| e.cat.as_ref() == Some(c)))
        .collect();
    if f.order == "rising" {
        // Nacidos hace menos de año y medio: GitHub no publica sus tendencias.
        v.retain(|e| super::day(&e.c).is_some_and(|d| today - d < 550));
    }
    let abandoned = v.iter().filter(|e| e.abandoned(today)).count();
    let active = v.len() - abandoned;
    match f.state.as_str() {
        "active" => v.retain(|e| !e.abandoned(today)),
        "abandoned" => v.retain(|e| e.abandoned(today)),
        _ => {}
    }
    let mut count: HashMap<&str, usize> = HashMap::new();
    for l in v.iter().filter_map(|e| e.l.first()) {
        *count.entry(&l.0).or_default() += 1;
    }
    let mut languages: Vec<(String, usize)> = count.into_iter().map(|(l, n)| (l.to_string(), n)).collect();
    languages.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    if let Some(l) = &f.language {
        v.retain(|e| e.l.first().is_some_and(|x| x.0 == *l));
    }
    // La lista ya viene por estrellas: con empate, primero el más conocido.
    match f.order.as_str() {
        "downloads" => v.sort_by_key(|e| std::cmp::Reverse(e.dl)),
        "updated" => v.sort_by_key(|e| std::cmp::Reverse(&e.v)),
        "new" => v.sort_by_key(|e| std::cmp::Reverse(&e.c)),
        _ => v.sort_by_key(|e| std::cmp::Reverse(e.s)),
    }
    Page { total: v.len(), active, abandoned, repos: v.into_iter().skip(f.offset).take(f.limit.clamp(1, 100)).map(|e| e.repo(host, today)).collect(), languages, date: catalog().head.date.clone() }
}

/// Los que se llaman así: salen antes que lo que conteste GitHub.
/// `hub`: también los que solo están en AppImageHub.
pub fn named(query: &str, host: Host, hub: bool, today: i64) -> Vec<Repo> {
    let squash = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    let q = squash(query);
    if q.len() < 3 {
        return vec![];
    }
    let mut v: Vec<(bool, &Entry)> = catalog()
        .list
        .iter()
        .filter(|e| (hub || !e.only_hub) && !e.kinds(host).is_empty())
        .filter_map(|e| {
            let n = squash(e.r.split('/').nth(1).unwrap_or(""));
            n.contains(&q).then_some((n != q, e))
        })
        .collect();
    v.sort_by_key(|x| x.0);
    v.into_iter().take(6).map(|x| x.1.repo(host, today)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ARCH: Host = Host { family: Family::Arch, arch: "x86_64", flatpak: false };

    #[test]
    fn catalogo_valido() {
        let c = catalog();
        let lines = |t: &str| t.lines().count() - 1;
        assert_eq!(lines(include_str!("../../data/github.jsonl")) + lines(include_str!("../../data/appimagehub.jsonl")), c.list.len(), "todas las líneas se entienden");
        assert!(c.list.iter().filter(|e| e.hub).count() > 500);
        assert!(c.list.len() > 300 && c.head.date.len() == 10, "{}", c.list.len());
        for e in &c.list {
            assert!(!(e.x.is_empty() && e.a.is_empty()), "{}", e.r);
            assert!(e.av.as_ref().is_none_or(|u| crate::http::host_allowed(u, &["avatars.githubusercontent.com"])), "{}", e.r);
            assert!(e.i.is_none() || e.icon().is_some(), "{}", e.r);
        }
        let cats: std::collections::HashSet<_> = c.list.iter().filter_map(|e| e.cat.as_deref()).collect();
        assert!(cats.iter().all(|c| ["AudioVideo", "Development", "Education", "Game", "Graphics", "Network", "Office", "Science", "System", "Utility"].contains(c)), "{cats:?}");
    }

    #[test]
    fn filtros() {
        let f = |f: Filter| browse(&Filter { limit: 100, ..f }, ARCH, 20_800);
        let all = f(Filter::default());
        assert!(all.repos.len() == 100 && all.repos.windows(2).all(|w| w[0].stars >= w[1].stars));
        assert!(all.repos.iter().all(|r| !r.kinds.is_empty() && !r.kinds.contains(&Kind::Deb) && !r.kinds.contains(&Kind::Bundle)), "solo lo que vale aquí");
        let next = browse(&Filter { offset: 100, limit: 10, ..Default::default() }, ARCH, 0);
        assert!(next.repos[0].stars <= all.repos[99].stars && next.total == all.total);
        let rust = f(Filter { language: Some("Rust".into()), ..Default::default() });
        assert!(rust.total < all.total && rust.repos.iter().all(|r| r.language.as_deref() == Some("Rust")));
        assert_eq!(rust.languages, all.languages, "elegir uno no esconde los demás");
        assert_eq!(all.languages.iter().find(|l| l.0 == "Rust").map(|l| l.1), Some(rust.total));
        assert!(f(Filter { signed: true, ..Default::default() }).repos.iter().all(|r| r.signed));
        let hub = f(Filter { hub: true, ..Default::default() });
        assert!(hub.repos.iter().all(|r| r.hub && r.kinds.contains(&Kind::AppImage)) && all.repos.len() == 100);
        assert!(hub.active > 0 && hub.abandoned > 0 && hub.active + hub.abandoned == hub.total);
        let gone = f(Filter { hub: true, state: "abandoned".into(), unsigned: true, ..Default::default() });
        assert!(gone.repos.iter().all(|r| r.abandoned && !r.signed) && gone.total <= hub.abandoned);
        assert_eq!(f(Filter { hub: true, state: "active".into(), ..Default::default() }).total, hub.active);
        assert!(old("2024-01-01", 20_807) && !old("2025-06-01", 20_807) && !old("", 20_807));
        let other = Host { arch: "riscv64", ..ARCH };
        assert_eq!(browse(&Filter { limit: 9, ..Default::default() }, other, 0).total, 0);
    }

    /// AppImageHub no se consulta: su lista va dentro de la app. Aun así, una
    /// línea estropeada no se lleva a las demás.
    #[test]
    fn lista_rota() {
        let good = include_str!("../../data/appimagehub.jsonl");
        let some: String = good.lines().take(4).map(|l| format!("{}\n", l.chars().take(20_000).collect::<String>())).collect();
        for bad in crate::keep::broken(good.lines().nth(1).unwrap()) {
            let (_, v) = read(&format!("{}\n{bad}\n{}\n", some.lines().next().unwrap(), good.lines().nth(2).unwrap()));
            assert!(!v.is_empty(), "{bad}");
        }
        assert!(read("").1.is_empty());
    }
}
