//! Seguimiento de las tareas: qué escribe cada gestor (sin terminal y en
//! inglés, por LC_ALL=C) y qué significa. Los formatos de las pruebas son
//! salidas reales, en `tests/salidas/`.

use super::{doing, find_fraction, find_percent, pacman::parse_size, parse_si_size, Progress, Tracker};
use crate::meter::{Live, Meter, Net, Stage};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;

/// Tamaños de descarga por nombre de paquete.
pub type Sizes<'a> = Box<dyn Fn(&[String]) -> HashMap<String, u64> + 'a>;

/// Cuánto ocupa el paso `i` cuando el primero solo actualiza las listas.
fn lists_first(i: usize, n: usize) -> (f32, f32) {
    match (i, n) {
        (0, 2) => (0.0, 0.06),
        (1, 2) => (0.06, 1.0),
        _ => (i as f32 / n as f32, (i + 1) as f32 / n as f32),
    }
}

// ---------------------------------------------------------------- APT

/// APT con `APT::Status-Fd=1`: «dlstatus:n:porcentaje:texto» (en bytes) y
/// «pmstatus:paquete:porcentaje:texto» (en pasos iguales: no se usa salvo que
/// falte el plan).
pub struct AptTracker<'a> {
    meter: Meter,
    sizes: Sizes<'a>,
    names: Vec<String>,
    listing: bool,
    /// Solo se actualizan las listas (`apt-get update`).
    lists: bool,
}

impl<'a> AptTracker<'a> {
    pub fn new(sizes: Sizes<'a>) -> Self {
        AptTracker { meter: Meter::default(), sizes, names: vec![], listing: false, lists: false }
    }

    fn plan(&mut self, download: u64) {
        // Al reinstalar, APT no dice qué paquetes son: cuenta como uno.
        if self.names.is_empty() {
            self.meter.plan([(String::new(), download)], download);
            return;
        }
        let sizes = (self.sizes)(&self.names);
        self.meter.plan(self.names.drain(..).map(|n| (n.clone(), sizes.get(&n).copied().unwrap_or(0))), download);
    }
}

impl Tracker for AptTracker<'_> {
    fn step(&mut self, i: usize, n: usize) -> (f32, f32) {
        self.lists = n > 1 && i == 0;
        lists_first(i, n)
    }

    fn line(&mut self, line: &str) -> Progress {
        if line.starts_with("The following ") {
            self.listing = line.contains("NEW packages will be installed") || line.contains("will be upgraded") || line.contains("DOWNGRADED");
            return (None, None);
        }
        if self.listing && line.starts_with("  ") {
            self.names.extend(line.split_whitespace().map(|n| n.trim_end_matches('*').split(':').next().unwrap_or(n).to_string()));
            return (None, None);
        }
        // Las líneas de estado se cuelan en medio de la lista.
        let status = line.starts_with("dlstatus:") || line.starts_with("pmstatus:");
        self.listing &= status;
        if let Some(v) = line.strip_prefix("Need to get ") {
            let first = v.split(" of archives").next().unwrap_or(v).split('/').next().unwrap_or(v);
            self.plan(parse_si_size(first).unwrap_or(0));
            return (None, None);
        }
        if !status {
            return (None, None);
        }
        // El nombre puede llevar la arquitectura («libc6:i386»).
        let parts: Vec<&str> = line.split(':').collect();
        let Some((at, pct)) = parts.iter().enumerate().skip(2).find_map(|(i, p)| Some((i, p.parse::<f32>().ok()? / 100.0))) else { return (None, None) };
        let text = parts[at + 1..].join(":");
        if parts[0] == "dlstatus" {
            if self.lists {
                return (Some(pct), Some(tr!("Actualizando las listas de paquetes")));
            }
            if self.meter.total() == 0 {
                return (None, Some(tr!("Descargando paquetes")));
            }
            let got = self.meter.total() as f64 * pct as f64;
            self.meter.downloaded(got as u64, Instant::now());
            return (Some(self.meter.fraction()), Some(self.meter.download_label()));
        }
        // Sin nada que descargar, APT no escribe «Need to get».
        if !self.meter.planned() && !self.names.is_empty() {
            self.plan(0);
        }
        self.meter.single(pct);
        self.meter.installing(Instant::now());
        let pkg = parts[1];
        let (done, phase) = match text.split_whitespace().next().unwrap_or("") {
            "Unpacking" | "Preparing" if !text.contains("configure") => (0.0, doing(tk!("Instalando {pkg}"), pkg)),
            // Ya desempaquetado: es casi todo el trabajo.
            "Installing" => (0.7, doing(tk!("Instalando {pkg}"), pkg)),
            "Preparing" | "Configuring" => (0.75, doing(tk!("Configurando {pkg}"), pkg)),
            "Installed" => (1.0, doing(tk!("Configurando {pkg}"), pkg)),
            "Removing" | "Removed" | "Completely" => (0.0, doing(tk!("Desinstalando {pkg}"), pkg)),
            _ if text.contains("trigger") => (0.0, Some(tr!("Últimos ajustes del sistema"))),
            _ => (0.0, None),
        };
        if done > 0.0 {
            self.meter.item(pkg, done);
        }
        let p = if self.meter.planned() { self.meter.fraction() } else { pct };
        (Some(p), phase)
    }

    fn live(&mut self) -> Live {
        self.meter.live(Instant::now())
    }
}

