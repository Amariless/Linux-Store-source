//! Repositorios oficiales de la familia Fedora/RHEL. Soporta dnf4 y dnf5.

use super::*;
use crate::exec::{run_capture, run_capture_for, NETWORK_TIMEOUT, system_bin, valid_repo_name, valid_rpm_name, CommandSpec};
use crate::pgp;
use std::collections::{HashMap, HashSet};
use std::path::Path;

pub struct Dnf {
    bin: Option<String>,
    dnf5: bool,
}

/// Las etiquetas se llaman igual en dnf4 y en dnf5 (`repoquery --querytags`,
/// comprobado en Fedora 42, 44 y 45). Una desconocida sale tal cual, sin error.
pub fn queryformat(installed: bool) -> String {
    // Tabuladores y salto de línea reales en el argumento (sin shell no hay
    // que escapar nada).
    if installed {
        "%{name}\t%{evr}\t%{installsize}\t%{summary}\n".into()
    } else {
        "%{name}\t%{evr}\t%{arch}\t%{repoid}\t%{downloadsize}\t%{installsize}\t%{summary}\n".into()
    }
}

#[derive(Debug, PartialEq)]
pub struct RqRow {
    pub name: String,
    pub evr: String,
    pub arch: String,
    pub repo: String,
    pub dl: Option<u64>,
    pub inst: Option<u64>,
    pub summary: String,
}

pub fn parse_repoquery(out: &str) -> Vec<RqRow> {
    let mut best: HashMap<String, RqRow> = HashMap::new();
    let mut order = vec![];
    for l in out.lines() {
        let t: Vec<&str> = l.split('\t').collect();
        if t.len() < 7 || !valid_rpm_name(t[0]) || t[2] == "src" {
            continue;
        }
        let row = RqRow {
            name: t[0].into(),
            evr: t[1].into(),
            arch: t[2].into(),
            repo: t[3].into(),
            dl: t[4].trim().parse().ok(),
            inst: t[5].trim().parse().ok(),
            summary: t[6].into(),
        };
        // Si hay x86_64 e i686, gana la nativa.
        match best.get(&row.name) {
            Some(prev) if prev.arch != "i686" || row.arch == "i686" => {}
            _ => {
                if !best.contains_key(&row.name) {
                    order.push(row.name.clone());
                }
                best.insert(row.name.clone(), row);
            }
        }
    }
    order.into_iter().filter_map(|n| best.remove(&n)).collect()
}

/// Salida de `dnf check-update`: "nombre.arch  versión  repo".
pub fn parse_check_update(out: &str) -> Vec<(String, String)> {
    let mut v = vec![];
    for l in out.lines() {
        if l.starts_with("Obsoleting") || l.starts_with("Security:") {
            break;
        }
        let t: Vec<&str> = l.split_whitespace().collect();
        if t.len() != 3 {
            continue;
        }
        let Some((name, _arch)) = t[0].rsplit_once('.') else { continue };
        if valid_rpm_name(name) && t[1].chars().next().is_some_and(|c| c.is_ascii_digit()) {
            v.push((name.to_string(), t[1].to_string()));
        }
    }
    v
}

/// Repos activos con gpgcheck desactivado (o sin exigirlo). `main` son los
/// ajustes generales, del que manda más al que menos; `overrides`, los que
/// cambian repositorios ya definidos (dnf5).
pub fn gpgcheck_problems(main: &[String], repo_files: &[(String, String)], overrides: &[(String, String)]) -> Vec<String> {
    // Son dos nombres del mismo ajuste: basta con que uno lo apague.
    let get_check = |kv: &HashMap<String, String>| {
        let v: Vec<bool> = ["pkg_gpgcheck", "gpgcheck"].iter().filter_map(|k| kv.get(*k)).filter_map(|v| truthy(v)).collect();
        (!v.is_empty()).then(|| !v.contains(&false))
    };
    let main_check = main.iter().find_map(|t| parse_ini(t).iter().filter(|(s, _)| s == "main").find_map(|(_, kv)| get_check(kv)));
    let mut p = vec![];
    // Sin nada que mirar no se puede decir que las firmas estén bien.
    if !repo_files.iter().any(|(_, t)| parse_ini(t).iter().any(|(s, _)| !s.is_empty())) {
        p.push(tr!("No se ha encontrado ningún repositorio que comprobar."));
    }
    if main_check == Some(false) {
        p.push(tr!("dnf.conf tiene gpgcheck desactivado."));
    }
    for (file, text) in overrides {
        for (sec, kv) in parse_ini(text) {
            if get_check(&kv) == Some(false) {
                p.push(tr!("El repositorio «{sec}» ({file}) tiene gpgcheck=0: no se verifican las firmas.", sec = sec, file = file));
            }
        }
    }
    for (file, text) in repo_files {
        for (sec, kv) in parse_ini(text) {
            if sec.is_empty() || kv.get("enabled").and_then(|v| truthy(v)) == Some(false) {
                continue;
            }
            match get_check(&kv).or(main_check) {
                Some(true) => {}
                Some(false) => p.push(tr!("El repositorio «{sec}» ({file}) tiene gpgcheck=0: no se verifican las firmas.", sec = sec, file = file)),
                None => p.push(tr!("El repositorio «{sec}» ({file}) no exige gpgcheck.", sec = sec, file = file)),
            }
        }
    }
    p
}

