//! Repositorios oficiales de openSUSE (Tumbleweed, Slowroll y Leap). El
//! catálogo sale de la caché de zypper, que se puede leer sin ser root.

use super::*;
use crate::exec::{run_capture, run_lines, system_bin, valid_rpm_name, CommandSpec, LOCAL_TIMEOUT};
use crate::pgp;
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

const REPOS: &str = "/etc/zypp/repos.d";
const RAW: &str = "/var/cache/zypp/raw";
const SOLV: &str = "/var/cache/zypp/solv";
const BATCH: usize = 2000;

pub struct Zypper {
    bin: Option<String>,
    /// Tumbleweed y Slowroll se actualizan enteras (`zypper dup`).
    rolling: bool,
}

/// Repositorio activo: alias (nombre de su carpeta), nombre visible y claves.
#[derive(Debug, PartialEq, Clone)]
pub struct Repo {
    pub alias: String,
    pub name: String,
}

/// Valor de un atributo en una línea de `zypper --xmlout`.
fn attr(line: &str, key: &str) -> Option<String> {
    let at = line.find(&format!(" {key}=\""))? + key.len() + 3;
    let v = &line[at..at + line[at..].find('"')?];
    Some(quick_xml::escape::unescape(v).map(|s| s.into_owned()).unwrap_or_else(|_| v.to_string()))
}

fn native_arch(a: &str) -> bool {
    a == "noarch" || a == std::env::consts::ARCH
}

/// Un paquete de `zypper --xmlout search -s`: (nombre, versión, repositorio).
pub fn parse_solvable(line: &str) -> Option<(String, String, String)> {
    if !line.starts_with("<solvable ") || attr(line, "kind")? != "package" || !native_arch(&attr(line, "arch")?) {
        return None;
    }
    let (name, repo) = (attr(line, "name")?, attr(line, "repository")?);
    // «(System Packages)»: instalado y en ningún repositorio.
    (valid_rpm_name(&name) && !repo.starts_with('(')).then_some((name, attr(line, "edition")?, repo))
}

/// `zypper --xmlout list-updates`. Las descripciones pueden ocupar varias
/// líneas: solo cuentan las etiquetas `<update …>`.
pub fn parse_updates(xml: &str) -> Vec<UpdateInfo> {
    xml.split("<update ")
        .skip(1)
        .filter_map(|t| {
            let tag = format!(" {}", t.split('>').next()?);
            let id = attr(&tag, "name")?;
            (attr(&tag, "kind")? == "package" && valid_rpm_name(&id)).then(|| UpdateInfo {
                source: "zypper".into(),
                name: id.clone(),
                id,
                current: attr(&tag, "edition-old").unwrap_or_default(),
                new: attr(&tag, "edition").unwrap_or_default(),
                ..Default::default()
            })
        })
        .collect()
}

/// Repositorios activos según `zypper --xmlout repos` (en los `.repo`, el
/// nombre puede llevar variables sin resolver: «repo-oss ($releasever)»).
pub fn parse_repos(xml: &str) -> Vec<Repo> {
    xml.split("<repo ")
        .skip(1)
        .filter_map(|t| {
            let tag = format!(" {}", t.split('>').next()?);
            // El alias es el nombre de su carpeta en la caché.
            let alias = attr(&tag, "alias").filter(|a| !a.contains('/') && !a.starts_with('.'))?;
            (attr(&tag, "enabled")? == "1").then(|| Repo { name: attr(&tag, "name").unwrap_or_else(|| alias.clone()), alias })
        })
        .collect()
}