// ------------------------------------------------------------- pacman

/// Paquete que pacman va a descargar (de la lista que imprime antes).
#[derive(Debug, Clone, PartialEq)]
pub struct Planned {
    pub name: String,
    pub version: String,
    /// Tamaño de descarga, si lo dice (con VerbosePkgLists). Sin tamaño = ya
    /// está en la caché o no se sabe.
    pub size: Option<u64>,
}

/// pacman sin terminal solo avisa cuando EMPIEZA cada descarga y cada
/// instalación, sin números. Lo descargado se mide en la red y en la caché, y
/// se acota con lo que dicen esos avisos.
pub struct PacmanTracker<'a> {
    meter: Meter,
    sizes: Sizes<'a>,
    cache_dirs: Vec<PathBuf>,
    /// Descargas a la vez (ParallelDownloads).
    parallel: usize,
    planned: Vec<Planned>,
    in_list: bool,
    verbose: bool,
    downloading: bool,
    /// Tamaños de las descargas que ya han empezado.
    started: Vec<u64>,
    net: Net,
    current: Option<String>,
}

impl<'a> PacmanTracker<'a> {
    pub fn new(cache_dirs: Vec<PathBuf>, parallel: usize, sizes: Sizes<'a>) -> Self {
        PacmanTracker {
            meter: Meter::default(),
            sizes,
            cache_dirs,
            parallel: parallel.max(1),
            planned: vec![],
            in_list: false,
            verbose: false,
            downloading: false,
            started: vec![],
            net: Net::default(),
            current: None,
        }
    }

    fn add_plain(&mut self, text: &str) {
        for tok in text.split_whitespace() {
            let mut it = tok.rsplitn(3, '-');
            if let (Some(rel), Some(ver), Some(name)) = (it.next(), it.next(), it.next()) {
                if crate::exec::valid_pacman_name(name) {
                    self.planned.push(Planned { name: name.into(), version: format!("{ver}-{rel}"), size: None });
                }
            }
        }
    }

    /// Fila de VerbosePkgLists: `repo/nombre  [versión vieja]  versión nueva  cambio neto  [descarga]`.
    fn add_row(&mut self, row: &str) {
        let toks: Vec<&str> = row.split_whitespace().collect();
        let Some(first) = toks.first() else { return };
        let name = first.rsplit('/').next().unwrap_or(first);
        if !crate::exec::valid_pacman_name(name) {
            return;
        }
        let (mut sizes, mut version, mut i) = (vec![], None, 1);
        while i < toks.len() {
            match toks.get(i + 1).and_then(|u| parse_size(&format!("{} {u}", toks[i]))) {
                Some(b) => {
                    sizes.push(b);
                    i += 2;
                }
                // Un cambio neto negativo también es una cantidad.
                None if toks[i].starts_with('-') => i += 2,
                None => {
                    version = Some(toks[i].to_string());
                    i += 1;
                }
            }
        }
        let Some(version) = version else { return };
        // La última columna es la descarga. Sin ella, ya está en la caché.
        let columns = row.matches("iB").count() + row.matches(" B").count();
        let size = (columns >= 2).then(|| sizes.last().copied()).flatten();
        self.planned.push(Planned { name: name.into(), version, size });
    }

    /// Fin de la lista: cuánto pesa cada uno.
    fn plan(&mut self) {
        let names: Vec<String> = self.planned.iter().map(|p| p.name.clone()).collect();
        let files = self.cached();
        let known = if self.planned.iter().any(|p| p.size.is_none()) { (self.sizes)(&names) } else { HashMap::new() };
        let mut total = 0;
        let items: Vec<(String, u64)> = self
            .planned
            .iter_mut()
            .map(|p| {
                let weight = p.size.or_else(|| known.get(&p.name).copied()).unwrap_or(0);
                let have = files.iter().any(|f| f.starts_with(&format!("{}-{}-", p.name, p.version)));
                if !self.verbose && !have {
                    p.size = known.get(&p.name).copied();
                }
                total += p.size.unwrap_or(0);
                (p.name.clone(), weight)
            })
            .collect();
        self.meter.plan(items, total);
    }