pub fn build_install(bin: &str, pkg: &str) -> CommandSpec {
    // Sin "--": dnf5 no lo documenta. El nombre ya está validado y nunca empieza por '-'.
    CommandSpec::new(bin, &["install", "-y", pkg]).root()
}
/// Instalar un .rpm suelto exigiendo su firma (dnf la comprueba con las
/// claves ya importadas en rpm).
pub fn build_local_install(bin: &str, path: &str) -> CommandSpec {
    CommandSpec::new(bin, &["install", "-y", "--setopt=localpkg_gpgcheck=1", path]).root()
}

impl Dnf {
    pub fn local_install_step(&self, path: &str) -> Result<CommandSpec, String> {
        Ok(build_local_install(&self.bin()?, path))
    }
}

pub fn build_remove(bin: &str, pkg: &str) -> CommandSpec {
    CommandSpec::new(bin, &["remove", "-y", pkg]).root()
}

impl Default for Dnf {
    fn default() -> Self {
        Self::new()
    }
}

impl Dnf {
    pub fn new() -> Self {
        let bin = system_bin("dnf").or_else(|| system_bin("dnf5"));
        let dnf5 = bin.as_ref().is_some_and(|b| {
            b.ends_with("dnf5")
                || run_capture(&CommandSpec::new(b.clone(), &["--version"]))
                    .map(|(_, o, _)| o.contains("dnf5") || o.trim_start().starts_with('5'))
                    .unwrap_or(false)
        });
        Dnf { bin, dnf5 }
    }

    fn bin(&self) -> Result<String, String> {
        self.bin.clone().ok_or_else(|| tr!("dnf no está instalado"))
    }

    /// Fedora 45 trae los suyos en /usr/share, y /etc queda para los añadidos.
    fn repo_files() -> Vec<(String, String)> {
        config_files(&["/etc/yum.repos.d", "/etc/distro.repos.d", "/usr/share/dnf5/repos.d"], "repo")
    }

    fn repoquery(&self, cache_only: bool) -> Result<String, String> {
        let qf = queryformat(false);
        let mut args = vec!["repoquery", "-q", "--available", "--latest-limit=1", "--queryformat", qf.as_str()];
        if cache_only {
            args.insert(1, "-C");
        }
        let (code, out, err) = run_capture_for(&CommandSpec::new(self.bin()?, &args), NETWORK_TIMEOUT)?;
        if code != 0 {
            return Err(err);
        }
        Ok(out)
    }

    fn rpm_versions() -> HashMap<String, String> {
        system_bin("rpm")
            .and_then(|r| run_capture(&CommandSpec::new(r, &["-qa", "--qf", "%{NAME}\t%{EVR}\n"])).ok())
            .map(|(_, o, _)| o.lines().filter_map(|l| l.split_once('\t')).map(|(a, b)| (a.to_string(), b.to_string())).collect())
            .unwrap_or_default()
    }

