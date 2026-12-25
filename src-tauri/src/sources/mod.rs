//! Fuentes de software. Cada una sabe leer su catálogo, comprobar su
//! configuración de firmas y construir SUS comandos con argumentos fijos.

pub mod apt;
pub mod dnf;
pub mod elementary;
pub mod flatpak;
pub mod pacman;
pub mod snap;
pub mod track;
pub mod zypper;

use crate::appstream::{self, Component};
use crate::exec::CommandSpec;
use crate::meter::Live;
use crate::model::*;
use std::collections::HashMap;
use std::path::PathBuf;

/// Actualizaciones, avisos y lo que hay que descargar en total (si se sabe).
pub type SizedUpdates = (Vec<UpdateInfo>, Vec<String>, Option<u64>);

/// Recibe cada tanda del catálogo (y la guarda en el índice).
pub type Sink<'a> = &'a mut dyn FnMut(Vec<AppEntry>) -> Result<(), String>;

pub trait Source: Send + Sync {
    fn kind(&self) -> SourceKind;
    /// ¿Está el gestor instalado en este sistema?
    fn available(&self) -> bool;
    /// Marca que cambia cuando cambia el catálogo (p. ej. mtime de las bases).
    /// None = refrescar según antigüedad.
    fn catalog_stamp(&self) -> Option<String>;
    fn load_catalog(&self) -> Result<Vec<AppEntry>, String>;
    /// El catálogo por tandas, según se va leyendo: lo primero que llega ya
    /// se puede enseñar y nunca está entero en memoria.
    fn load_batches(&self, sink: Sink) -> Result<(), String> {
        sink(self.load_catalog()?)
    }
    /// Busca en la tienda de la fuente lo que no está en el catálogo local.
    /// None = el catálogo ya lo tiene todo.
    fn search_online(&self, _query: &str) -> Option<Result<Vec<AppEntry>, String>> {
        None
    }
    /// (id, versión) de lo instalado explícitamente por el usuario.
    fn installed(&self) -> Result<Vec<InstalledApp>, String>;
    /// Actualizaciones disponibles + notas para el usuario.
    fn updates(&self) -> Result<(Vec<UpdateInfo>, Vec<String>), String>;
    /// Como `updates`, con lo que se descarga en total (dependencias nuevas
    /// incluidas) si se sabe.
    fn updates_sized(&self) -> Result<SizedUpdates, String> {
        let (u, n) = self.updates()?;
        let total: Option<u64> = u.iter().map(|x| x.size).sum();
        Ok((u, n, total.filter(|t| *t > 0)))
    }
    /// Revisa que la fuente exige firmas. Si `ok` es false, no se instala nada.
    fn verify(&self) -> VerifyReport;
    fn detail(&self, entry: &AppEntry) -> Result<AppDetail, String>;
    /// Quién firma lo que se instala desde aquí, para la ficha.
    fn trust(&self) -> Trust {
        let r = self.verify();
        if !r.ok {
            return Trust { level: "bad".into(), title: tr!("No se pueden comprobar las firmas"), text: r.problems.join(" "), keys: vec![] };
        }
        let (title, text) = match self.kind() {
            SourceKind::Flatpak => (tr!("Firmada por Flathub"), tr!("Flatpak comprueba la firma antes de instalar. Si alguien cambia un archivo por el camino, no se instala.")),
            SourceKind::Elementary => (tr!("Firmada por elementary"), tr!("elementary revisa cada app antes de publicarla y Flatpak comprueba la firma al instalar.")),
            SourceKind::Snap => (tr!("Firmada por la Snap Store"), tr!("snapd comprueba la firma de Canonical antes de instalar.")),
            _ => (tr!("Firmada por tu distribución"), tr!("El gestor de paquetes comprueba la firma antes de instalar. Si alguien cambia un archivo por el camino, no se instala.")),
        };
        Trust { level: "ok".into(), title, text, keys: vec![] }
    }
    /// Deja lista la fuente para instalar (añadir su repositorio, si falta).
    fn prepare(&self) -> Result<(), String> {
        Ok(())
    }
    fn plan_install(&self, entry: &AppEntry, opts: &ActionOptions) -> Result<InstallPlan, String>;
    fn install_steps(&self, entry: &AppEntry, opts: &ActionOptions) -> Result<Vec<CommandSpec>, String>;
    fn remove_steps(&self, id: &str, opts: &ActionOptions) -> Result<Vec<CommandSpec>, String>;
    /// `id = None` = actualizar todo lo de esta fuente.
    fn update_steps(&self, id: Option<&str>, opts: &ActionOptions) -> Result<Vec<CommandSpec>, String>;
    /// Vuelve a instalar la misma versión, sin tocar los datos ni los ajustes.
    fn repair_steps(&self, id: &str, opts: &ActionOptions) -> Result<Vec<CommandSpec>, String>;
    /// Archivos `.desktop` de los paquetes instalados indicados, para
    /// reconocer apps sin AppStream (repos de terceros, AUR). Por defecto
    /// ninguno.
    fn desktop_files(&self, _ids: &[String]) -> HashMap<String, Vec<PathBuf>> {
        HashMap::new()
    }
    /// El gestor ha terminado bien con este código de salida.
    fn succeeded(&self, code: i32) -> bool {
        code == 0
    }
    /// Solo se puede actualizar todo junto (pacman, openSUSE Tumbleweed).
    fn update_all_only(&self) -> bool {
        false
    }
    /// Seguimiento de una tarea a partir de lo que escribe el gestor.
    fn tracker(&self) -> Box<dyn Tracker + '_>;
    /// Se puede parar una tarea en marcha de esta fuente de forma ordenada,
    /// sin dejar un paquete a medias.
    fn can_interrupt(&self) -> bool {
        false
    }
    /// Pide al proceso `pid` (hijo directo de la tienda) que pare de forma
    /// ordenada.
    fn interrupt(&self, _pid: u32) -> Result<(), String> {
        Err(tr!("Esta tarea no se puede parar sin riesgo una vez empezada."))
    }
}