    fn cached(&self) -> Vec<String> {
        self.cache_dirs
            .iter()
            .filter_map(|d| std::fs::read_dir(d).ok())
            .flat_map(|rd| rd.flatten())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains(".pkg.tar") && !n.ends_with(".sig") && !n.ends_with(".part"))
            .collect()
    }

    /// Lo descargado: lo que ha entrado por la red, pero nunca menos de lo que
    /// tiene que haber terminado ni más de lo que ha empezado.
    fn measure(&mut self, net: u64) -> Progress {
        let files = self.cached();
        let cached: u64 = self
            .planned
            .iter()
            .filter(|p| files.iter().any(|f| f.starts_with(&format!("{}-{}-", p.name, p.version))))
            .filter_map(|p| p.size)
            .sum();
        let mut sorted = self.started.clone();
        sorted.sort_unstable();
        let most: u64 = sorted.iter().sum();
        let least: u64 = sorted[..sorted.len().saturating_sub(self.parallel)].iter().sum();
        self.meter.downloaded(net.clamp(least, most).max(cached), Instant::now());
        (Some(self.meter.fraction()), Some(self.meter.download_label()))
    }
}

impl Tracker for PacmanTracker<'_> {
    fn line(&mut self, line: &str) -> Progress {
        let t = line.trim();
        let l = t.to_ascii_lowercase();
        if l.starts_with("packages (") || l.starts_with("package (") {
            self.planned.clear();
            self.in_list = true;
            self.verbose = l.contains("version");
            if !self.verbose {
                self.add_plain(t.split_once(')').map(|x| x.1).unwrap_or(""));
            }
            return (None, None);
        }
        if self.in_list {
            if l.starts_with("total ") || l.starts_with("net ") || l.starts_with("::") {
                self.in_list = false;
                self.plan();
            } else {
                if self.verbose {
                    self.add_row(t);
                } else {
                    self.add_plain(t);
                }
                return (None, None);
            }
        }
        if l.starts_with(":: synchronizing") {
            return (Some(0.01), Some(tr!("Sincronizando bases de datos")));
        }
        if l.starts_with(":: retrieving packages") {
            self.downloading = true;
            self.net = Net::start();
            return self.measure(0);
        }
        if let Some(file) = l.strip_suffix(" downloading...") {
            if !self.downloading {
                // Durante -Sy se descargan las bases de datos de cada repo.
                return (Some(0.01), Some(tr!("Sincronizando bases de datos")));
            }
            let size = self.planned.iter().find(|p| file.starts_with(&format!("{}-{}-", p.name, p.version).to_ascii_lowercase())).and_then(|p| p.size);
            self.started.push(size.unwrap_or(0));
            return self.measure(self.net.since());
        }
        for (kw, label) in [("checking key", tk!("Comprobando claves")), ("checking package integrity", tk!("Verificando firmas e integridad")), ("loading package files", tk!("Preparando la transacción")), ("checking for file conflicts", tk!("Preparando la transacción"))] {
            if l.contains(kw) {
                self.downloading = false;
                self.meter.downloaded(u64::MAX, Instant::now());
                return (Some(self.meter.fraction()), Some(crate::i18n::tr(label)));
            }
        }
        for (kw, label) in [
            ("installing ", tk!("Instalando {pkg}")),
            ("upgrading ", tk!("Actualizando {pkg}")),
            ("reinstalling ", tk!("Reinstalando {pkg}")),
            ("removing ", tk!("Desinstalando {pkg}")),
            ("downgrading ", tk!("Cambiando versión de {pkg}")),
        ] {
            // «upgrading gimp...», o «(2/4) upgrading gimp» con barra.
            let rest = l.strip_prefix('(').and_then(|r| r.split_once(") ")).map_or(l.as_str(), |x| x.1);
            if let Some(pkg) = rest.strip_prefix(kw) {
                let pkg = pkg.trim_end_matches("...").trim();
                if pkg.contains(' ') {
                    break;
                }
                self.downloading = false;
                self.meter.installing(Instant::now());
                // Empieza este: el anterior ha terminado.
                if let Some(prev) = self.current.replace(pkg.to_string()) {
                    self.meter.item(&prev, 1.0);
                }
                // Al desinstalar no hay lista de tamaños: cuenta los paquetes.
                let p = if self.meter.planned() { Some(self.meter.fraction()) } else { find_fraction(&l).map(|(a, b)| a as f32 / b as f32 * 0.9) };
                return (p, doing(label, pkg));
            }
        }
        if l.contains("post-transaction hooks") {
            if self.meter.stage() == Stage::Install {
                self.meter.all_done();
            }
            return (Some(0.97), Some(tr!("Últimos ajustes del sistema")));
        }
        (None, None)
    }

    fn tick(&mut self) -> Progress {
        if self.downloading {
            self.measure(self.net.since())
        } else {
            (None, None)
        }
    }

    fn live(&mut self) -> Live {
        self.meter.live(Instant::now())
    }
}

// ---------------------------------------------------------------- DNF