/// Repositorios que no comprueban firmas. zypper las exige si nadie dice lo
/// contrario: valida el índice del repositorio (que lleva el hash de cada
/// paquete) o, si no está firmado, cada paquete.
pub fn gpgcheck_problems(main_conf: &str, repo_files: &[(String, String)]) -> Vec<String> {
    let main = parse_ini(main_conf).into_iter().find(|(s, _)| s == "main").map(|(_, kv)| kv).unwrap_or_default();
    let get = |kv: &HashMap<String, String>, k: &str| kv.get(k).and_then(|v| truthy(v));
    let mut p = vec![];
    if get(&main, "gpgcheck") == Some(false) {
        p.push(tr!("zypp.conf tiene gpgcheck desactivado."));
    }
    for (file, text) in repo_files {
        for (sec, kv) in parse_ini(text) {
            if sec.is_empty() || get(&kv, "enabled") == Some(false) {
                continue;
            }
            let of = |k: &str| get(&kv, k).or_else(|| get(&main, k));
            // Sin comprobar el índice, tiene que comprobar los paquetes.
            let index_off = of("repo_gpgcheck") == Some(false) && of("pkg_gpgcheck") != Some(true);
            if get(&kv, "gpgcheck") == Some(false) || index_off {
                p.push(tr!("El repositorio «{sec}» ({file}) tiene gpgcheck=0: no se verifican las firmas.", sec = sec, file = file));
            }
        }
    }
    p
}

/// Tamaño (descarga, instalado) de un paquete en `primary.xml`.
pub fn sizes_in_primary(r: impl BufRead, name: &str, edition: &str) -> Option<(u64, u64)> {
    let want = format!("<name>{name}</name>");
    let (mut inside, mut right) = (false, false);
    for l in r.lines() {
        let l = l.ok()?;
        let l = l.trim();
        if l == want {
            (inside, right) = (true, false);
        } else if inside {
            if l.starts_with("<version ") {
                right = format!("{}-{}", attr(l, "ver")?, attr(l, "rel")?) == edition.rsplit(':').next().unwrap_or(edition);
            } else if l.starts_with("<size ") && right {
                return Some((attr(l, "package")?.parse().ok()?, attr(l, "installed")?.parse().ok()?));
            } else if l == "</package>" {
                inside = false;
            }
        }
    }
    None
}

/// Si otro programa está instalando, se espera (hasta cinco minutos).
fn root_zypper(bin: &str, args: &[&str]) -> CommandSpec {
    let mut c = CommandSpec::new(bin, &["--non-interactive"]).root();
    c.args.extend(args.iter().map(|a| a.to_string()));
    c.root_env = vec![("ZYPP_LOCK_TIMEOUT", "300")];
    c
}
pub fn build_install(bin: &str, pkg: &str) -> CommandSpec {
    // --name: el texto es un nombre de paquete y no una «capacidad».
    root_zypper(bin, &["install", "--name", pkg])
}

/// Un .rpm suelto: zypper se niega si no está firmado con una clave conocida.
pub fn build_local_install(bin: &str, path: &str) -> CommandSpec {
    root_zypper(bin, &["install", path])
}

/// Solo para la pestaña GitHub, tras aceptar el aviso.
pub fn build_unsigned_install(bin: &str, path: &str) -> CommandSpec {
    root_zypper(bin, &["install", "--allow-unsigned-rpm", path])
}

fn bad_name(id: &str) -> String {
    tr!("Nombre de paquete no válido: {id}", id = id)
}

impl Zypper {
    pub fn new() -> Self {
        let osr = crate::distro::os_release();
        let id = osr.get("ID").map(String::as_str).unwrap_or_default();
        Zypper { bin: system_bin("zypper"), rolling: id.contains("tumbleweed") || id.contains("slowroll") }
    }

    fn bin(&self) -> Result<String, String> {
        self.bin.clone().ok_or_else(|| tr!("zypper no está instalado"))
    }

    pub fn local_install_step(&self, path: &str) -> Result<CommandSpec, String> {
        Ok(build_local_install(&self.bin()?, path))
    }

