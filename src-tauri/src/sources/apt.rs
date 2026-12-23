//! Repositorios oficiales de la familia Debian (Debian, Ubuntu, Mint,
//! Pop!_OS...). Lectura sin root con apt-cache/dpkg-query; instalación con
//! apt-get vía pkexec. APT verifica las firmas de los ficheros Release.

use super::*;
use crate::exec::{run_capture, run_lines, system_bin, valid_deb_name, CommandSpec, LOCAL_TIMEOUT};
use crate::pgp;
use std::collections::{HashMap, HashSet};
use std::path::Path;

pub struct Apt {
    apt_get: Option<String>,
    apt_cache: Option<String>,
}

/// Párrafos deb822 ("Clave: valor", continuaciones con espacio inicial).
pub fn parse_deb822(text: &str) -> Vec<HashMap<String, String>> {
    let mut out = vec![];
    let mut cur: HashMap<String, String> = HashMap::new();
    let mut last: Option<String> = None;
    for line in text.lines() {
        if line.trim().is_empty() {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            last = None;
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        if line.starts_with(' ') || line.starts_with('\t') {
            if let Some(k) = &last {
                let v = cur.get_mut(k).unwrap();
                v.push('\n');
                v.push_str(line.trim());
            }
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            let k = k.trim().to_string();
            cur.insert(k.clone(), v.trim().to_string());
            last = Some(k);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Entrada de sources (formato de una línea o deb822).
#[derive(Debug, Default, Clone, PartialEq)]
pub struct AptSource {
    pub uris: Vec<String>,
    pub options: HashMap<String, String>,
}

pub fn parse_sources_list(text: &str) -> Vec<AptSource> {
    let mut out = vec![];
    for raw in text.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if !line.starts_with("deb ") && !line.starts_with("deb\t") {
            continue; // deb-src no instala binarios
        }
        let rest = line[3..].trim();
        let mut options = HashMap::new();
        let rest = if let Some(r) = rest.strip_prefix('[') {
            let (opts, after) = r.split_once(']').unwrap_or((r, ""));
            for o in opts.split_whitespace() {
                if let Some((k, v)) = o.split_once('=') {
                    options.insert(k.to_ascii_lowercase(), v.to_string());
                }
            }
            after.trim()
        } else {
            rest
        };
        if let Some(uri) = rest.split_whitespace().next() {
            out.push(AptSource { uris: vec![uri.to_string()], options });
        }
    }
    out
}

pub fn parse_sources_deb822(text: &str) -> Vec<AptSource> {
    parse_deb822(text)
        .into_iter()
        .filter(|p| p.get("Types").is_some_and(|t| t.split_whitespace().any(|x| x == "deb")))
        .filter(|p| p.get("Enabled").and_then(|v| truthy(v)) != Some(false))
        .map(|p| AptSource {
            uris: p.get("URIs").map(|u| u.split_whitespace().map(String::from).collect()).unwrap_or_default(),
            options: p.iter().map(|(k, v)| (k.to_ascii_lowercase(), v.clone())).collect(),
        })
        .collect()
}

/// Problemas de seguridad en sources y en la config de APT.
pub fn apt_problems(sources: &[AptSource], apt_config_dump: &str) -> Vec<String> {
    let mut p = vec![];
    for s in sources {
        for (k, label) in [
            ("trusted", tk!("marca el repositorio como de confianza sin verificar firmas")),
            ("allow-insecure", tk!("permite repositorios sin firmar")),
            ("allow-downgrade-to-insecure", tk!("permite bajar a repositorios sin firma")),
            ("allow-weak", tk!("acepta firmas débiles")),
        ] {
            if s.options.get(k).and_then(|v| truthy(v)) == Some(true) {
                p.push(tr!("{uris} tiene {k}=yes: {label}.", uris = s.uris.join(" "), k = k, label = crate::i18n::tr(label)));
            }
        }
    }
    for line in apt_config_dump.lines() {
        let l = line.trim().trim_end_matches(';');
        for key in [
            "APT::Get::AllowUnauthenticated",
            "Acquire::AllowInsecureRepositories",
            "Acquire::AllowDowngradeToInsecureRepositories",
            "Acquire::AllowWeakRepositories",
        ] {
            if let Some(v) = l.strip_prefix(key) {
                let v = v.trim().trim_matches('"');
                if truthy(v) == Some(true) {
                    p.push(tr!("La configuración de APT tiene {key} = true.", key = key));
                }
            }
        }
    }
    p
}

/// "Inst nombre [vieja] (nueva origen [arch])" de `apt-get -s`.
pub fn parse_sim(text: &str) -> Vec<(String, Option<String>, String)> {
    text.lines()
        .filter_map(|l| {
            let rest = l.strip_prefix("Inst ")?;
            let name = rest.split_whitespace().next()?.split(':').next()?.to_string();
            if !valid_deb_name(&name) {
                return None;
            }
            let old = rest.split_once('[').and_then(|(_, r)| r.split_once(']')).map(|(o, _)| o.to_string()).filter(|_| {
                // Solo es la versión vieja si va antes del paréntesis.
                rest.find('[').unwrap_or(usize::MAX) < rest.find('(').unwrap_or(0)
            });
            let new = rest.split_once('(')?.1.split_whitespace().next()?.to_string();
            Some((name, old, new))
        })
        .collect()
}

/// Paquetes que APT instaló como dependencia (`extended_states`): (nombre,
/// arquitectura). Los de arquitectura «all» figuran con la del sistema.
pub fn auto_installed(text: &str) -> HashSet<(String, String)> {
    let mut out = HashSet::new();
    let (mut pkg, mut arch) = (String::new(), String::new());
    for l in text.lines() {
        match l.split_once(": ") {
            Some(("Package", v)) => pkg = v.into(),
            Some(("Architecture", v)) => arch = v.into(),
            Some(("Auto-Installed", "1")) => {
                out.insert((pkg.clone(), arch.clone()));
                out.insert((pkg.clone(), "all".into()));
            }
            _ => {}
        }
    }
    out
}

/// Salida de dpkg-query: solo lo instalado a propósito, no las dependencias.
fn parse_installed(out: &str, auto: &HashSet<(String, String)>) -> Vec<InstalledApp> {
    let mut seen = HashSet::new();
    out.lines()
        .filter_map(|l| {
            let t: Vec<&str> = l.split('\t').collect();
            if t.len() < 6 || !t[4].starts_with("ii") || !valid_deb_name(t[0]) || auto.contains(&(t[0].to_string(), t[1].to_string())) || !seen.insert(t[0]) {
                return None;
            }
            Some(InstalledApp {
                source: "apt".into(),
                id: t[0].into(),
                name: t[0].into(),
                version: t[2].into(),
                size: t[3].trim().parse::<u64>().ok().map(|k| k * 1024),
                scope: None,
                icon: None,
                summary: t[5].into(),
                can_open: false,
                eol: None,
            })
        })
        .collect()
}

pub fn build_install(apt_get: &str, pkg: &str) -> CommandSpec {
    changes(root_apt(apt_get, &["install", "-y", "-q"])).arg("--").arg(pkg)
}
/// Un .deb suelto. `--no-remove`: si choca con algo instalado, apt se niega
/// en vez de quitarlo.
pub fn build_local_install(apt_get: &str, path: &str) -> CommandSpec {
    changes(root_apt(apt_get, &["install", "-y", "-q", "--no-remove"])).arg("--").arg(path)
}
/// Además de los archivos del programa, repone los de /etc que falten.
pub fn build_repair(apt_get: &str, pkgs: &[String]) -> CommandSpec {
    let c = changes(root_apt(apt_get, &["install", "--reinstall", "-y", "-q", "-o", "Dpkg::Options::=--force-confmiss"])).arg("--");
    pkgs.iter().fold(c, |c, p| c.arg(p))
}
pub fn build_remove(apt_get: &str, pkg: &str) -> CommandSpec {
    root_apt(apt_get, &["remove", "-y", "-q", "-o", "APT::Status-Fd=1", "-o", "Dpkg::Use-Pty=0", "--", pkg])
}
/// Opciones de todo lo que instala o actualiza. Los ajustes de /etc que hayas
/// cambiado se quedan: sin decirlo, dpkg lo pregunta por la terminal, que aquí
/// no existe, y la actualización se queda a medias.
fn changes(c: CommandSpec) -> CommandSpec {
    ["-o", "APT::Status-Fd=1", "-o", "Dpkg::Use-Pty=0", "-o", "Dpkg::Options::=--force-confdef", "-o", "Dpkg::Options::=--force-confold"].into_iter().fold(c, |c, a| c.arg(a))
}
fn root_apt(apt_get: &str, args: &[&str]) -> CommandSpec {
    // Ubuntu y Mint actualizan solos por detrás: se espera a que acaben, como
    // hace `apt`, en vez de fallar al momento.
    let args: Vec<&str> = [args[0], "-o", "DPkg::Lock::Timeout=300"].into_iter().chain(args[1..].iter().copied()).collect();
    let mut c = CommandSpec::new(apt_get, &args).root();
    c.root_env = vec![("DEBIAN_FRONTEND", "noninteractive")];
    c
}

impl Default for Apt {
    fn default() -> Self {
        Self::new()
    }
}

impl Apt {
    pub fn new() -> Self {
        Apt { apt_get: system_bin("apt-get"), apt_cache: system_bin("apt-cache") }
    }

    fn apt_get(&self) -> Result<String, String> {
        self.apt_get.clone().ok_or_else(|| tr!("apt-get no está instalado"))
    }

    fn sources(&self) -> Vec<AptSource> {
        let mut v = parse_sources_list(&std::fs::read_to_string("/etc/apt/sources.list").unwrap_or_default());
        if let Ok(rd) = std::fs::read_dir("/etc/apt/sources.list.d") {
            for e in rd.flatten() {
                let p = e.path();
                let t = std::fs::read_to_string(&p).unwrap_or_default();
                match p.extension().and_then(|x| x.to_str()) {
                    Some("list") => v.extend(parse_sources_list(&t)),
                    Some("sources") => v.extend(parse_sources_deb822(&t)),
                    _ => {}
                }
            }
        }
        v
    }

    fn sizes(&self, names: &[String]) -> HashMap<String, u64> {
        let mut map = HashMap::new();
        let Some(ac) = &self.apt_cache else { return map };
        let valid: Vec<&String> = names.iter().filter(|n| valid_deb_name(n)).collect();
        if valid.is_empty() {
            return map;
        }
        let mut spec = CommandSpec::new(ac.clone(), &["show", "--no-all-versions", "--"]);
        for n in valid {
            spec = spec.arg(n.clone());
        }
        if let Ok((_, out, _)) = run_capture(&spec) {
            for p in parse_deb822(&out) {
                if let (Some(n), Some(s)) = (p.get("Package"), p.get("Size").and_then(|s| s.parse().ok())) {
                    map.insert(n.clone(), s);
                }
            }
        }
        map
    }
}

impl Source for Apt {
    fn kind(&self) -> SourceKind {
        SourceKind::Apt
    }
    fn available(&self) -> bool {
        self.apt_get.is_some() && self.apt_cache.is_some()
    }
    fn catalog_stamp(&self) -> Option<String> {
        // Las listas cambian con `apt update`; la caché binaria, en cambio, con
        // cada paquete que se instala, y no hay que releerlo todo por eso.
        let m = std::fs::metadata("/var/lib/apt/lists").and_then(|m| m.modified()).ok()?;
        // «dep11»: las versiones que no leían ese catálogo lo vuelven a cargar.
        Some(format!("dep11 {m:?}"))
    }

    fn load_catalog(&self) -> Result<Vec<AppEntry>, String> {
        let mut all = vec![];
        self.load_batches(&mut |b| {
            all.extend(b);
            Ok(())
        })?;
        Ok(all)
    }

    /// `apt-cache dumpavail` escribe unos 100 MB: se lee línea a línea y se
    /// guarda solo lo que se usa, por tandas.
    fn load_batches(&self, sink: Sink) -> Result<(), String> {
        const BATCH: usize = 4000;
        let ac = self.apt_cache.clone().ok_or_else(|| tr!("apt-cache no está instalado"))?;
        let mut apps = system_appstream(|_| true);
        let mut seen = HashSet::new();
        let mut batch = Vec::with_capacity(BATCH);
        let mut failed = None;
        let mut cur = AppEntry::default();
        let mut on_line = |line: &str| {
            if !line.is_empty() {
                let Some((k, v)) = line.split_once(": ") else { return };
                match k {
                    "Package" => cur.id = v.into(),
                    "Version" => cur.version = v.into(),
                    "Section" => cur.repo = Some(v.into()),
                    "Description" | "Description-en" => cur.summary = v.into(),
                    _ => {}
                }
                return;
            }
            let mut e = std::mem::take(&mut cur);
            if failed.is_some() || !valid_deb_name(&e.id) || !seen.insert(e.id.clone()) {
                return;
            }
            e.source = "apt".into();
            e.name = e.id.clone();
            e.keywords = e.id.clone();
            if let Some(c) = apps.remove(&e.id) {
                enrich(&mut e, &c);
            }
            batch.push(e);
            if batch.len() == BATCH {
                failed = sink(std::mem::replace(&mut batch, Vec::with_capacity(BATCH))).err();
            }
        };
        let (code, err) = run_lines(&CommandSpec::new(ac, &["dumpavail"]), LOCAL_TIMEOUT, &mut on_line)?;
        on_line("");
        if let Some(e) = failed {
            return Err(e);
        }
        if code != 0 {
            return Err(err);
        }
        sink(batch)
    }

    fn desktop_files(&self, ids: &[String]) -> HashMap<String, Vec<std::path::PathBuf>> {
        // dpkg guarda la lista de archivos de cada paquete en info/<paquete>[:arq].list.
        let want: HashSet<&str> = ids.iter().map(|s| s.as_str()).collect();
        let mut out = HashMap::new();
        let Ok(rd) = std::fs::read_dir("/var/lib/dpkg/info") else { return out };
        for e in rd.flatten() {
            let file = e.file_name().to_string_lossy().to_string();
            let Some(stem) = file.strip_suffix(".list") else { continue };
            let name = stem.split(':').next().unwrap_or("");
            if !want.contains(name) {
                continue;
            }
            if let Ok(t) = std::fs::read_to_string(e.path()) {
                let v = desktop_paths(t.lines());
                if !v.is_empty() {
                    out.entry(name.to_string()).or_insert_with(Vec::new).extend(v);
                }
            }
        }
        out
    }

    fn installed(&self) -> Result<Vec<InstalledApp>, String> {
        let dq = system_bin("dpkg-query").ok_or_else(|| tr!("dpkg-query no está instalado"))?;
        let fmt = "${Package}\t${Architecture}\t${Version}\t${Installed-Size}\t${db:Status-Abbrev}\t${binary:Summary}\n";
        let (code, out, err) = run_capture(&CommandSpec::new(dq, &["-W", "-f", fmt]))?;
        if code != 0 {
            return Err(err);
        }
        // Lo mismo que `apt-mark showmanual`, que abre toda la caché de APT
        // (220 MB de memoria) para leer este archivo.
        let auto = auto_installed(&std::fs::read_to_string("/var/lib/apt/extended_states").unwrap_or_default());
        Ok(parse_installed(&out, &auto))
    }

    fn updates(&self) -> Result<(Vec<UpdateInfo>, Vec<String>), String> {
        let (code, out, err) = run_capture(&CommandSpec::new(self.apt_get()?, &["-s", "-o", "Debug::NoLocking=1", "upgrade"]))?;
        if code != 0 {
            return Err(err);
        }
        Ok((
            parse_sim(&out)
                .into_iter()
                .map(|(n, old, new)| UpdateInfo { source: "apt".into(), name: n.clone(), id: n, current: old.unwrap_or_default(), new, ..Default::default() })
                .collect(),
            vec![tr!("Las listas de paquetes se refrescan (apt-get update) al pulsar «Actualizar todo».")],
        ))
    }

    fn verify(&self) -> VerifyReport {
        let dump = system_bin("apt-config")
            .and_then(|ac| run_capture(&CommandSpec::new(ac, &["dump"])).ok())
            .map(|(_, o, _)| o)
            .unwrap_or_default();
        let mut problems = apt_problems(&self.sources(), &dump);
        if !Path::new(crate::exec::PKEXEC).exists() {
            problems.push(tr!("No está pkexec (polkit): no se pueden pedir permisos de administrador."));
        }
        VerifyReport::from_problems(problems, vec![tr!("APT verifica la firma de los ficheros Release y los hashes de cada paquete.")])
    }

    fn detail(&self, entry: &AppEntry) -> Result<AppDetail, String> {
        let mut d = native_detail(entry, &SourceKind::Apt.label());
        if let Some(ac) = &self.apt_cache {
            if valid_deb_name(&entry.id) {
                if let Ok((_, out, _)) = run_capture(&CommandSpec::new(ac.clone(), &["show", "--no-all-versions", "--", &entry.id])) {
                    if let Some(p) = parse_deb822(&out).into_iter().next() {
                        d.download_size = p.get("Size").and_then(|s| s.parse().ok());
                        d.installed_size = p.get("Installed-Size").and_then(|s| s.parse::<u64>().ok()).map(|k| k * 1024);
                        if d.homepage.is_none() {
                            d.homepage = p.get("Homepage").cloned().filter(|h| h.starts_with("https://"));
                        }
                        if d.description.len() <= 1 {
                            if let Some(desc) = p.get("Description") {
                                d.description = desc.lines().skip(1).map(|l| l.trim().to_string()).filter(|l| !l.is_empty() && l != ".").collect();
                            }
                        }
                        d.developer = d.developer.or_else(|| p.get("Maintainer").cloned());
                    }
                }
            }
        }
        if let Some(dq) = system_bin("dpkg-query").filter(|_| valid_deb_name(&entry.id)) {
            if let Ok((0, out, _)) = run_capture(&CommandSpec::new(dq, &["-W", "-f", "${db:Status-Abbrev}\t${Version}\n", "--", &entry.id])) {
                d.installed_version = out.lines().find_map(|l| l.split_once('\t').filter(|(s, _)| s.starts_with("ii")).map(|(_, v)| v.to_string()));
            }
        }
        Ok(d)
    }

    fn plan_install(&self, entry: &AppEntry, opts: &ActionOptions) -> Result<InstallPlan, String> {
        if !valid_deb_name(&entry.id) {
            return Err(tr!("Nombre de paquete no válido: {a}", a = entry.id));
        }
        let (code, out, err) = run_capture(&CommandSpec::new(self.apt_get()?, &["-s", "-o", "Debug::NoLocking=1", "install", "--", &entry.id]))?;
        if code != 0 {
            return Err(tr!("APT no puede resolver la instalación: {a}", a = err.trim()));
        }
        let sim = parse_sim(&out);
        let names: Vec<String> = sim.iter().map(|s| s.0.clone()).collect();
        let sizes = self.sizes(&names);
        let packages: Vec<PlanPackage> = sim
            .iter()
            .map(|(n, _, v)| PlanPackage { name: n.clone(), version: v.clone(), size: sizes.get(n).copied(), repo: None })
            .collect();
        // Origen: primera URL de la tabla de versiones de apt-cache policy.
        let origin_url = self.apt_cache.as_ref().and_then(|ac| {
            let (_, o, _) = run_capture(&CommandSpec::new(ac.clone(), &["policy", "--", &entry.id])).ok()?;
            o.lines()
                .filter_map(|l| l.split_whitespace().find(|t| t.starts_with("http://") || t.starts_with("https://")).map(String::from))
                .next()
        });
        let mut keys = vec![];
        let mut detail = Some(tr!("Keyrings del sistema (/etc/apt/trusted.gpg.d, /usr/share/keyrings)"));
        if let Some(url) = &origin_url {
            if let Some(src) = self.sources().into_iter().find(|s| s.uris.iter().any(|u| url.starts_with(u.trim_end_matches('/')))) {
                if let Some(path) = src.options.get("signed-by") {
                    if path.starts_with('/') {
                        if let Ok(data) = std::fs::read(path) {
                            keys = pgp::key_fingerprints(&data).iter().map(|k| pgp::pretty(k)).collect();
                        }
                        detail = Some(format!("Signed-By: {path}"));
                    }
                }
            }
        }
        let mut warnings = vec![];
        if origin_url.as_deref().is_some_and(|u| u.starts_with("http://")) {
            warnings.push(tr!("El espejo usa http: los datos van sin cifrar, pero APT sigue verificando la firma del Release."));
        }
        if packages.is_empty() {
            warnings.push(tr!("El paquete ya está instalado y al día."));
        }
        Ok(InstallPlan {
            source: "apt".into(),
            source_label: SourceKind::Apt.label(),
            id: entry.id.clone(),
            name: entry.name.clone(),
            version: entry.version.clone(),
            origin: tr!("Sección «{repo}»", repo = entry.repo.clone().unwrap_or_default()),
            origin_url,
            signing: SigningInfo { method: tr!("Release firmado con OpenPGP + hash del paquete (verificado por APT)"), keys, detail },
            download_size: Some(packages.iter().filter_map(|p| p.size).sum()),
            installed_size: None,
            packages,
            permissions: vec![],
            warnings,
            commands: self.install_steps(entry, opts)?.iter().map(|c| c.argv()).collect(),
            needs_root: true,
            scope: None,
        })
    }

    fn install_steps(&self, entry: &AppEntry, _: &ActionOptions) -> Result<Vec<CommandSpec>, String> {
        if !valid_deb_name(&entry.id) {
            return Err(tr!("Nombre de paquete no válido: {a}", a = entry.id));
        }
        Ok(vec![build_install(&self.apt_get()?, &entry.id)])
    }

    fn remove_steps(&self, id: &str, _: &ActionOptions) -> Result<Vec<CommandSpec>, String> {
        if !valid_deb_name(id) {
            return Err(tr!("Nombre de paquete no válido: {id}", id = id));
        }
        Ok(vec![build_remove(&self.apt_get()?, id)])
    }

    fn repair_steps(&self, id: &str, _: &ActionOptions) -> Result<Vec<CommandSpec>, String> {
        if !valid_deb_name(id) {
            return Err(tr!("Nombre de paquete no válido: {id}", id = id));
        }
        let ag = self.apt_get()?;
        let dq = system_bin("dpkg-query").ok_or_else(|| tr!("dpkg-query no está instalado"))?;
        let (_, rows, _) = run_capture(&CommandSpec::new(dq, &["-W", "-f=${Package}\t${source:Package}\t${source:Version}\n"]))?;
        let pkgs = same_build(id, &rows, valid_deb_name);
        // Si la versión instalada ya no está en ningún repositorio, APT no hace
        // nada y termina sin error: se comprueba antes.
        let mut sim = CommandSpec::new(ag.as_str(), &["-s", "-q", "-o", "Debug::NoLocking=1", "install", "--reinstall", "--"]);
        sim = pkgs.iter().fold(sim, |c, p| c.arg(p));
        let (code, out, err) = run_capture(&sim)?;
        if code != 0 {
            return Err(err);
        }
        if !out.lines().any(|l| l.strip_prefix("Inst ").is_some_and(|r| r.split_whitespace().next() == Some(id))) {
            return Err(tr!("«{id}» no está en los repositorios con esta versión: no se puede volver a descargar desde aquí.", id = id));
        }
        Ok(vec![build_repair(&ag, &pkgs)])
    }

    fn update_steps(&self, id: Option<&str>, _: &ActionOptions) -> Result<Vec<CommandSpec>, String> {
        let ag = self.apt_get()?;
        match id {
            None => Ok(vec![
                root_apt(&ag, &["update", "-q", "-o", "APT::Status-Fd=1"]),
                changes(root_apt(&ag, &["upgrade", "-y", "-q"])),
            ]),
            Some(id) if valid_deb_name(id) => {
                Ok(vec![changes(root_apt(&ag, &["install", "--only-upgrade", "-y", "-q"])).arg("--").arg(id)])
            }
            Some(id) => Err(tr!("Nombre de paquete no válido: {id}", id = id)),
        }
    }

    fn tracker(&self) -> Box<dyn Tracker + '_> {
        Box::new(track::AptTracker::new(Box::new(|names| self.sizes(names))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_inseguros() {
        let one = parse_sources_list(
            "deb http://deb.debian.org/debian bookworm main\n# deb [trusted=yes] http://x/ y z\ndeb [arch=amd64 trusted=yes] https://evil.example/ stable main\ndeb-src http://x/ a b\n",
        );
        assert_eq!(one.len(), 2);
        let p = apt_problems(&one, "");
        assert_eq!(p.len(), 1);
        assert!(p[0].contains("evil.example"));

        let d822 = parse_sources_deb822(
            "Types: deb\nURIs: http://archive.ubuntu.com/ubuntu\nSuites: noble\nComponents: main\nSigned-By: /usr/share/keyrings/ubuntu-archive-keyring.gpg\n\nTypes: deb\nURIs: https://x.example/\nSuites: s\nTrusted: yes\nEnabled: no\n\nTypes: deb\nURIs: https://y.example/\nSuites: s\nAllow-Insecure: yes\n",
        );
        assert_eq!(d822.len(), 2, "la entrada desactivada se ignora");
        assert_eq!(d822[0].options["signed-by"], "/usr/share/keyrings/ubuntu-archive-keyring.gpg");
        assert_eq!(apt_problems(&d822, "").len(), 1);

        let cfg = "APT::Get::AllowUnauthenticated \"true\";\nAcquire::AllowInsecureRepositories \"0\";\n";
        assert_eq!(apt_problems(&[], cfg).len(), 1);
        assert!(apt_problems(&[], "APT::Get::AllowUnauthenticated \"false\";\n").is_empty());
    }

    #[test]
    fn simulacion() {
        let s = parse_sim("Inst libfoo1 (1.2-1 Debian:12/stable [amd64])\nInst vlc [3.0.1] (3.0.2 Debian:12/stable [amd64])\nConf vlc (3.0.2)\nInst -x (1)\n");
        assert_eq!(s.len(), 2);
        assert_eq!(s[0], ("libfoo1".into(), None, "1.2-1".into()));
        assert_eq!(s[1], ("vlc".into(), Some("3.0.1".into()), "3.0.2".into()));
    }

    #[test]
    fn comandos_fijos() {
        assert_eq!(
            build_install("/usr/bin/apt-get", "vlc").argv(),
            vec![
                "/usr/bin/pkexec", "/usr/bin/env", "DEBIAN_FRONTEND=noninteractive", "/usr/bin/apt-get", "install",
                "-o", "DPkg::Lock::Timeout=300", "-y", "-q", "-o",
                "APT::Status-Fd=1", "-o", "Dpkg::Use-Pty=0", "-o", "Dpkg::Options::=--force-confdef", "-o", "Dpkg::Options::=--force-confold", "--", "vlc"
            ]
        );
        let a = Apt { apt_get: Some("/usr/bin/apt-get".into()), apt_cache: None };
        let mk = |id: &str| AppEntry { id: id.into(), ..Default::default() };
        assert!(a.install_steps(&mk("vlc"), &Default::default()).is_ok());
        for bad in ["-o", "--allow-unauthenticated", "vlc;id", "VLC", "vlc=1.0", "vlc/unstable"] {
            assert!(a.install_steps(&mk(bad), &Default::default()).is_err(), "{bad}");
        }
        assert_eq!(a.update_steps(None, &Default::default()).unwrap().len(), 2);
    }

    #[test]
    fn instalados_a_proposito() {
        let auto = auto_installed("Package: libx\nArchitecture: amd64\nAuto-Installed: 1\n\nPackage: fonts-x\nArchitecture: amd64\nAuto-Installed: 1\n\nPackage: vlc\nArchitecture: amd64\nAuto-Installed: 0\n");
        let v = parse_installed(
            "vlc\tamd64\t3.0\t10\tii \tplayer\nlibx\tamd64\t1\t1\tii \tlib\nlibx\ti386\t1\t1\tii \tlib\nfonts-x\tall\t1\t1\tii \tfont\nold\tamd64\t1\t1\trc \tgone\nbash\tamd64\t5\t2\tii \tshell\n",
            &auto,
        );
        assert_eq!(v.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), vec!["vlc", "libx", "bash"], "libx:i386 se instaló a mano");
        assert_eq!(v[0].size, Some(10 * 1024));
    }

    #[test]
    fn deb822() {
        let v = parse_deb822("Package: vlc\nDescription: media player\n multimedia\n .\n more\n\nPackage: x\n");
        assert_eq!(v.len(), 2);
        assert_eq!(v[0]["Description"], "media player\nmultimedia\n.\nmore");
    }
}