/// dnf4 y dnf5. Escriben una línea al TERMINAR cada descarga; entre medias se
/// mira la red, sin pasar de los paquetes que caben a la vez.
#[derive(Default)]
pub struct DnfTracker {
    meter: Meter,
    rows: Vec<(String, u64)>,
    table: bool,
    /// La sección de la tabla es de paquetes que se instalan.
    wanted: bool,
    downloading: bool,
    running: bool,
    finished: u64,
    net: Net,
}

/// «12 MiB» (dnf5) o «12 M» (dnf4).
fn dnf_size(n: &str, unit: &str) -> Option<u64> {
    let long = match unit {
        "k" => "KiB",
        "M" => "MiB",
        "G" => "GiB",
        u => u,
    };
    parse_size(&format!("{n} {long}"))
}

impl DnfTracker {
    fn measure(&mut self, net: u64) -> Progress {
        let (total, items) = (self.meter.total(), self.rows.iter().map(|r| r.1).sum::<u64>().max(1));
        // dnf descarga tres a la vez; dnf5 da tamaños instalados: se escalan.
        let mut big: Vec<u64> = self.rows.iter().map(|r| r.1).collect();
        big.sort_unstable_by(|a, b| b.cmp(a));
        let room = (big.iter().take(3).sum::<u64>() as f64 * total as f64 / items as f64) as u64;
        self.meter.downloaded(net.clamp(self.finished, self.finished + room), Instant::now());
        (Some(self.meter.fraction()), Some(self.meter.download_label()))
    }

    /// Nombre de la lista al que corresponde «glibc-common-0:2.41-1» (dnf5 lo
    /// recorta para que quepa en la columna).
    fn named(&self, text: &str) -> Option<String> {
        self.rows
            .iter()
            .map(|r| r.0.as_str())
            .filter(|n| text.strip_prefix(n).is_some_and(|r| r.is_empty() || r.strip_prefix('-').is_some_and(|v| v.starts_with(|c: char| c.is_ascii_digit()))))
            .max_by_key(|n| n.len())
            .or_else(|| {
                let mut cut = self.rows.iter().map(|r| r.0.as_str()).filter(|n| n.starts_with(text));
                cut.next().filter(|_| cut.next().is_none())
            })
            .map(String::from)
    }
}

impl Tracker for DnfTracker {
    fn line(&mut self, line: &str) -> Progress {
        let l = line.trim();
        let toks: Vec<&str> = l.split_whitespace().collect();
        if l.starts_with("Package ") && l.contains("Arch") {
            self.table = true;
            return (None, None);
        }
        if self.table {
            if l.starts_with("Transaction Summary") {
                self.table = false;
            } else if l.ends_with(':') {
                self.wanted = ["Installing", "Upgrading", "Reinstalling", "Downgrading"].iter().any(|k| l.starts_with(k));
            } else if self.wanted && toks.len() >= 6 && toks[0] != "replacing" {
                if let Some(s) = dnf_size(toks[toks.len() - 2], toks[toks.len() - 1]) {
                    self.rows.push((toks[0].into(), s));
                }
            }
            return (None, None);
        }
        if l.starts_with("Updating and loading repositories") || l.contains("metadata") {
            return (Some(0.01), Some(tr!("Actualizando las listas de paquetes")));
        }
        if let Some(v) = l.split_once("Need to download ").map(|x| x.1).or_else(|| l.strip_prefix("Total download size: ")) {
            let mut it = v.trim_end_matches('.').split_whitespace();
            let total = it.next().zip(it.next()).and_then(|(n, u)| dnf_size(n, u)).unwrap_or(0);
            self.meter.plan(self.rows.clone(), total);
            self.net = Net::start();
            self.downloading = total > 0;
            return (None, None);
        }
        if l.starts_with("Running transaction") {
            self.downloading = false;
            self.running = true;
            self.meter.installing(Instant::now());
            return (Some(self.meter.fraction()), Some(tr!("Preparando la transacción")));
        }
        if l.contains("mporting") && l.contains("key") {
            return (None, Some(tr!("Importando clave GPG del repositorio")));
        }
        if self.downloading && l.contains('|') {
            // «[ 3/20] nombre 100% | velocidad | tamaño | tiempo» o, en dnf4,
            // «(3/20): archivo  velocidad | tamaño  tiempo».
            let col = l.split('|').nth(if l.starts_with('[') { 2 } else { 1 }).unwrap_or("");
            let mut it = col.split_whitespace();
            if let Some(s) = it.next().zip(it.next()).and_then(|(n, u)| dnf_size(n, u)).filter(|_| !l.contains(" Total ") && !l.starts_with("Total")) {
                self.finished += s;
            }
            return self.measure(self.net.since());
        }
        if self.running {
            for (kw, label) in [("Installing", tk!("Instalando {pkg}")), ("Upgrading", tk!("Actualizando {pkg}")), ("Reinstalling", tk!("Reinstalando {pkg}")), ("Downgrading", tk!("Cambiando versión de {pkg}"))] {
                if let Some(i) = toks.iter().position(|t| *t == kw) {
                    let file = toks[i + 1..].iter().find(|t| **t != ":").copied().unwrap_or("");
                    let name = self.named(file);
                    if let Some(n) = &name {
                        self.meter.item(n, 1.0);
                    }
                    return (Some(self.meter.fraction()), doing(label, name.as_deref().unwrap_or(file)));
                }
            }
            if ["Removing", "Erasing", "Cleanup", "Verifying"].iter().any(|k| toks.contains(k)) {
                let f = find_fraction(l).map(|(a, b)| a as f32 / b as f32);
                // Solo quitar: no hay nada que pesar.
                if !self.meter.planned() {
                    return (f, Some(tr!("Desinstalando")));
                }
                self.meter.all_done();
                return (Some(0.97), Some(tr!("Quitando las versiones anteriores")));
            }
        }
        (None, None)
    }