    fn repo_files() -> Vec<(String, String)> {
        let mut v: Vec<_> = std::fs::read_dir(REPOS)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "repo"))
            .map(|p| (p.display().to_string(), std::fs::read_to_string(&p).unwrap_or_default()))
            .collect();
        v.sort();
        v
    }

    fn repos(&self) -> Vec<Repo> {
        let spec = self.bin.clone().map(|b| CommandSpec::new(b, &["--xmlout", "--no-refresh", "repos"]));
        spec.and_then(|s| run_capture(&s).ok()).map(|(_, out, _)| parse_repos(&out)).unwrap_or_default()
    }

    /// Archivo de la caché de un repositorio que acaba así.
    fn metadata(alias: &str, end: &str) -> Option<PathBuf> {
        std::fs::read_dir(Path::new(RAW).join(alias).join("repodata")).ok()?.flatten().map(|e| e.path()).find(|p| p.to_string_lossy().ends_with(end))
    }

    /// Fichas de las apps, con sus iconos sacados a la caché de la tienda.
    fn appstream(&self) -> HashMap<String, Component> {
        let mut map = system_appstream(|_| true);
        for repo in self.repos() {
            let Some(xml) = Self::metadata(&repo.alias, "-appdata.xml.gz") else { continue };
            let icons = Self::metadata(&repo.alias, "-appdata-icons.tar.gz").and_then(|p| unpack_icons(&p));
            for mut c in crate::appstream::parse_file(&xml) {
                let Some(p) = c.pkgname.clone() else { continue };
                if c.icon_remote.is_none() {
                    if let Some(dir) = &icons {
                        c.icon_remote = best_icon(dir, &c);
                    }
                }
                map.entry(p).or_insert(c);
            }
        }
        map
    }

    fn rpm(args: &[&str]) -> Result<String, String> {
        let rpm = system_bin("rpm").ok_or_else(|| tr!("rpm no está instalado"))?;
        run_capture(&CommandSpec::new(rpm, args)).map(|(_, o, _)| o)
    }

    fn sizes(&self, entry: &AppEntry) -> Option<(u64, u64)> {
        let repo = self.repos().into_iter().find(|r| Some(&r.name) == entry.repo.as_ref())?;
        let find = |end: &str| Self::metadata(&repo.alias, end).and_then(|p| std::fs::File::open(p).ok()).map(BufReader::new);
        let r: Box<dyn Read> = if let Some(f) = find("-primary.xml.zst") {
            Box::new(ruzstd::decoding::StreamingDecoder::new(f).ok()?)
        } else {
            Box::new(flate2::read::GzDecoder::new(find("-primary.xml.gz")?))
        };
        sizes_in_primary(BufReader::with_capacity(256 * 1024, r), &entry.id, &entry.version)
    }
}

/// Carpeta de la tienda para los iconos de un repositorio de openSUSE, que
/// vienen en un solo archivo. Se vuelven a sacar solo si ha cambiado.
fn unpack_icons(tar: &Path) -> Option<PathBuf> {
    let stamp: String = tar.file_name()?.to_str()?.chars().take(16).filter(char::is_ascii_alphanumeric).collect();
    let root = crate::paths::cache_dir().join("zypp-icons");
    let dir = root.join(&stamp);
    if dir.is_dir() {
        return Some(dir);
    }
    let tmp = root.join(format!("{stamp}.tmp"));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).ok()?;
    let f = flate2::read::GzDecoder::new(std::fs::File::open(tar).ok()?);
    super::pacman::tar_files(f, |name, data| {
        // «128x128/gimp.png»: el nombre que se escribe nunca lleva la ruta de
        // dentro del archivo.
        let mut parts = name.trim_start_matches("./").rsplit('/');
        let (file, size) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        if safe_icon(file) && matches!(size, "128x128" | "64x64" | "48x48") {
            let _ = std::fs::write(tmp.join(format!("{size}-{file}")), data);
        }
    })
    .ok()?;
    std::fs::rename(&tmp, &dir).ok()?;
    Some(dir)
}

fn safe_icon(file: &str) -> bool {
    file.ends_with(".png") && file.len() < 200 && !file.starts_with('.') && file.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'+'))
}

fn best_icon(dir: &Path, c: &Component) -> Option<String> {
    let names: Vec<&String> = c.icons_cached.iter().map(|i| &i.1).filter(|n| safe_icon(n)).collect();
    ["128x128", "64x64", "48x48"].iter().flat_map(|s| names.iter().map(move |n| dir.join(format!("{s}-{n}")))).find(|p| p.is_file()).map(|p| p.to_string_lossy().into_owned())
}

impl Source for Zypper {
    fn kind(&self) -> SourceKind {
        SourceKind::Zypper
    }

    fn available(&self) -> bool {
        self.bin.is_some()
    }