    /// Ruta local de la clave GPG declarada por un repo (gpgkey=file://...).
    fn repo_key_paths(repo: &str) -> Vec<String> {
        let osr = crate::distro::os_release();
        let rel = osr.get("VERSION_ID").cloned().unwrap_or_default();
        for (_, text) in Self::repo_files() {
            for (sec, kv) in parse_ini(&text) {
                if sec == repo {
                    return kv
                        .get("gpgkey")
                        .map(|k| {
                            k.split_whitespace()
                                .filter_map(|u| u.strip_prefix("file://"))
                                .map(|p| p.replace("$releasever", &rel).replace("$basearch", std::env::consts::ARCH))
                                .collect()
                        })
                        .unwrap_or_default();
                }
            }
        }
        vec![]
    }
}

impl Source for Dnf {
    fn kind(&self) -> SourceKind {
        SourceKind::Dnf
    }
    fn available(&self) -> bool {
        self.bin.is_some()
    }
    fn catalog_stamp(&self) -> Option<String> {
        let m = std::fs::metadata("/var/cache/libdnf5")
            .or_else(|_| std::fs::metadata("/var/cache/dnf"))
            .and_then(|m| m.modified())
            .ok()?;
        Some(format!("{m:?}"))
    }

    fn load_catalog(&self) -> Result<Vec<AppEntry>, String> {
        let out = match self.repoquery(true) {
            Ok(o) if o.lines().count() > 10 => o,
            _ => self.repoquery(false)?,
        };
        let asmap = system_appstream(|_| true);
        Ok(parse_repoquery(&out)
            .into_iter()
            .map(|r| {
                let mut e = AppEntry {
                    source: "dnf".into(),
                    id: r.name.clone(),
                    name: r.name.clone(),
                    summary: r.summary,
                    version: r.evr,
                    repo: Some(r.repo),
                    keywords: r.name.clone(),
                    ..Default::default()
                };
                if let Some(c) = asmap.get(&r.name) {
                    enrich(&mut e, c);
                }
                e
            })
            .collect())
    }

    fn installed(&self) -> Result<Vec<InstalledApp>, String> {
        let qf = queryformat(true);
        let (code, out, err) = run_capture(&CommandSpec::new(self.bin()?, &["repoquery", "-q", "-C", "--userinstalled", "--queryformat", &qf]))?;
        if code != 0 {
            return Err(err);
        }
        let mut seen = HashSet::new();
        Ok(out
            .lines()
            .filter_map(|l| {
                let t: Vec<&str> = l.split('\t').collect();
                if t.len() < 4 || !valid_rpm_name(t[0]) || !seen.insert(t[0].to_string()) {
                    return None;
                }
                Some(InstalledApp {
                    source: "dnf".into(),
                    id: t[0].into(),
                    name: t[0].into(),
                    version: t[1].into(),
                    size: t[2].trim().parse().ok(),
                    scope: None,
                    icon: None,
                    summary: t[3].into(),
                    can_open: false,
                    eol: None,
                })
            })
            .collect())
    }

    fn updates(&self) -> Result<(Vec<UpdateInfo>, Vec<String>), String> {
        let sub = if self.dnf5 { "check-upgrade" } else { "check-update" };
        let (code, out, err) = run_capture_for(&CommandSpec::new(self.bin()?, &[sub, "-q"]), NETWORK_TIMEOUT)?;
        // 100 = hay actualizaciones, 0 = ninguna.
        if code != 0 && code != 100 {
            return Err(err);
        }
        let cur = Self::rpm_versions();
        Ok((
            parse_check_update(&out)
                .into_iter()
                .map(|(n, new)| UpdateInfo { source: "dnf".into(), current: cur.get(&n).cloned().unwrap_or_default(), name: n.clone(), id: n, new, ..Default::default() })
                .collect(),
            vec![],
        ))
    }

    fn verify(&self) -> VerifyReport {
        // Manda dnf.conf; después, los trozos sueltos (el último, el que más).
        let mut main = vec![std::fs::read_to_string("/etc/dnf/dnf.conf").unwrap_or_default()];
        for d in ["/etc/dnf/libdnf5.conf.d", "/usr/share/dnf5/libdnf.conf.d"] {
            main.extend(config_files(&[d], "conf").into_iter().rev().map(|f| f.1));
        }
        let overrides = config_files(&["/etc/dnf/repos.override.d", "/usr/share/dnf5/repos.override.d"], "repo");
        let mut problems = gpgcheck_problems(&main, &Self::repo_files(), &overrides);
        if !Path::new(crate::exec::PKEXEC).exists() {
            problems.push(tr!("No está pkexec (polkit): no se pueden pedir permisos de administrador."));
        }
        VerifyReport::from_problems(problems, vec![tr!("dnf verifica la firma GPG de cada RPM (gpgcheck).")])
    }