    fn tick(&mut self) -> Progress {
        if self.downloading {
            self.measure(self.net.since())
        } else {
            (None, None)
        }
    }

    fn live(&mut self) -> Live {
        self.meter.live(Instant::now())
    }
}

// ------------------------------------------------------------- zypper

/// zypper descarga todo primero («Retrieving…») y después instala
/// («( 1/12) Installing: gimp-3.0-1.x86_64 [..done]»). Solo dice el tamaño del
/// total: cada paquete cuenta igual.
#[derive(Default)]
pub struct ZypperTracker {
    meter: Meter,
    names: Vec<String>,
    /// La lista que se está leyendo es de paquetes que se instalan.
    listing: bool,
    downloading: bool,
    net: Net,
}

/// «python313-base-3.13.18-5.1.x86_64» → «python313-base».
fn rpm_name(nvra: &str) -> &str {
    nvra.rsplitn(3, '-').nth(2).unwrap_or(nvra)
}

impl Tracker for ZypperTracker {
    fn line(&mut self, line: &str) -> Progress {
        if line.starts_with("The following ") {
            self.listing = line.contains(" going to be ") && !line.contains("REMOVED");
            return (None, None);
        }
        if self.listing {
            if line.starts_with("  ") {
                self.names.extend(line.split_whitespace().map(String::from));
                return (None, None);
            }
            self.listing = line.trim().is_empty() && self.names.is_empty();
        }
        let l = line.trim();
        if l.starts_with("Retrieving repository") || l.starts_with("Building repository") {
            return (Some(0.01), Some(tr!("Actualizando las listas de paquetes")));
        }
        // «Package download size:», «Overall download size:» en versiones
        // anteriores a la 1.14.80.
        if let Some(v) = l.split_once("download size:").map(|x| x.1) {
            let mut it = v.trim_end_matches('.').split_whitespace();
            let total = it.next().zip(it.next()).and_then(|(n, u)| parse_size(&format!("{n} {}", u.trim_end_matches('.')))).unwrap_or(0);
            let each = total / self.names.len().max(1) as u64;
            self.meter.plan(self.names.drain(..).map(|n| (n, each)), total);
            self.net = Net::start();
            return (None, None);
        }
        if l.starts_with("Preloading") || l.starts_with("Retrieving: ") {
            self.downloading = self.meter.total() > 0;
            return self.tick();
        }
        let Some((a, b)) = find_fraction(l.split(')').next().unwrap_or("").trim_start_matches('(').trim()).filter(|_| l.starts_with('(')) else { return (None, None) };
        let Some((what, rest)) = l.split_once(") ").and_then(|x| x.1.split_once(": ")) else { return (None, None) };
        self.downloading = false;
        self.meter.installing(Instant::now());
        let name = rpm_name(rest.split_whitespace().next().unwrap_or(""));
        if what == "Installing" {
            self.meter.item(name, 1.0);
        }
        // Quitar va contado aparte: solo mueve la barra si no hay nada más.
        let p = if self.meter.planned() { self.meter.fraction() } else { a as f32 / b as f32 };
        (Some(p), doing(if what == "Removing" { tk!("Desinstalando {pkg}") } else { tk!("Instalando {pkg}") }, name))
    }

    fn tick(&mut self) -> Progress {
        if !self.downloading {
            return (None, None);
        }
        self.meter.downloaded(self.net.since().min(self.meter.total()), Instant::now());
        (Some(self.meter.fraction()), Some(self.meter.download_label()))
    }

    fn live(&mut self) -> Live {
        self.meter.live(Instant::now())
    }
}

// ------------------------------------------------------------- Flatpak

/// Flatpak descarga e instala cada referencia a la vez: «Installing 3/9… 18%».
/// Antes escribe una tabla con el tamaño de cada una.
pub struct FlatpakTracker {
    meter: Meter,
    rows: Vec<(String, u64)>,
    /// La velocidad que dice flatpak. La que saldría de «tamaño × porcentaje»
    /// da saltos: los tamaños de la tabla son máximos.
    speed: Option<u64>,
}