    fn catalog_stamp(&self) -> Option<String> {
        let mut v: Vec<String> = std::fs::read_dir(SOLV)
            .ok()?
            .flatten()
            .filter(|e| e.file_name() != "@System")
            .filter_map(|e| Some(format!("{}:{:?}", e.file_name().to_string_lossy(), e.path().join("solv").metadata().ok()?.modified().ok()?)))
            .collect();
        v.sort();
        (!v.is_empty()).then(|| v.join("|"))
    }

    fn load_catalog(&self) -> Result<Vec<AppEntry>, String> {
        let mut all = vec![];
        self.load_batches(&mut |b| {
            all.extend(b);
            Ok(())
        })?;
        Ok(all)
    }

    fn load_batches(&self, sink: Sink) -> Result<(), String> {
        let bin = self.bin()?;
        // El resumen y la versión salen en dos listados distintos.
        let mut summaries: HashMap<String, String> = HashMap::new();
        let base = ["--xmlout", "--no-refresh", "search", "-t", "package"];
        run_lines(&CommandSpec::new(bin.clone(), &base), LOCAL_TIMEOUT, |l| {
            if let (true, Some(n), Some(s)) = (l.starts_with("<solvable "), attr(l, "name"), attr(l, "summary")) {
                summaries.insert(n, s);
            }
        })?;
        let apps = self.appstream();
        let mut seen = HashSet::new();
        let mut batch: Vec<AppEntry> = vec![];
        let mut failed = None;
        let (code, err) = run_lines(&CommandSpec::new(bin, &base).arg("-s"), LOCAL_TIMEOUT, |l| {
            let Some((id, version, repo)) = parse_solvable(l) else { return };
            // La primera de cada nombre es la más nueva.
            if failed.is_some() || !seen.insert(id.clone()) {
                return;
            }
            let mut e = AppEntry {
                source: "zypper".into(),
                name: id.clone(),
                keywords: id.clone(),
                summary: summaries.remove(&id).unwrap_or_default(),
                version,
                repo: Some(repo),
                ..Default::default()
            };
            if let Some(c) = apps.get(&id) {
                e.id = id.clone();
                enrich(&mut e, c);
            }
            e.id = id;
            batch.push(e);
            if batch.len() >= BATCH {
                failed = sink(std::mem::take(&mut batch)).err();
            }
        })?;
        if let Some(e) = failed {
            return Err(e);
        }
        if code != 0 && seen.is_empty() {
            return Err(if err.trim().is_empty() { tr!("zypper no tiene listas de paquetes. Ejecuta «sudo zypper refresh» y vuelve a intentarlo.") } else { err });
        }
        sink(batch)
    }

    fn installed(&self) -> Result<Vec<InstalledApp>, String> {
        let auto = std::fs::read_to_string("/var/lib/zypp/AutoInstalled").unwrap_or_default();
        let out = Self::rpm(&["-qa", "--qf", "%{NAME}\t%{EVR}\t%{SIZE}\t%{SUMMARY}\n"])?;
        Ok(parse_installed(&out, &auto))
    }

    fn updates(&self) -> Result<(Vec<UpdateInfo>, Vec<String>), String> {
        let (code, out, err) = run_capture(&CommandSpec::new(self.bin()?, &["--xmlout", "--no-refresh", "list-updates"]))?;
        if code != 0 {
            return Err(err);
        }
        Ok((parse_updates(&out), vec![tr!("zypper actualiza sus listas al pulsar «Actualizar todo».")]))
    }