    fn detail(&self, entry: &AppEntry) -> Result<AppDetail, String> {
        let mut d = native_detail(entry, &SourceKind::Dnf.label());
        d.installed_version = Self::rpm_versions().get(&entry.id).cloned();
        Ok(d)
    }

    fn plan_install(&self, entry: &AppEntry, opts: &ActionOptions) -> Result<InstallPlan, String> {
        let repo = entry.repo.clone().unwrap_or_default();
        if !valid_repo_name(&repo) {
            return Err(tr!("Repositorio no reconocido: {repo}", repo = repo));
        }
        let qf = queryformat(false);
        let (_, out, _) = run_capture(&CommandSpec::new(self.bin()?, &["repoquery", "-q", "-C", "--available", "--latest-limit=1", "--queryformat", &qf, &entry.id]))?;
        let row = parse_repoquery(&out).into_iter().next();
        let keys: Vec<String> = Self::repo_key_paths(&repo)
            .iter()
            .filter_map(|p| std::fs::read(p).ok())
            .flat_map(|d| pgp::key_fingerprints(&d))
            .map(|k| pgp::pretty(&k))
            .collect();
        Ok(InstallPlan {
            source: "dnf".into(),
            source_label: SourceKind::Dnf.label(),
            id: entry.id.clone(),
            name: entry.name.clone(),
            version: entry.version.clone(),
            origin: tr!("Repositorio «{repo}»", repo = repo),
            origin_url: None,
            signing: SigningInfo {
                method: tr!("Firma GPG del RPM (gpgcheck, verificada por dnf)"),
                keys,
                detail: Self::repo_key_paths(&repo).first().map(|p| tr!("Clave del repo: {p}", p = p)),
            },
            download_size: row.as_ref().and_then(|r| r.dl),
            installed_size: row.as_ref().and_then(|r| r.inst),
            packages: vec![PlanPackage { name: entry.id.clone(), version: entry.version.clone(), size: row.as_ref().and_then(|r| r.dl), repo: Some(repo) }],
            permissions: vec![],
            warnings: vec![tr!("dnf resolverá las dependencias al instalar; se verán en el registro de la tarea.")],
            commands: self.install_steps(entry, opts)?.iter().map(|c| c.argv()).collect(),
            needs_root: true,
            scope: None,
        })
    }

    fn install_steps(&self, entry: &AppEntry, _: &ActionOptions) -> Result<Vec<CommandSpec>, String> {
        if !valid_rpm_name(&entry.id) {
            return Err(tr!("Nombre de paquete no válido: {a}", a = entry.id));
        }
        Ok(vec![build_install(&self.bin()?, &entry.id)])
    }

    fn remove_steps(&self, id: &str, _: &ActionOptions) -> Result<Vec<CommandSpec>, String> {
        if !valid_rpm_name(id) {
            return Err(tr!("Nombre de paquete no válido: {id}", id = id));
        }
        Ok(vec![build_remove(&self.bin()?, id)])
    }

    fn repair_steps(&self, id: &str, _: &ActionOptions) -> Result<Vec<CommandSpec>, String> {
        if !valid_rpm_name(id) {
            return Err(tr!("Nombre de paquete no válido: {id}", id = id));
        }
        let rpm = system_bin("rpm").ok_or_else(|| tr!("rpm no está instalado"))?;
        let (_, rows, _) = run_capture(&CommandSpec::new(rpm, &["-qa", "--qf", "%{NAME}\t%{SOURCERPM}\t%{EVR}\n"]))?;
        let c = CommandSpec::new(self.bin()?, &["reinstall", "-y"]).root();
        Ok(vec![same_build(id, &rows, valid_rpm_name).into_iter().fold(c, |c, p| c.arg(p))])
    }

    fn update_steps(&self, id: Option<&str>, _: &ActionOptions) -> Result<Vec<CommandSpec>, String> {
        let b = self.bin()?;
        match id {
            None => Ok(vec![CommandSpec::new(b, &["upgrade", "-y", "--refresh"]).root()]),
            Some(id) if valid_rpm_name(id) => Ok(vec![CommandSpec::new(b, &["upgrade", "-y", id]).root()]),
            Some(id) => Err(tr!("Nombre de paquete no válido: {id}", id = id)),
        }
    }