impl Default for FlatpakTracker {
    fn default() -> Self {
        FlatpakTracker { meter: Meter::default().together(), rows: vec![], speed: None }
    }
}

impl FlatpakTracker {
    /// « 2.<tab>   <tab>org.a.B<tab>stable<tab>i<tab>flathub<tab>< 15.8 MB».
    fn row(line: &str) -> Option<(String, u64)> {
        let t: Vec<&str> = line.split('\t').map(str::trim).collect();
        if t.len() < 5 || t[0].strip_suffix('.')?.parse::<u32>().is_err() {
            return None;
        }
        let at = t.iter().position(|c| crate::exec::valid_flatpak_id(c))?;
        // En LC_ALL=C el espacio fino sale como «?».
        let text = t.last()?.trim_start_matches('<').replace('?', " ");
        let size = parse_si_size(&text).unwrap_or(0);
        // De las traducciones solo se bajan los idiomas en uso, una parte
        // pequeña del total.
        Some((t[at].into(), if text.contains("partial") || t[at].ends_with(".Locale") { size / 20 } else { size }))
    }

    /// «1.2 MB/s» dentro de la línea de progreso.
    fn speed(line: &str) -> Option<u64> {
        let line = line.replace(['?', '\u{a0}'], " ");
        let toks: Vec<&str> = line.split_whitespace().collect();
        let i = toks.iter().position(|t| t.ends_with("/s"))?;
        parse_si_size(&format!("{} {}", toks.get(i.checked_sub(1)?)?, toks[i].trim_end_matches("/s")))
    }
}

impl Tracker for FlatpakTracker {
    fn step(&mut self, i: usize, n: usize) -> (f32, f32) {
        // Otra pasada (sistema y usuario): otra tabla.
        *self = Self::default();
        (i as f32 / n as f32, (i + 1) as f32 / n as f32)
    }

    fn line(&mut self, line: &str) -> Progress {
        if let Some(r) = Self::row(line) {
            self.rows.push(r);
            return (None, None);
        }
        let l = line.trim();
        let Some(verb) = [("Installing", tk!("Instalando")), ("Updating", tk!("Actualizando")), ("Uninstalling", tk!("Desinstalando"))].into_iter().find(|v| l.starts_with(v.0)).map(|v| crate::i18n::tr(v.1)) else {
            return (None, None);
        };
        let (frac, pct) = (find_fraction(l), find_percent(l));
        self.speed = Self::speed(l).or(self.speed);
        if !self.meter.planned() && !self.rows.is_empty() {
            let total = self.rows.iter().map(|r| r.1).sum();
            self.meter.plan(self.rows.clone(), total);
        }
        // «0/2» también vale: sin restar por debajo de cero.
        let at = frac.map_or(0, |(a, _)| a.saturating_sub(1) as usize);
        let phase = match frac {
            Some((a, b)) => tr!("{phase} {a} de {b}", phase = verb, a = a, b = b),
            None => verb,
        };
        if self.meter.total() == 0 || self.rows.len() < at {
            let one = pct.unwrap_or(0.0);
            return (Some(frac.map_or(one, |(_, b)| (at as f32 + one) / b as f32)), Some(phase));
        }
        self.meter.first_done(at);
        let before: u64 = self.rows[..at].iter().map(|r| r.1).sum();
        let now = self.rows.get(at).map_or(0, |r| (r.1 as f64 * pct.unwrap_or(0.0) as f64) as u64);
        self.meter.downloaded(before + now, Instant::now());
        (Some(self.meter.fraction()), Some(phase))
    }