    fn verify(&self) -> VerifyReport {
        let conf = ["/etc/zypp/zypp.conf", "/usr/etc/zypp/zypp.conf"].iter().find_map(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        let mut problems = gpgcheck_problems(&conf, &Self::repo_files());
        if !Path::new(crate::exec::PKEXEC).exists() {
            problems.push(tr!("No está pkexec (polkit): no se pueden pedir permisos de administrador."));
        }
        VerifyReport::from_problems(problems, vec![tr!("zypper verifica la firma GPG de cada repositorio y el hash de cada paquete.")])
    }

    fn detail(&self, entry: &AppEntry) -> Result<AppDetail, String> {
        let mut d = native_detail(entry, &SourceKind::Zypper.label());
        if let Some((dl, inst)) = self.sizes(entry) {
            (d.download_size, d.installed_size) = (Some(dl), Some(inst));
        }
        d.installed_version = rpm_version(&entry.id);
        Ok(d)
    }

    fn plan_install(&self, entry: &AppEntry, opts: &ActionOptions) -> Result<InstallPlan, String> {
        let name = entry.repo.clone().unwrap_or_default();
        let repo = self.repos().into_iter().find(|r| r.name == name).ok_or_else(|| tr!("Repositorio no reconocido: {repo}", repo = name))?;
        let sizes = self.sizes(entry);
        // La clave con la que está firmado el índice que ya se ha comprobado.
        let keys = std::fs::read_to_string(Path::new(RAW).join(&repo.alias).join("repodata/repomd.xml.asc"))
            .ok()
            .and_then(|t| pgp::signature_issuer(&pgp::dearmor(&t)?))
            .map(|k| pgp::pretty(&k))
            .into_iter()
            .collect();
        Ok(InstallPlan {
            source: "zypper".into(),
            source_label: SourceKind::Zypper.label(),
            id: entry.id.clone(),
            name: entry.name.clone(),
            version: entry.version.clone(),
            origin: tr!("Repositorio «{repo}»", repo = name),
            origin_url: None,
            signing: SigningInfo { method: tr!("Repositorio firmado con GPG (lo verifica zypper)"), keys, detail: None },
            download_size: sizes.map(|s| s.0),
            installed_size: sizes.map(|s| s.1),
            packages: vec![PlanPackage { name: entry.id.clone(), version: entry.version.clone(), size: sizes.map(|s| s.0), repo: Some(name) }],
            permissions: vec![],
            warnings: vec![tr!("zypper resolverá las dependencias al instalar; se verán en el registro de la tarea.")],
            commands: self.install_steps(entry, opts)?.iter().map(|c| c.argv()).collect(),
            needs_root: true,
            scope: None,
        })
    }

    fn install_steps(&self, entry: &AppEntry, _: &ActionOptions) -> Result<Vec<CommandSpec>, String> {
        if !valid_rpm_name(&entry.id) {
            return Err(bad_name(&entry.id));
        }
        Ok(vec![build_install(&self.bin()?, &entry.id)])
    }

    fn remove_steps(&self, id: &str, _: &ActionOptions) -> Result<Vec<CommandSpec>, String> {
        if !valid_rpm_name(id) {
            return Err(bad_name(id));
        }
        Ok(vec![root_zypper(&self.bin()?, &["remove", "--clean-deps", "--name", id])])
    }

    fn repair_steps(&self, id: &str, _: &ActionOptions) -> Result<Vec<CommandSpec>, String> {
        if !valid_rpm_name(id) {
            return Err(bad_name(id));
        }
        let rows = Self::rpm(&["-qa", "--qf", "%{NAME}\t%{SOURCERPM}\t%{EVR}\n"])?;
        let c = root_zypper(&self.bin()?, &["install", "--force", "--name"]);
        Ok(vec![same_build(id, &rows, valid_rpm_name).into_iter().fold(c, |c, p| c.arg(p))])
    }

    fn update_steps(&self, id: Option<&str>, _: &ActionOptions) -> Result<Vec<CommandSpec>, String> {
        let b = self.bin()?;
        match id {
            None => Ok(vec![root_zypper(&b, &[if self.rolling { "dist-upgrade" } else { "update" }])]),
            Some(_) if self.rolling => Err(tr!("En esta distro solo se puede actualizar todo junto.")),
            Some(id) if valid_rpm_name(id) => Ok(vec![root_zypper(&b, &["update", id])]),
            Some(id) => Err(bad_name(id)),
        }
    }

    fn update_all_only(&self) -> bool {
        self.rolling
    }

    fn desktop_files(&self, ids: &[String]) -> HashMap<String, Vec<PathBuf>> {
        rpm_desktop_files(ids)
    }

    /// 102 y 103: hecho, y conviene reiniciar. 106: hecho, saltándose un
    /// repositorio que no respondía.
    fn succeeded(&self, code: i32) -> bool {
        matches!(code, 0 | 102 | 103 | 106)
    }

    fn tracker(&self) -> Box<dyn Tracker + '_> {
        Box::new(track::ZypperTracker::default())
    }
}