/// Progreso de una línea de salida: (fracción 0..1 si se conoce, fase legible).
pub type Progress = (Option<f32>, Option<String>);

/// Progreso de una tarea a partir de su salida y, cada segundo, de otras
/// señales (p. ej. los bytes que van llegando).
pub trait Tracker {
    /// Empieza el paso `i` de `n`. Devuelve qué parte de la barra ocupa.
    fn step(&mut self, i: usize, n: usize) -> (f32, f32) {
        (i as f32 / n as f32, (i + 1) as f32 / n as f32)
    }
    fn line(&mut self, line: &str) -> Progress;
    fn tick(&mut self) -> Progress {
        (None, None)
    }
    /// Velocidad, tiempo que queda y paquetes ya terminados.
    fn live(&mut self) -> Live {
        Live::default()
    }
}

/// «Instalando gimp», «Actualizando gimp»…
pub fn doing(label: &str, pkg: &str) -> Option<String> {
    Some(crate::i18n::fill(crate::i18n::tr(label), &[("pkg", pkg.to_string())]))
}

/// Rutas de `.desktop` de menú dentro de una lista de archivos de un paquete
/// (relativas o absolutas): solo las de primer nivel de las carpetas de apps,
/// que son las que se pueden abrir por su nombre.
pub fn desktop_paths<'a>(files: impl Iterator<Item = &'a str>) -> Vec<PathBuf> {
    files
        .filter_map(|l| {
            let rel = l.trim().trim_start_matches('/');
            let name = rel.strip_prefix("usr/share/applications/")?;
            (name.ends_with(".desktop") && !name.contains('/') && crate::launch::valid_desktop_id(name)).then(|| PathBuf::from("/").join(rel))
        })
        .collect()
}

/// Los `.desktop` de unos paquetes RPM instalados.
pub fn rpm_desktop_files(ids: &[String]) -> HashMap<String, Vec<PathBuf>> {
    use crate::exec::{run_capture, system_bin, valid_rpm_name};
    let Some(rpm) = system_bin("rpm").filter(|_| !ids.is_empty()) else { return HashMap::new() };
    let mut out: HashMap<String, Vec<PathBuf>> = HashMap::new();
    // Por tandas: la línea de órdenes tiene un límite.
    for part in ids.chunks(500) {
        let spec = CommandSpec::new(rpm.clone(), &["-q", "--qf", "[%{=NAME}\t%{FILENAMES}\n]"]);
        let spec = part.iter().filter(|i| valid_rpm_name(i)).fold(spec, |s, i| s.arg(i.as_str()));
        let Ok((_, text, _)) = run_capture(&spec) else { continue };
        for (name, file) in text.lines().filter_map(|l| l.split_once('\t')) {
            if let Some(p) = desktop_paths(std::iter::once(file)).pop() {
                out.entry(name.to_string()).or_default().push(p);
            }
        }
    }
    out
}