    fn live(&mut self) -> Live {
        let l = self.meter.live(Instant::now());
        let left = self.meter.total() - self.meter.got();
        let speed = self.speed.filter(|_| left > 0);
        Live { speed, eta: speed.filter(|s| *s > 0).map(|s| left / s), ..l }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pasa una salida real y comprueba que la barra solo avanza. Devuelve
    /// los momentos (progreso, fase) y los paquetes terminados.
    fn run(t: &mut dyn Tracker, out: &str) -> (Vec<(f32, String)>, Vec<String>) {
        let (mut seen, mut done, mut last) = (vec![], vec![], 0.0);
        for l in out.lines() {
            let (p, ph) = t.line(l);
            if let Some(p) = p {
                assert!((0.0..=1.0).contains(&p), "{l}: {p}");
                assert!(p >= last - 1e-4, "va hacia atrás: {last} → {p} en {l}");
                last = p;
            }
            if let Some(ph) = ph {
                seen.push((last, ph));
            }
            done.extend(t.live().finished);
        }
        (seen, done)
    }

    fn at(seen: &[(f32, String)], phase: &str) -> f32 {
        seen.iter().find(|s| s.1 == phase).unwrap_or_else(|| panic!("falta «{phase}» en {seen:?}")).0
    }

    #[test]
    fn apt_real() {
        let sizes = [("tar", 259), ("dpkg", 1282), ("login", 203), ("perl-base", 1830), ("libc6", 3265), ("libc-bin", 682), ("libzstd1", 300), ("passwd", 845)];
        let mut t = AptTracker::new(Box::new(move |n| {
            assert_eq!(n.len(), 8);
            sizes.iter().map(|(n, s)| (n.to_string(), s * 1000)).collect()
        }));
        assert_eq!(t.step(1, 2), (0.06, 1.0));
        let (seen, done) = run(&mut t, include_str!("../../tests/salidas/apt.txt"));
        assert_eq!(done, ["tar", "dpkg", "login", "perl-base", "libc6", "libc-bin", "libzstd1", "passwd"]);
        assert!(seen.iter().any(|s| s.1 == "Descargando: 3.6 MB de 8.3 MB"), "{seen:?}");
        // Cada paquete mueve la barra lo que pesa.
        let libc = at(&seen, "Instalando libc-bin") - at(&seen, "Instalando libc6");
        let tar = at(&seen, "Instalando dpkg") - at(&seen, "Instalando tar");
        assert!(libc > 4.0 * tar, "{libc} {tar}");
        assert!(seen.last().unwrap().0 > 0.96);
    }

    #[test]
    fn apt_listas_y_desinstalar() {
        let mut t = AptTracker::new(Box::new(|_| HashMap::new()));
        t.step(0, 2);
        assert_eq!(t.line("dlstatus:1:50.0:Retrieving file 1 of 2"), (Some(0.5), Some("Actualizando las listas de paquetes".into())));
        let mut t = AptTracker::new(Box::new(|_| HashMap::new()));
        t.step(0, 1);
        t.line("The following packages will be REMOVED:");
        t.line("  vlc*");
        assert_eq!(t.line("pmstatus:vlc:40.0:Removing vlc (amd64)"), (Some(0.4), Some("Desinstalando vlc".into())));
        assert_eq!(t.line("pmstatus:libc6:i386:60.0:Removed libc6 (i386)").0, Some(0.6));
        assert_eq!(t.line("Reading package lists..."), (None, None));
    }

    #[test]
    fn pacman_real() {
        let mut t = PacmanTracker::new(vec![], 5, Box::new(|_| HashMap::new()));
        let (seen, done) = run(&mut t, include_str!("../../tests/salidas/pacman.txt"));
        assert_eq!(done, ["gawk", "hwdata", "krb5", "pcre2", "shadow"]);
        assert_eq!(t.planned[2], Planned { name: "krb5".into(), version: "1.22.4-1".into(), size: parse_size("1.34 MiB") });
        assert!(at(&seen, "Comprobando claves") > 0.7, "ya descargado todo");
        assert!(at(&seen, "Actualizando shadow") > at(&seen, "Actualizando gawk"), "la instalación también avanza");
    }

    #[test]
    fn pacman_acota_la_red() {
        let mut t = PacmanTracker::new(vec![], 1, Box::new(|_| HashMap::new()));
        for l in [
            "Package (4)        Old Version  New Version  Net Change  Download Size",
            "",
            "extra/ollama-cuda  0.40.17-1    0.40.18-1     1.00 MiB    300.00 MiB",
            "core/glibc         2.41-1       2.41-2       -0.10 MiB    100.00 MiB",
            "extra/hecho        1-1          2-1          -0.10 MiB",
            "extra/nuevo                     1:2.0-1       5.00 MiB",
            "",
            "Total Download Size:   400.00 MiB",
        ] {
            assert_eq!(t.line(l), (None, None));
        }
        let sizes: Vec<_> = t.planned.iter().map(|p| (p.version.as_str(), p.size.map(|s| s >> 20))).collect();
        assert_eq!(sizes, [("0.40.18-1", Some(300)), ("2.41-2", Some(100)), ("2-1", None), ("1:2.0-1", None)]);
        t.line(":: Retrieving packages...");
        t.started = vec![300 << 20];
        // Otra descarga del equipo no cuenta de más…
        assert_eq!(t.measure(900 << 20).1.unwrap(), "Descargando: 300 MB de 400 MB");
        // …y al empezar la segunda, la primera ha terminado seguro.
        let mut t2 = PacmanTracker::new(vec![], 1, Box::new(|_| HashMap::new()));
        t2.meter.plan([("a".into(), 300 << 20), ("b".into(), 100 << 20)], 400 << 20);
        t2.started = vec![300 << 20, 100 << 20];
        assert_eq!(t2.measure(0).1.unwrap(), "Descargando: 100 MB de 400 MB", "la menor de las dos, por prudencia");
    }

    #[test]
    fn pacman_sin_tabla() {
        let dir = std::env::temp_dir().join(format!("ls-pkgcache-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("glibc-2.41-2-x86_64_v4.pkg.tar.zst"), b"x").unwrap();
        let mut t = PacmanTracker::new(vec![dir.clone()], 5, Box::new(|n| n.iter().map(|n| (n.clone(), 50 << 20)).collect()));
        assert_eq!(t.line(" core downloading...").1.as_deref(), Some("Sincronizando bases de datos"));
        t.line("Packages (2) glibc-2.41-2  lib32-glibc-1:2.41-2");
        t.line("");
        t.line("Total Download Size:  50.00 MiB");
        assert_eq!(t.planned[1], Planned { name: "lib32-glibc".into(), version: "1:2.41-2".into(), size: Some(50 << 20) });
        assert_eq!(t.meter.total(), 50 << 20, "el que está en la caché no se descarga");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn zypper_real() {
        let mut t = ZypperTracker::default();
        let (seen, done) = run(&mut t, include_str!("../../tests/salidas/zypper.txt"));
        assert_eq!(done.len(), 12, "{done:?}");
        assert!(done.contains(&"python313-base".into()) && done.contains(&"libpython3_13-1_0".into()));
        assert_eq!(t.meter.total(), parse_size("15.2 MiB").unwrap());
        assert!(at(&seen, "Instalando libexpat1") < at(&seen, "Instalando mc"));
        let mut t = ZypperTracker::default();
        t.line("The following 2 packages are going to be REMOVED:");
        t.line("  mc perl-base");
        assert_eq!(t.line("(1/2) Removing: mc-4.8.33-2.7.x86_64 [..done]"), (Some(0.5), Some("Desinstalando mc".into())));
    }

    #[test]
    fn dnf_real() {
        let mut t = DnfTracker::default();
        let (seen, done) = run(&mut t, include_str!("../../tests/salidas/dnf5.txt"));
        assert_eq!(done.len(), 20);
        assert!(done.contains(&"glibc".into()) && done.contains(&"fedora-release-identity-container".into()), "{done:?}");
        assert_eq!(t.meter.total(), 12 << 20);
        assert!(at(&seen, "Actualizando glibc") < at(&seen, "Actualizando krb5-libs"));
        assert!(seen.iter().any(|s| s.1 == "Quitando las versiones anteriores"));
    }

    #[test]
    fn dnf4() {
        let mut t = DnfTracker::default();
        let out = " Package    Arch    Version    Repository   Size\n================\nUpgrading:\n glibc      x86_64  2.41-18    updates      2.2 M\nInstalling dependencies:\n foo        noarch  1-1        updates      340 k\n\nTransaction Summary\n================\nTotal download size: 2.5 M\nDownloading Packages:\n(1/2): foo-1-1.noarch.rpm      1.2 MB/s | 340 kB     00:00\n(2/2): glibc-2.41-18.rpm       1.2 MB/s | 2.2 MB     00:01\n--------\nTotal                          1.2 MB/s | 2.5 MB     00:02\nRunning transaction check\nRunning transaction\n  Installing       : foo-1-1.noarch             1/3\n  Upgrading        : glibc-2.41-18.x86_64       2/3\n  Cleanup          : glibc-2.41-16.x86_64       3/3\n";
        let (_, done) = run(&mut t, out);
        assert_eq!(done, ["glibc", "foo"].iter().rev().map(|s| s.to_string()).collect::<Vec<_>>());
    }

    #[test]
    fn flatpak_real() {
        let mut t = FlatpakTracker::default();
        let (seen, done) = run(&mut t, include_str!("../../tests/salidas/flatpak.txt"));
        assert_eq!(t.rows.len(), 9);
        assert_eq!(t.rows[0], ("org.freedesktop.Platform.GL.default".into(), 150_500_000));
        assert_eq!(done.len(), 2, "{done:?}");
        // 2 de 9 descargadas son 301 de 1.165 MB; la tercera (391), al 24 %.
        assert!((seen.last().unwrap().0 - (0.02 + 0.95 * 395.0 / 1165.0)).abs() < 0.02, "{:?}", seen.last());
        assert_eq!(t.live().speed, Some(977_100));
        assert!((760..820).contains(&t.live().eta.unwrap()), "{:?}", t.live());
        assert_eq!(seen.last().unwrap().1, "Instalando 3 de 9");
    }

    #[test]
    fn flatpak_sin_tabla() {
        let mut t = FlatpakTracker::default();
        let (p, ph) = t.line("Installing 2/4… ████▌               45%  1.2 MB/s  00:03");
        assert!((p.unwrap() - (1.45 / 4.0)).abs() < 0.001);
        assert_eq!(ph.unwrap(), "Instalando 2 de 4");
        assert_eq!(t.line("Updating… ██████ 100%").0, Some(1.0));
        // Antes «0/2» desbordaba (y en depuración, se caía).
        assert_eq!(FlatpakTracker::default().line("Installing 0/2… 50%").0, Some(0.25));
    }
}