    fn desktop_files(&self, ids: &[String]) -> HashMap<String, Vec<std::path::PathBuf>> {
        rpm_desktop_files(ids)
    }

    fn tracker(&self) -> Box<dyn Tracker + '_> {
        Box::new(track::DnfTracker::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repoquery() {
        let out = "gimp\t2:3.0-1.fc41\tx86_64\tfedora\t100\t200\tGNU Image\n\ngimp\t2:3.0-1.fc41\ti686\tfedora\t1\t2\tx\nglibc\t2.40\ti686\tfedora\t1\t2\tC\nglibc\t2.40\tx86_64\tfedora\t3\t4\tC\nfoo\t1\tsrc\tf\t1\t1\tx\n-bad\t1\tx86_64\tf\t1\t1\tx\n";
        let r = parse_repoquery(out);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].arch, "x86_64");
        assert_eq!(r[1].name, "glibc");
        assert_eq!(r[1].arch, "x86_64", "x86_64 gana a i686");
        assert_eq!(r[0].dl, Some(100));
    }

    #[test]
    fn check_update() {
        let out = "\nfirefox.x86_64   133.0-1.fc41   updates\nkernel.x86_64 6.12.1-200.fc41 updates\nObsoleting Packages\nold.noarch 1.0 updates\n";
        assert_eq!(parse_check_update(out), vec![("firefox".into(), "133.0-1.fc41".into()), ("kernel".into(), "6.12.1-200.fc41".into())]);
    }

    #[test]
    fn gpgcheck() {
        let check = |main: &[&str], repos: &[&str], over: &[&str]| {
            let f = |l: &[&str]| l.iter().map(|t| ("x.repo".to_string(), t.to_string())).collect::<Vec<_>>();
            gpgcheck_problems(&main.iter().map(|t| t.to_string()).collect::<Vec<_>>(), &f(repos), &f(over)).len()
        };
        let main = "[main]\ngpgcheck=True\n";
        assert_eq!(check(&[main], &["[fedora]\nenabled=1\ngpgcheck=1\n[fedora-debuginfo]\nenabled=0\ngpgcheck=0\n"], &[]), 0);
        assert_eq!(check(&[main], &["[x]\nenabled=1\ngpgcheck=0\n"], &[]), 1);
        // Heredado de [main].
        let y = "[y]\nbaseurl=https://y/\n";
        assert_eq!(check(&[main], &[y], &[]), 0);
        assert_eq!(check(&["[main]\n"], &[y], &[]), 1, "sin gpgcheck explícito se considera inseguro");
        // Fedora 45: dnf.conf no dice nada y lo exige el archivo de la distro.
        let distro = "[main]\nbest=False\npkg_gpgcheck=True\n";
        assert_eq!(check(&["[main]\ntsflags=nodocs\n", distro], &[y], &[]), 0);
        // Lo que diga dnf.conf manda, con cualquiera de los dos nombres.
        assert_eq!(check(&["[main]\ngpgcheck=0\n", distro], &["[y]\ngpgcheck=1\n"], &[]), 1);
        assert_eq!(check(&[main], &[y], &["[y]\npkg_gpgcheck=0\n"]), 1);
        assert_eq!(check(&[main], &[y], &["[y]\npriority=5\n"]), 0);
        // Sin repositorios a la vista no se da por bueno.
        assert_eq!(check(&[main], &[], &[]), 1);
    }

    #[test]
    fn comandos_fijos() {
        assert_eq!(build_install("/usr/bin/dnf", "gimp").argv(), vec!["/usr/bin/pkexec", "/usr/bin/dnf", "install", "-y", "gimp"]);
        let d = Dnf { bin: Some("/usr/bin/dnf".into()), dnf5: true };
        let mk = |id: &str| AppEntry { id: id.into(), ..Default::default() };
        for bad in ["--nogpgcheck", "-y", "gimp --nogpgcheck", "gimp;id", ".x"] {
            assert!(d.install_steps(&mk(bad), &Default::default()).is_err(), "{bad}");
            assert!(d.remove_steps(bad, &Default::default()).is_err(), "{bad}");
        }
        assert!(d.install_steps(&mk("NetworkManager-wifi"), &Default::default()).is_ok());
    }
}