/// Paquetes instalados que salen del mismo código y versión que `id` (con él
/// el primero): gimp y gimp-data, vlc y sus complementos… Reparar solo el
/// principal dejaría rotos los archivos de los demás. `rows` son líneas
/// «nombre, origen, versión» separadas por tabuladores.
pub fn same_build(id: &str, rows: &str, valid: fn(&str) -> bool) -> Vec<String> {
    let rows: Vec<Vec<&str>> = rows.lines().map(|l| l.split('\t').map(str::trim).collect()).filter(|r: &Vec<&str>| r.len() == 3 && !r[1].is_empty()).collect();
    let mut out = vec![id.to_string()];
    if let Some(me) = rows.iter().find(|r| r[0] == id) {
        out.extend(rows.iter().filter(|r| r[0] != id && r[1..] == me[1..] && valid(r[0])).map(|r| r[0].to_string()));
    }
    out.dedup();
    out
}

/// Busca "n/m" (también "(n/m)" o "[n/m]") en una línea.
pub fn find_fraction(line: &str) -> Option<(u32, u32)> {
    for tok in line.split_whitespace() {
        let t = tok.trim_matches(|c| matches!(c, '(' | ')' | '[' | ']' | ':' | ',' | '…' | '.' | '?'));
        if let Some((a, b)) = t.split_once('/') {
            if let (Ok(a), Ok(b)) = (a.parse::<u32>(), b.parse::<u32>()) {
                if b > 0 && a <= b {
                    return Some((a, b));
                }
            }
        }
    }
    None
}

/// Tamaño con unidades SI como lo escribe Flatpak («685.2 MB», «1,1 GB»).
pub fn parse_si_size(s: &str) -> Option<u64> {
    let mut it = s.split_whitespace();
    let n: f64 = it.next()?.replace(',', ".").parse().ok()?;
    let mul = match it.next()? {
        "bytes" | "B" => 1.0,
        "kB" | "KB" => 1e3,
        "MB" => 1e6,
        "GB" => 1e9,
        "TB" => 1e12,
        _ => return None,
    };
    Some((n * mul) as u64)
}

/// Busca un porcentaje "42%" o "42.5%" en una línea.
pub fn find_percent(line: &str) -> Option<f32> {
    for tok in line.split_whitespace() {
        if let Some(n) = tok.strip_suffix('%') {
            if let Ok(v) = n.trim_start_matches('(').parse::<f32>() {
                if (0.0..=100.0).contains(&v) {
                    return Some(v / 100.0);
                }
            }
        }
    }
    None
}

/// Mapa nombre de paquete -> componente AppStream de los catálogos del sistema
/// cuyo `origin` pase el filtro.
pub fn system_appstream(origin_ok: impl Fn(&str) -> bool) -> HashMap<String, Component> {
    let mut map = HashMap::new();
    for f in appstream::system_catalog_files() {
        for c in appstream::parse_file(&f) {
            if !origin_ok(&c.origin) {
                continue;
            }
            if let Some(p) = c.pkgname.clone() {
                // Si un paquete tiene varias apps, se queda la primera.
                map.entry(p).or_insert(c);
            }
        }
    }
    // Debian, Ubuntu y Mint publican el mismo catálogo en YAML (DEP-11).
    for f in crate::dep11::files() {
        crate::dep11::parse_file(&f, |c| {
            if origin_ok(&c.origin) {
                if let Some(p) = c.pkgname.clone() {
                    map.entry(p).or_insert(c);
                }
            }
        });
    }
    map
}

/// Completa una entrada nativa con su ficha AppStream (nombre bonito,
/// categoría, icono, capturas...).
pub fn enrich(e: &mut AppEntry, c: &Component) {
    e.name = c.name.clone();
    if !c.summary.is_empty() {
        e.summary = c.summary.clone();
    }
    e.desktop = true;
    e.category = appstream::main_category(&c.categories);
    e.icon = appstream::resolve_cached_icon(c).or_else(|| c.icon_remote.clone());
    e.keywords = format!("{} {}", e.id, c.keywords.join(" "));
    e.developer = c.developer.clone();
    e.appstream_id = Some(c.id.trim_end_matches(".desktop").to_string());
    let extra = AppstreamExtra {
        launchable: c.launchable.clone(),
        description: c.description.clone(),
        screenshots: c.screenshots.iter().take(6).cloned().collect(),
        homepage: c.homepage.clone(),
        license: c.license.clone(),
        developer: c.developer.clone(),
        price: c.price,
        donate: c.donate.clone(),
        runtime: c.runtime.clone(),
        year: c.year,
    };
    e.extra = serde_json::to_string(&extra).ok();
}