fn rpm_version(id: &str) -> Option<String> {
    if !valid_rpm_name(id) {
        return None;
    }
    let rpm = system_bin("rpm")?;
    let (code, out, _) = run_capture(&CommandSpec::new(rpm, &["-q", "--qf", "%{EVR}\n", id])).ok()?;
    (code == 0).then(|| out.lines().next().map(str::to_string)).flatten()
}

/// Lo instalado a propósito: todo menos lo que zypper trajo como dependencia.
pub fn parse_installed(rows: &str, auto: &str) -> Vec<InstalledApp> {
    let auto: HashSet<&str> = auto.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
    let mut seen = HashSet::new();
    rows.lines()
        .filter_map(|l| {
            let t: Vec<&str> = l.split('\t').collect();
            let [id, version, size, summary] = t[..] else { return None };
            (valid_rpm_name(id) && id != "gpg-pubkey" && !auto.contains(id) && seen.insert(id)).then(|| InstalledApp {
                source: "zypper".into(),
                id: id.into(),
                name: id.into(),
                version: version.into(),
                size: size.parse().ok(),
                scope: None,
                icon: None,
                summary: summary.into(),
                can_open: false,
                eol: None,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listados_reales() {
        let l = r#"<solvable status="not-installed" name="0ad" kind="package" edition="0.28.0-1.7" arch="ARQ" repository="openSUSE-Tumbleweed-Oss"/>"#.replace("ARQ", std::env::consts::ARCH);
        assert_eq!(parse_solvable(&l), Some(("0ad".into(), "0.28.0-1.7".into(), "openSUSE-Tumbleweed-Oss".into())));
        assert_eq!(parse_solvable(&l.replace(std::env::consts::ARCH, "s390x")), None, "otra arquitectura");
        assert_eq!(parse_solvable(&l.replace("openSUSE-Tumbleweed-Oss", "(System Packages)")), None);
        assert_eq!(parse_solvable(&l.replace("0ad", "--force")), None);
        assert_eq!(attr(r#"<solvable name="x" summary="Tom &amp; Jerry"/>"#, "summary").as_deref(), Some("Tom & Jerry"));
    }

    #[test]
    fn actualizaciones() {
        let x = "<update-list>\n<update kind=\"package\" name=\"patterns-base-fips\" edition=\"2-1.1\" arch=\"x86_64\" edition-old=\"1-5.1\"><summary>FIPS</summary><description>dos\nlíneas &lt;update name=\"falso\"&gt;</description></update><update kind=\"patch\" name=\"p\" edition=\"1\"/></update-list>";
        let u = parse_updates(x);
        assert_eq!(u.len(), 1);
        assert_eq!((u[0].id.as_str(), u[0].current.as_str(), u[0].new.as_str()), ("patterns-base-fips", "1-5.1", "2-1.1"));
    }

    #[test]
    fn firmas() {
        let r = |t: &str| vec![("x.repo".to_string(), t.to_string())];
        // Los de fábrica no dicen nada y zypper exige la firma.
        assert!(gpgcheck_problems("", &r("[repo-oss]\nname=Oss\nenabled=1\n")).is_empty());
        assert_eq!(gpgcheck_problems("", &r("[x]\nenabled=1\ngpgcheck=0\n")).len(), 1);
        assert_eq!(gpgcheck_problems("", &r("[x]\nenabled=1\nrepo_gpgcheck=0\n")).len(), 1);
        assert!(gpgcheck_problems("", &r("[x]\nenabled=1\nrepo_gpgcheck=0\npkg_gpgcheck=1\n")).is_empty());
        assert!(gpgcheck_problems("", &r("[x]\nenabled=0\ngpgcheck=0\n")).is_empty(), "apagado");
        assert_eq!(gpgcheck_problems("[main]\ngpgcheck = off\n", &[]).len(), 1);
    }

    #[test]
    fn instalados_y_repos() {
        let rows = "bash\t5.3-1\t100\tShell\nlibacl1\t2.3\t5\tACL\ngpg-pubkey\t1-2\t0\tkey\n-x\t1\t1\tx\n";
        let v = parse_installed(rows, "# AutoInstalled\n#\nlibacl1\n");
        assert_eq!(v.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["bash"]);
        let r = parse_repos("<stream><repo-list>\n<repo alias=\"openSUSE:repo-oss\" name=\"repo-oss (16.0)\" type=\"rpm-md\" enabled=\"1\" gpgcheck=\"1\">\n<url>x</url></repo>\n<repo alias=\"src\" name=\"s\" enabled=\"0\"/><repo alias=\"../x\" name=\"m\" enabled=\"1\"/></repo-list></stream>");
        assert_eq!(r, [Repo { alias: "openSUSE:repo-oss".into(), name: "repo-oss (16.0)".into() }]);
    }

    #[test]
    fn tamanos() {
        let x = "<package type=\"rpm\">\n  <name>gimp</name>\n  <version epoch=\"0\" ver=\"3.0\" rel=\"1\"/>\n  <size package=\"1\" installed=\"2\" archive=\"3\"/>\n</package>\n<package type=\"rpm\">\n<name>gimp</name>\n<version epoch=\"2\" ver=\"3.2\" rel=\"1.2\"/>\n<size package=\"10\" installed=\"20\" archive=\"30\"/>\n</package>\n";
        assert_eq!(sizes_in_primary(x.as_bytes(), "gimp", "2:3.2-1.2"), Some((10, 20)));
        assert_eq!(sizes_in_primary(x.as_bytes(), "gimp", "9-9"), None);
    }

    #[test]
    fn comandos_fijos() {
        let z = |rolling| Zypper { bin: Some("/usr/bin/zypper".into()), rolling };
        let mk = |id: &str| AppEntry { id: id.into(), ..Default::default() };
        assert_eq!(z(false).install_steps(&mk("gimp"), &Default::default()).unwrap()[0].argv(), ["/usr/bin/pkexec", "/usr/bin/env", "ZYPP_LOCK_TIMEOUT=300", "/usr/bin/zypper", "--non-interactive", "install", "--name", "gimp"]);
        for bad in ["--no-gpg-checks", "gimp;id", "gimp>1", ".x", ""] {
            assert!(z(false).install_steps(&mk(bad), &Default::default()).is_err(), "{bad}");
            assert!(z(false).remove_steps(bad, &Default::default()).is_err(), "{bad}");
            assert!(z(false).update_steps(Some(bad), &Default::default()).is_err(), "{bad}");
        }
        assert!(z(true).update_steps(None, &Default::default()).unwrap()[0].args.contains(&"dist-upgrade".into()));
        assert!(z(true).update_steps(Some("gimp"), &Default::default()).is_err(), "Tumbleweed no admite actualizaciones parciales");
        assert!(z(true).succeeded(102) && !z(true).succeeded(4));
    }

    #[test]
    fn iconos_sin_rutas() {
        assert!(safe_icon("org.gimp.GIMP.png"));
        assert!(!safe_icon("../x.png") && !safe_icon(".png") && !safe_icon("x.svg"));
    }

    /// En un contenedor de openSUSE: lee el catálogo de verdad.
    #[test]
    #[ignore]
    fn en_este_sistema() {
        let z = Zypper::new();
        let v = z.verify();
        println!("VERIFY {} {:?}", v.ok, v.problems);
        let c = z.load_catalog().unwrap();
        let apps = c.iter().filter(|e| e.desktop).count();
        println!("CATALOGO {} apps={} con icono={}", c.len(), apps, c.iter().filter(|e| e.desktop && e.icon.is_some()).count());
        println!("INSTALADOS {}", z.installed().unwrap().len());
        println!("UPDATES {:?}", z.updates().unwrap().0.first());
        let g = c.iter().find(|e| e.id == "gimp").unwrap();
        println!("GIMP {} {:?} {:?}", g.name, g.icon, g.category);
        let p = z.plan_install(g, &Default::default()).unwrap();
        println!("PLAN {:?} {:?} {:?} {:?} {:?}", p.origin, p.download_size, p.installed_size, p.signing.keys, p.commands);
        assert!(apps > 100);
    }
}