/// Ficha básica a partir de lo que hay en el índice (fuentes nativas).
pub fn native_detail(entry: &AppEntry, label: &str) -> AppDetail {
    let extra: AppstreamExtra = entry
        .extra
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or_default();
    let mut description = extra.description;
    if description.is_empty() && !entry.summary.is_empty() {
        description.push(entry.summary.clone());
    }
    AppDetail {
        entry: AppEntry { extra: None, ..entry.clone() },
        source_label: label.to_string(),
        description,
        screenshots: extra.screenshots.into_iter().map(|u| Shot { thumb: u.clone(), full: u, w: 0, h: 0 }).collect(),
        homepage: extra.homepage,
        license: extra.license,
        developer: extra.developer,
        ..Default::default()
    }
}

/// Lee un archivo de configuración tipo INI: secciones -> (clave -> valor).
pub fn parse_ini(text: &str) -> Vec<(String, HashMap<String, String>)> {
    let mut out: Vec<(String, HashMap<String, String>)> = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            out.push((line[1..line.len() - 1].trim().to_string(), HashMap::new()));
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            if out.is_empty() {
                out.push((String::new(), HashMap::new()));
            }
            out.last_mut().unwrap().1.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    out
}

/// Archivos con esa extensión de varias carpetas, por orden: (ruta, texto).
pub fn config_files(dirs: &[&str], ext: &str) -> Vec<(String, String)> {
    let mut v = vec![];
    for d in dirs {
        let mut paths: Vec<_> = std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == ext)).collect();
        paths.sort();
        v.extend(paths.into_iter().map(|p| (p.display().to_string(), std::fs::read_to_string(&p).unwrap_or_default())));
    }
    v
}

pub fn truthy(v: &str) -> Option<bool> {
    match v.trim().to_ascii_lowercase().as_str() {
        "1" | "yes" | "true" | "on" => Some(true),
        "0" | "no" | "false" | "off" => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Para probar en un contenedor: LS_PKG=vlc, con vlc instalado. Solo
    /// escribe la orden, no la ejecuta.
    #[test]
    #[ignore]
    fn reparar_en_este_sistema() {
        let id = std::env::var("LS_PKG").expect("LS_PKG");
        let all: Vec<Box<dyn Source>> = vec![Box::new(apt::Apt::new()), Box::new(dnf::Dnf::new()), Box::new(zypper::Zypper::new()), Box::new(pacman::Pacman::new())];
        for s in all.iter().filter(|s| s.available()) {
            for c in s.repair_steps(&id, &ActionOptions { scope: None }).unwrap() {
                println!("ORDEN {}", c.argv().join(" "));
            }
        }
    }

    #[test]
    fn reparar_con_sus_hermanos() {
        let rows = "gimp-data\tgimp\t2.10-3\ngimp\tgimp\t2.10-3\nlibgimp2.0\tgimp\t2.10-3\ngimp-viejo\tgimp\t2.8-1\nvlc\tvlc\t2.10-3\n-mala\tgimp\t2.10-3\nsin-origen\t\t1\n";
        let ok = crate::exec::valid_deb_name;
        assert_eq!(same_build("gimp", rows, ok), ["gimp", "gimp-data", "libgimp2.0"]);
        assert_eq!(same_build("sin-origen", rows, ok), ["sin-origen"]);
        assert_eq!(same_build("otro", rows, ok), ["otro"]);
    }

    #[test]
    fn fracciones_y_porcentajes() {
        assert_eq!(find_fraction("(3/7) installing gimp"), Some((3, 7)));
        assert_eq!(find_fraction("[2/5] Installing foo-1.0"), Some((2, 5)));
        assert_eq!(find_fraction("  Installing  : foo-1.0.x86_64   4/9"), Some((4, 9)));
        assert_eq!(find_fraction("lib/x86_64 path"), None);
        assert_eq!(find_fraction("Installing 1/2… ▌ 45%"), Some((1, 2)));
        assert_eq!(find_fraction("9/3"), None);
        assert_eq!(find_percent("Installing 1/2… ████ 42%"), Some(0.42));
        assert_eq!(find_percent("100%"), Some(1.0));
        assert_eq!(find_percent("150%"), None);
    }

    #[test]
    fn ini() {
        let v = parse_ini("[main]\ngpgcheck=1\n# c\n[fedora]\nname = Fedora\nenabled=1\n");
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].1["gpgcheck"], "1");
        assert_eq!(v[1].0, "fedora");
        assert_eq!(v[1].1["name"], "Fedora");
        assert_eq!(truthy("True"), Some(true));
        assert_eq!(truthy("0"), Some(false));
        assert_eq!(truthy("x"), None);
    }
}
