//! Repositorios oficiales de la familia Arch (Arch, CachyOS, EndeavourOS,
//! Manjaro...). Lee las bases sync directamente (sin root) y usa pacman con
//! argumentos fijos para todo lo demás.

use super::*;
use crate::exec::{self, run_capture, system_bin, valid_pacman_name, valid_repo_name, CommandSpec};
use crate::pgp;
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};

pub struct Pacman {
    bin: Option<String>,
    conf: Option<String>,
    db_path: PathBuf,
    repos: Vec<String>,
    /// Carpetas de caché de paquetes (para medir las descargas).
    cache_dirs: Vec<PathBuf>,
}

/// Bloque `desc` de una base de pacman: %CLAVE% -> líneas.
pub type Desc = HashMap<String, Vec<String>>;

pub fn parse_desc(text: &str) -> Desc {
    let mut map: Desc = HashMap::new();
    let mut key: Option<String> = None;
    for line in text.lines() {
        if line.len() > 2 && line.starts_with('%') && line.ends_with('%') {
            key = Some(line[1..line.len() - 1].to_string());
            map.entry(key.clone().unwrap()).or_default();
        } else if line.is_empty() {
            key = None;
        } else if let Some(k) = &key {
            map.get_mut(k).unwrap().push(line.to_string());
        }
    }
    map
}

fn first(d: &Desc, k: &str) -> String {
    d.get(k).and_then(|v| v.first()).cloned().unwrap_or_default()
}

/// Contenido de cada archivo `*/desc` de un tar.
pub fn tar_descs(r: impl Read, mut on_desc: impl FnMut(&str)) -> Result<(), String> {
    tar_files(r, |name, data| {
        if name.ends_with("/desc") {
            on_desc(&String::from_utf8_lossy(data));
        }
    })
}

/// Lector mínimo de tar (ustar/GNU): entrega nombre y contenido de cada
/// archivo normal. No escribe nada en disco.
pub fn tar_files(mut r: impl Read, mut on_file: impl FnMut(&str, &[u8])) -> Result<(), String> {
    let mut hdr = [0u8; 512];
    let mut long_name: Option<String> = None;
    loop {
        if r.read_exact(&mut hdr).is_err() {
            return Ok(());
        }
        if hdr.iter().all(|&b| b == 0) {
            return Ok(());
        }
        let cstr = |b: &[u8]| {
            let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
            String::from_utf8_lossy(&b[..end]).into_owned()
        };
        let size_str = cstr(&hdr[124..136]);
        let size = usize::from_str_radix(size_str.trim(), 8).map_err(|_| "tar corrupto".to_string())?;
        let typeflag = hdr[156];
        let mut name = cstr(&hdr[0..100]);
        let prefix = cstr(&hdr[345..500]);
        if &hdr[257..262] == b"ustar" && !prefix.is_empty() {
            name = format!("{prefix}/{name}");
        }
        if let Some(n) = long_name.take() {
            name = n;
        }
        if size > 64 * 1024 * 1024 {
            return Err(tr!("entrada de tar demasiado grande"));
        }
        let padded = size.div_ceil(512) * 512;
        let mut data = vec![0u8; padded];
        r.read_exact(&mut data).map_err(|e| e.to_string())?;
        data.truncate(size);
        match typeflag {
            b'L' => long_name = Some(cstr(&data)),
            b'0' | 0 => on_file(&name, &data),
            _ => {}
        }
    }
}

/// Recorre una base sync (gzip o tar plano).
pub fn read_sync_db(path: &Path, on_desc: impl FnMut(&str)) -> Result<(), String> {
    let mut f = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut magic = [0u8; 4];
    let n = f.read(&mut magic).map_err(|e| e.to_string())?;
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    match &magic[..n.min(4)] {
        [0x1f, 0x8b, ..] => tar_descs(flate2::read::GzDecoder::new(f), on_desc),
        [0x28, 0xb5, 0x2f, 0xfd] => {
            let dec = ruzstd::decoding::StreamingDecoder::new(std::io::BufReader::new(f)).map_err(|e| format!("zstd: {e}"))?;
            tar_descs(dec, on_desc)
        }
        _ => tar_descs(f, on_desc),
    }
}

/// Interpreta las líneas `SigLevel = X` de pacman-conf. Devuelve problemas.
pub fn siglevel_problems(repo: &str, levels: &[String]) -> Vec<String> {
    let mut p = Vec::new();
    let set: HashSet<&str> = levels.iter().map(|s| s.as_str()).collect();
    for bad in ["Never", "PackageNever", "Optional", "PackageOptional", "TrustAll", "PackageTrustAll"] {
        if set.contains(bad) {
            p.push(tr!("El repositorio «{repo}» tiene SigLevel = {bad}: permite paquetes sin firma o con firmas no confiables.", repo = repo, bad = bad));
        }
    }
    if !levels.is_empty() && !set.contains("Required") && !set.contains("PackageRequired") {
        p.push(tr!("El repositorio «{repo}» no exige firmas en los paquetes (falta PackageRequired).", repo = repo));
    }
    p
}

fn conf_values(text: &str, key: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| l.split_once('='))
        .filter(|(k, _)| k.trim() == key)
        .map(|(_, v)| v.trim().to_string())
        .collect()
}

impl Pacman {
    /// Problema de configuración para instalar paquetes sueltos (pacman -U):
    /// LocalFileSigLevel no debe saltarse ni aceptar cualquier clave.
    pub fn local_siglevel_problem(&self) -> Option<String> {
        let Some(conf) = &self.conf else { return Some(tr!("No se encontró pacman-conf para comprobar cómo se verifican los paquetes sueltos.")) };
        let Ok((0, out, _)) = run_capture(&CommandSpec::new(conf.clone(), &[])) else {
            return Some(tr!("No se pudo leer la configuración de pacman."));
        };
        let lv = conf_values(&out, "LocalFileSigLevel");
        lv.iter()
            .find(|v| matches!(v.as_str(), "Never" | "PackageNever" | "TrustAll" | "PackageTrustAll"))
            .map(|v| tr!("Tu pacman.conf tiene LocalFileSigLevel = {v}: pacman no comprobaría bien la firma, así que no se instala.", v = v))
    }

    /// pacman -U de un paquete suelto (pacman comprueba su .sig).
    pub fn local_install_step(&self, path: &str) -> Result<CommandSpec, String> {
        Ok(build_local_install(&self.bin()?, path))
    }
}

pub fn build_local_install(bin: &str, path: &str) -> CommandSpec {
    CommandSpec::new(bin, &["-U", "--noconfirm", "--noprogressbar", "--", path]).root()
}

/// Salida de checkupdates / pacman -Qu: "nombre viejo -> nuevo".
pub fn parse_updates(text: &str) -> Vec<(String, String, String)> {
    text.lines()
        .filter_map(|l| {
            let t: Vec<&str> = l.split_whitespace().collect();
            match t.as_slice() {
                [n, old, "->", new, ..] if valid_pacman_name(n) => Some((n.to_string(), old.to_string(), new.to_string())),
                _ => None,
            }
        })
        .collect()
}

/// Salida de `pacman -Sp --print-format '%r\t%n\t%v\t%s'`.
pub fn parse_print_format(text: &str) -> Vec<PlanPackage> {
    text.lines()
        .filter_map(|l| {
            let t: Vec<&str> = l.split('\t').collect();
            if t.len() == 4 && valid_pacman_name(t[1]) {
                Some(PlanPackage {
                    repo: Some(t[0].to_string()),
                    name: t[1].to_string(),
                    version: t[2].to_string(),
                    size: t[3].trim().parse().ok(),
                })
            } else {
                None
            }
        })
        .collect()
}

impl Default for Pacman {
    fn default() -> Self {
        Self::new()
    }
}

impl Pacman {
    pub fn new() -> Self {
        let bin = system_bin("pacman");
        let conf = system_bin("pacman-conf");
        let mut db_path = PathBuf::from("/var/lib/pacman");
        let mut repos = Vec::new();
        if let Some(c) = &conf {
            if let Ok((0, out, _)) = run_capture(&CommandSpec::new(c.clone(), &["DBPath"])) {
                let p = out.trim();
                if p.starts_with('/') {
                    db_path = PathBuf::from(p);
                }
            }
            if let Ok((0, out, _)) = run_capture(&CommandSpec::new(c.clone(), &["--repo-list"])) {
                repos = out.lines().map(|l| l.trim().to_string()).filter(|r| valid_repo_name(r)).collect();
            }
        }
        let mut cache_dirs: Vec<PathBuf> = conf
            .as_ref()
            .and_then(|c| run_capture(&CommandSpec::new(c.clone(), &["CacheDir"])).ok())
            .filter(|(code, _, _)| *code == 0)
            .map(|(_, out, _)| out.lines().map(|l| l.trim()).filter(|l| l.starts_with('/')).map(PathBuf::from).collect())
            .unwrap_or_default();
        if cache_dirs.is_empty() {
            cache_dirs.push(PathBuf::from("/var/cache/pacman/pkg"));
        }
        Pacman { bin, conf, db_path, repos, cache_dirs }
    }

    fn sync_db(&self, repo: &str) -> PathBuf {
        self.db_path.join("sync").join(format!("{repo}.db"))
    }

    /// Tamaño de descarga de cada paquete, según las bases de los repos.
    fn sizes(&self, names: &[String]) -> HashMap<String, u64> {
        let want: HashSet<&str> = names.iter().map(String::as_str).collect();
        let mut map = HashMap::new();
        for repo in &self.repos {
            let _ = read_sync_db(&self.sync_db(repo), |t| {
                // El primer repo que lo tiene es el que usa pacman.
                let name = t.strip_prefix("%FILENAME%").and_then(|_| t.split("%NAME%\n").nth(1)).and_then(|r| r.lines().next()).unwrap_or("");
                if want.contains(name) && !map.contains_key(name) {
                    if let Ok(size) = first(&parse_desc(t), "CSIZE").parse() {
                        map.insert(name.to_string(), size);
                    }
                }
            });
        }
        map
    }

    /// Busca el desc de un paquete en un repo concreto.
    fn find_desc(&self, repo: &str, name: &str) -> Option<Desc> {
        let mut found = None;
        let _ = read_sync_db(&self.sync_db(repo), |t| {
            if found.is_none() {
                let d = parse_desc(t);
                if first(&d, "NAME") == name {
                    found = Some(d);
                }
            }
        });
        found
    }

    fn local_descs(&self) -> Vec<Desc> {
        let mut out = Vec::new();
        let Ok(rd) = std::fs::read_dir(self.db_path.join("local")) else { return out };
        for e in rd.flatten() {
            if let Ok(t) = std::fs::read_to_string(e.path().join("desc")) {
                out.push(parse_desc(&t));
            }
        }
        out
    }

    /// `.desktop` de los paquetes instalados pedidos (lista `files` de la base
    /// local de pacman).
    fn local_desktop_files(&self, ids: &[String]) -> HashMap<String, Vec<PathBuf>> {
        let want: HashSet<&str> = ids.iter().map(|s| s.as_str()).collect();
        let mut out = HashMap::new();
        let Ok(rd) = std::fs::read_dir(self.db_path.join("local")) else { return out };
        for e in rd.flatten() {
            // La carpeta se llama `nombre-versión-revisión`: no hace falta leer nada.
            let dir = e.file_name();
            let Some(name) = dir.to_str().and_then(|d| d.rsplitn(3, '-').nth(2)).filter(|n| want.contains(n)) else { continue };
            if let Ok(files) = std::fs::read_to_string(e.path().join("files")) {
                let v = desktop_paths(files.lines());
                if !v.is_empty() {
                    out.insert(name.to_string(), v);
                }
            }
        }
        out
    }

    fn first_server(&self, repo: &str) -> Option<String> {
        let c = self.conf.as_ref()?;
        let (code, out, _) = run_capture(&CommandSpec::new(c.clone(), &[&format!("--repo={repo}"), "Server"])).ok()?;
        (code == 0).then(|| out.lines().next().map(|s| s.trim().to_string())).flatten()
    }

    fn bin(&self) -> Result<String, String> {
        self.bin.clone().ok_or_else(|| tr!("pacman no está instalado"))
    }

    fn target_repo(&self, entry: &AppEntry) -> Result<String, String> {
        let repo = entry.repo.clone().unwrap_or_default();
        if !valid_repo_name(&repo) || !self.repos.contains(&repo) {
            return Err(tr!("Repositorio no reconocido: {repo}", repo = repo));
        }
        if !valid_pacman_name(&entry.id) {
            return Err(tr!("Nombre de paquete no válido: {a}", a = entry.id));
        }
        Ok(repo)
    }
}

impl Source for Pacman {
    fn kind(&self) -> SourceKind {
        SourceKind::Pacman
    }

    fn available(&self) -> bool {
        self.bin.is_some() && !self.repos.is_empty()
    }

    fn catalog_stamp(&self) -> Option<String> {
        let mut parts = vec![];
        for r in &self.repos {
            let m = std::fs::metadata(self.sync_db(r)).and_then(|m| m.modified()).ok()?;
            parts.push(format!("{r}:{:?}", m));
        }
        // La versión de AppStream también cuenta.
        for f in crate::appstream::system_catalog_files() {
            if let Ok(m) = std::fs::metadata(&f).and_then(|m| m.modified()) {
                parts.push(format!("{}:{:?}", f.display(), m));
            }
        }
        Some(parts.join("|"))
    }

    fn load_catalog(&self) -> Result<Vec<AppEntry>, String> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        // El orden de --repo-list es la prioridad de pacman: gana el primero.
        for repo in &self.repos {
            let res = read_sync_db(&self.sync_db(repo), |t| {
                let d = parse_desc(t);
                let name = first(&d, "NAME");
                if !valid_pacman_name(&name) || !seen.insert(name.clone()) {
                    return;
                }
                out.push(AppEntry {
                    source: "pacman".into(),
                    id: name.clone(),
                    name: name.clone(),
                    summary: first(&d, "DESC"),
                    version: first(&d, "VERSION"),
                    repo: Some(repo.clone()),
                    keywords: name,
                    ..Default::default()
                });
            });
            if let Err(e) = res {
                crate::note!("[pacman] {repo}: {e}");
            }
        }
        let asmap = system_appstream(|_| true);
        for e in out.iter_mut() {
            if let Some(c) = asmap.get(&e.id) {
                enrich(e, c);
            }
        }
        Ok(out)
    }

    fn installed(&self) -> Result<Vec<InstalledApp>, String> {
        Ok(self
            .local_descs()
            .into_iter()
            .filter(|d| matches!(first(d, "REASON").as_str(), "" | "0"))
            .map(|d| InstalledApp {
                source: "pacman".into(),
                id: first(&d, "NAME"),
                name: first(&d, "NAME"),
                version: first(&d, "VERSION"),
                size: first(&d, "SIZE").parse().ok(),
                scope: None,
                icon: None,
                summary: first(&d, "DESC"),
                can_open: false,
                eol: None,
            })
            .filter(|a| valid_pacman_name(&a.id))
            .collect())
    }

    fn updates(&self) -> Result<(Vec<UpdateInfo>, Vec<String>), String> {
        let mut notes = vec![];
        let text = if let Some(cu) = system_bin("checkupdates") {
            // checkupdates sincroniza en una copia temporal: no toca el sistema.
            let (code, out, err) = crate::exec::run_capture_for(&CommandSpec::new(cu, &["--nocolor"]), crate::exec::NETWORK_TIMEOUT)?;
            match code {
                0 | 2 => out,
                _ => return Err(tr!("checkupdates falló: {a}", a = err.trim())),
            }
        } else {
            notes.push(tr!("Instala pacman-contrib para consultar actualizaciones con bases recién sincronizadas; se usan las bases locales (pueden estar desactualizadas)."));
            let (_, out, _) = run_capture(&CommandSpec::new(self.bin()?, &["-Qu"]))?;
            out
        };
        Ok((
            parse_updates(&text)
                .into_iter()
                .map(|(n, old, new)| UpdateInfo { source: "pacman".into(), name: n.clone(), id: n, current: old, new, ..Default::default() })
                .collect(),
            notes,
        ))
    }

    fn updates_sized(&self) -> Result<super::SizedUpdates, String> {
        let (mut ups, notes) = self.updates()?;
        if ups.is_empty() {
            return Ok((ups, notes, None));
        }
        // checkupdates deja su copia de las bases recién sincronizadas en
        // /tmp/checkup-db-<uid>; con ella pacman dice qué descargaría (sin
        // root ni tocar nada: -p solo imprime).
        let total = checkup_db().and_then(|db| {
            let spec = CommandSpec::new(self.bin().ok()?, &["-Sup", "--print-format", "%r\t%n\t%v\t%s", "--dbpath", &db]);
            let (code, out, _) = run_capture(&spec).ok()?;
            (code == 0).then(|| parse_print_format(&out))
        });
        let total = total.map(|pkgs| {
            for u in ups.iter_mut() {
                u.size = pkgs.iter().find(|p| p.name == u.id).and_then(|p| p.size);
            }
            pkgs.iter().filter_map(|p| p.size).sum::<u64>()
        });
        Ok((ups, notes, total.filter(|t| *t > 0)))
    }

    fn verify(&self) -> VerifyReport {
        let mut problems = vec![];
        let mut notes = vec![];
        let Some(conf) = &self.conf else {
            return VerifyReport::from_problems(vec![tr!("No se encontró pacman-conf para comprobar la configuración de firmas.")], vec![]);
        };
        let global = match run_capture(&CommandSpec::new(conf.clone(), &[])) {
            Ok((0, out, _)) => conf_values(&out, "SigLevel"),
            _ => {
                return VerifyReport::from_problems(vec![tr!("No se pudo leer la configuración de pacman.")], vec![]);
            }
        };
        if global.is_empty() {
            notes.push(tr!("SigLevel global no definido: pacman usa su valor por defecto (Required)."));
        }
        problems.extend(siglevel_problems("[options]", &global));
        for r in &self.repos {
            if let Ok((0, out, _)) = run_capture(&CommandSpec::new(conf.clone(), &[&format!("--repo={r}")])) {
                let lv = conf_values(&out, "SigLevel");
                if !lv.is_empty() {
                    problems.extend(siglevel_problems(r, &lv));
                }
            }
        }
        if !Path::new(exec::PKEXEC).exists() {
            problems.push(tr!("No está pkexec (polkit): no se pueden pedir permisos de administrador."));
        }
        notes.push(tr!("pacman verifica la firma OpenPGP de cada paquete con el keyring del sistema."));
        VerifyReport::from_problems(problems, notes)
    }

    fn desktop_files(&self, ids: &[String]) -> HashMap<String, Vec<PathBuf>> {
        self.local_desktop_files(ids)
    }

    fn detail(&self, entry: &AppEntry) -> Result<AppDetail, String> {
        let mut d = native_detail(entry, &SourceKind::Pacman.label());
        if let Some(repo) = &entry.repo {
            if let Some(desc) = self.find_desc(repo, &entry.id) {
                d.download_size = first(&desc, "CSIZE").parse().ok();
                d.installed_size = first(&desc, "ISIZE").parse().ok();
                if d.homepage.is_none() {
                    let u = first(&desc, "URL");
                    if u.starts_with("https://") {
                        d.homepage = Some(u);
                    }
                }
                if d.license.is_none() {
                    d.license = desc.get("LICENSE").map(|v| v.join(", "));
                }
                if d.developer.is_none() {
                    d.developer = Some(first(&desc, "PACKAGER")).filter(|s| !s.is_empty());
                }
            }
        }
        d.installed_version = self
            .local_descs()
            .into_iter()
            .find(|l| first(l, "NAME") == entry.id)
            .map(|l| first(&l, "VERSION"));
        Ok(d)
    }

    fn plan_install(&self, entry: &AppEntry, opts: &ActionOptions) -> Result<InstallPlan, String> {
        let repo = self.target_repo(entry)?;
        let target = format!("{repo}/{}", entry.id);
        let spec = CommandSpec::new(
            self.bin()?,
            &["-Sp", "--needed", "--noconfirm", "--print-format", "%r\t%n\t%v\t%s", "--", &target],
        );
        let (code, out, err) = run_capture(&spec)?;
        if code != 0 {
            return Err(tr!("pacman no puede resolver la instalación: {a}", a = err.trim()));
        }
        let packages = parse_print_format(&out);
        let desc = self.find_desc(&repo, &entry.id);
        let mut signing = SigningInfo { method: tr!("Firma OpenPGP del paquete (verificada por pacman con el keyring del sistema)"), ..Default::default() };
        let mut warnings = vec![];
        if let Some(d) = &desc {
            match pgp::signature_issuer_b64(&first(d, "PGPSIG")) {
                Some(k) => signing.keys.push(pgp::pretty(&k)),
                None => warnings.push(tr!("La base no incluye la firma del paquete; pacman la descargará y verificará (.sig) antes de instalar.")),
            }
            let packager = first(d, "PACKAGER");
            if !packager.is_empty() {
                signing.detail = Some(format!("Empaquetador: {packager}"));
            }
        }
        if let Ok(m) = std::fs::metadata(self.sync_db(&repo)).and_then(|m| m.modified()) {
            if m.elapsed().map(|e| e.as_secs() > 7 * 86400).unwrap_or(false) {
                warnings.push(tr!("Las bases de paquetes tienen más de 7 días. Si la descarga falla, actualiza el sistema primero (Actualizaciones → Actualizar todo)."));
            }
        }
        if packages.is_empty() {
            warnings.push(tr!("El paquete ya está instalado y al día."));
        }
        Ok(InstallPlan {
            source: "pacman".into(),
            source_label: SourceKind::Pacman.label(),
            id: entry.id.clone(),
            name: entry.name.clone(),
            version: entry.version.clone(),
            origin: tr!("Repositorio «{repo}»", repo = repo),
            origin_url: self.first_server(&repo),
            signing,
            download_size: Some(packages.iter().filter_map(|p| p.size).sum()),
            installed_size: desc.as_ref().and_then(|d| first(d, "ISIZE").parse().ok()),
            packages,
            permissions: vec![],
            warnings,
            commands: self.install_steps(entry, opts)?.iter().map(|c| c.argv()).collect(),
            needs_root: true,
            scope: None,
        })
    }

    fn install_steps(&self, entry: &AppEntry, _: &ActionOptions) -> Result<Vec<CommandSpec>, String> {
        let repo = self.target_repo(entry)?;
        let target = format!("{repo}/{}", entry.id);
        Ok(vec![build_install(&self.bin()?, &target)])
    }

    fn remove_steps(&self, id: &str, _: &ActionOptions) -> Result<Vec<CommandSpec>, String> {
        if !valid_pacman_name(id) {
            return Err(tr!("Nombre de paquete no válido: {id}", id = id));
        }
        Ok(vec![build_remove(&self.bin()?, id)])
    }

    /// Solo si la versión instalada es la del repositorio: con otra más nueva,
    /// `pacman -S` la subiría a ella sola (una actualización parcial).
    fn repair_steps(&self, id: &str, _: &ActionOptions) -> Result<Vec<CommandSpec>, String> {
        if !valid_pacman_name(id) {
            return Err(tr!("Nombre de paquete no válido: {id}", id = id));
        }
        let (repo, desc) = self.repos.iter().find_map(|r| Some((r, self.find_desc(r, id)?))).ok_or_else(|| tr!("«{id}» no está en los repositorios (es del AUR o se instaló a mano): no se puede volver a descargar desde aquí.", id = id))?;
        let here = self.installed()?.into_iter().find(|a| a.id == id).map(|a| a.version).ok_or_else(|| tr!("«{id}» no figura como instalado.", id = id))?;
        let there = first(&desc, "VERSION");
        if here != there {
            return Err(tr!("Hay otra versión en los repositorios ({v}). Actualiza el sistema: al hacerlo también se reponen sus archivos.", v = there));
        }
        let rows: String = self.local_descs().iter().map(|d| format!("{}\t{}\t{}\n", first(d, "NAME"), first(d, "BASE"), first(d, "VERSION"))).collect();
        let pkgs = same_build(id, &rows, valid_pacman_name);
        // Los que siguen en el repositorio con esa misma versión.
        let mut same = HashSet::new();
        let _ = read_sync_db(&self.sync_db(repo), |t| {
            let d = parse_desc(t);
            if first(&d, "VERSION") == here {
                same.insert(first(&d, "NAME"));
            }
        });
        let targets: Vec<String> = pkgs
            .into_iter()
            .filter(|n| n == id || same.contains(n))
            .map(|n| format!("{repo}/{n}"))
            .collect();
        Ok(vec![build_repair(&self.bin()?, &targets)])
    }

    fn update_steps(&self, id: Option<&str>, _: &ActionOptions) -> Result<Vec<CommandSpec>, String> {
        if id.is_some() {
            return Err(tr!("En Arch no se admiten actualizaciones parciales: se actualiza todo el sistema a la vez."));
        }
        Ok(vec![build_upgrade_all(&self.bin()?)])
    }

    fn update_all_only(&self) -> bool {
        true
    }

    fn tracker(&self) -> Box<dyn Tracker + '_> {
        let parallel = self
            .conf
            .as_ref()
            .and_then(|c| run_capture(&CommandSpec::new(c.clone(), &["ParallelDownloads"])).ok())
            .and_then(|(_, out, _)| out.trim().parse().ok())
            .unwrap_or(1);
        Box::new(track::PacmanTracker::new(self.cache_dirs.clone(), parallel, Box::new(|names| self.sizes(names))))
    }

    fn can_interrupt(&self) -> bool {
        true
    }

    /// Ctrl+C para pacman (SIGINT): si está descargando, para sin haber
    /// tocado nada; si está instalando, termina el paquete en curso y para.
    /// pacman corre como root, así que la señal se manda con pkexec.
    fn interrupt(&self, pid: u32) -> Result<(), String> {
        if exec::own_child_named(pid, "pkexec") {
            return Err(tr!("Todavía está pidiendo autorización: cierra esa ventana para cancelar."));
        }
        if !exec::own_child_named(pid, "pacman") {
            return Err(tr!("No se encontró el proceso de pacman de esta tarea."));
        }
        let kill = system_bin("kill").ok_or_else(|| tr!("No se encontró /usr/bin/kill."))?;
        let (code, _, err) = run_capture(&build_interrupt(&kill, pid))?;
        match code {
            0 => Ok(()),
            c => Err(exec::pkexec_error(c).unwrap_or_else(|| tr!("No se pudo parar pacman: {a}", a = err.trim()))),
        }
    }
}

/// Copia de las bases de checkupdates, si existe y es nuestra.
fn checkup_db() -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    let uid = std::fs::metadata("/proc/self").ok()?.uid();
    let db = format!("/tmp/checkup-db-{uid}/");
    let m = std::fs::symlink_metadata(&db).ok()?;
    (m.is_dir() && m.uid() == uid && Path::new(&db).join("sync").is_dir()).then_some(db)
}

/// `pkexec kill -s INT <pid>`: argumentos fijos y un PID numérico.
pub fn build_interrupt(kill: &str, pid: u32) -> CommandSpec {
    CommandSpec::new(kill, &["-s", "INT", &pid.to_string()]).root()
}

/// «812.34 MiB» → bytes.
pub fn parse_size(s: &str) -> Option<u64> {
    let mut it = s.split_whitespace();
    let n: f64 = it.next()?.parse().ok()?;
    let mul = match it.next()? {
        "B" => 1.0,
        "KiB" => 1024.0,
        "MiB" => 1_048_576.0,
        "GiB" => 1_073_741_824.0,
        "TiB" => 1_099_511_627_776.0,
        _ => return None,
    };
    Some((n * mul) as u64)
}

pub fn build_install(bin: &str, target: &str) -> CommandSpec {
    CommandSpec::new(bin, &["-S", "--needed", "--noconfirm", "--noprogressbar", "--", target]).root()
}

/// Sin --needed: vuelve a poner el paquete aunque esté al día.
pub fn build_repair(bin: &str, targets: &[String]) -> CommandSpec {
    targets.iter().fold(CommandSpec::new(bin, &["-S", "--noconfirm", "--noprogressbar", "--"]).root(), |c, t| c.arg(t))
}

pub fn build_remove(bin: &str, name: &str) -> CommandSpec {
    CommandSpec::new(bin, &["-Rs", "--noconfirm", "--noprogressbar", "--", name]).root()
}

pub fn build_upgrade_all(bin: &str) -> CommandSpec {
    CommandSpec::new(bin, &["-Syu", "--noconfirm", "--noprogressbar"]).root()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desc() {
        let d = parse_desc("%NAME%\ngimp\n\n%VERSION%\n3.0-1\n\n%LICENSE%\nGPL3\nLGPL\n\n%PGPSIG%\nabc\n");
        assert_eq!(first(&d, "NAME"), "gimp");
        assert_eq!(d["LICENSE"], vec!["GPL3", "LGPL"]);
        assert_eq!(first(&d, "PGPSIG"), "abc");
        assert_eq!(first(&d, "NOPE"), "");
    }

    fn tar_entry(name: &str, body: &[u8]) -> Vec<u8> {
        let mut h = [0u8; 512];
        h[..name.len()].copy_from_slice(name.as_bytes());
        let size = format!("{:011o}\0", body.len());
        h[124..136].copy_from_slice(size.as_bytes());
        h[156] = b'0';
        let mut v = h.to_vec();
        v.extend_from_slice(body);
        v.resize(512 + body.len().div_ceil(512) * 512, 0);
        v
    }

    #[test]
    fn lee_tar_y_gzip() {
        let mut tar = tar_entry("gimp-3.0-1/desc", b"%NAME%\ngimp\n");
        tar.extend(tar_entry("gimp-3.0-1/files", b"usr/bin/gimp\n"));
        tar.extend(tar_entry("krita-5-1/desc", b"%NAME%\nkrita\n"));
        tar.extend([0u8; 1024]);
        let mut names = vec![];
        tar_descs(&tar[..], |t| names.push(first(&parse_desc(t), "NAME"))).unwrap();
        assert_eq!(names, vec!["gimp", "krita"]);

        let dir = std::env::temp_dir().join(format!("ls-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("x.db");
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        std::io::Write::write_all(&mut gz, &tar).unwrap();
        std::fs::write(&p, gz.finish().unwrap()).unwrap();
        let mut n = 0;
        read_sync_db(&p, |_| n += 1).unwrap();
        assert_eq!(n, 2);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn verificacion_siglevel() {
        let ok: Vec<String> = ["PackageRequired", "PackageTrustedOnly", "DatabaseOptional", "DatabaseTrustedOnly"].map(String::from).to_vec();
        assert!(siglevel_problems("core", &ok).is_empty());
        let req: Vec<String> = vec!["Required".into(), "DatabaseOptional".into()];
        assert!(siglevel_problems("core", &req).is_empty());
        let never: Vec<String> = vec!["Never".into()];
        assert!(!siglevel_problems("x", &never).is_empty());
        let opt: Vec<String> = vec!["PackageOptional".into()];
        assert!(!siglevel_problems("x", &opt).is_empty());
        let trustall: Vec<String> = vec!["PackageRequired".into(), "PackageTrustAll".into()];
        assert!(!siglevel_problems("x", &trustall).is_empty());
        // Solo la base opcional no basta para fallar, pero sin PackageRequired sí.
        let only_db: Vec<String> = vec!["DatabaseOptional".into()];
        assert!(!siglevel_problems("x", &only_db).is_empty());
    }

    #[test]
    fn comandos_fijos() {
        assert_eq!(
            build_install("/usr/bin/pacman", "extra/gimp").argv(),
            vec!["/usr/bin/pkexec", "/usr/bin/pacman", "-S", "--needed", "--noconfirm", "--noprogressbar", "--", "extra/gimp"]
        );
        assert_eq!(
            build_remove("/usr/bin/pacman", "gimp").argv(),
            vec!["/usr/bin/pkexec", "/usr/bin/pacman", "-Rs", "--noconfirm", "--noprogressbar", "--", "gimp"]
        );
        assert_eq!(
            build_upgrade_all("/usr/bin/pacman").argv(),
            vec!["/usr/bin/pkexec", "/usr/bin/pacman", "-Syu", "--noconfirm", "--noprogressbar"]
        );
    }

    #[test]
    fn rechaza_objetivos_maliciosos() {
        let p = Pacman { bin: Some("/usr/bin/pacman".into()), conf: None, db_path: "/nonexistent".into(), repos: vec!["extra".into()], cache_dirs: vec![] };
        let mk = |id: &str, repo: &str| AppEntry { id: id.into(), repo: Some(repo.into()), ..Default::default() };
        assert!(p.install_steps(&mk("gimp", "extra"), &Default::default()).is_ok());
        assert!(p.install_steps(&mk("--overwrite=*", "extra"), &Default::default()).is_err());
        assert!(p.install_steps(&mk("gimp", "evil"), &Default::default()).is_err());
        assert!(p.install_steps(&mk("gimp", "../x"), &Default::default()).is_err());
        assert!(p.remove_steps("-Rdd", &Default::default()).is_err());
        assert!(p.update_steps(Some("gimp"), &Default::default()).is_err(), "nada de actualizaciones parciales");
    }

    #[test]
    fn parsers() {
        let u = parse_updates("gimp 3.0-1 -> 3.0-2\nbad line\n-x 1 -> 2\n");
        assert_eq!(u, vec![("gimp".into(), "3.0-1".into(), "3.0-2".into())]);
        let p = parse_print_format("extra\tbabl\t0.1-1\t1745837\nbasura\n");
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].size, Some(1745837));
    }

}

/// Prueba contra el sistema real (solo lectura). `cargo test -- --ignored`.
#[cfg(test)]
mod system_tests {
    use super::*;

    #[test]
    fn tamanos() {
        assert_eq!(parse_size("812.5 MiB"), Some(851_968_000));
    }

    #[test]
    fn parar_pacman_con_pkexec() {
        assert_eq!(build_interrupt("/usr/bin/kill", 4242).argv(), vec!["/usr/bin/pkexec", "/usr/bin/kill", "-s", "INT", "4242"]);
    }

    #[test]
    #[ignore]
    fn sistema_real() {
        let p = Pacman::new();
        if !p.available() {
            return;
        }
        let v = p.verify();
        println!("verify: ok={} problemas={:?}", v.ok, v.problems);
        let t = std::time::Instant::now();
        let cat = p.load_catalog().unwrap();
        let desktop = cat.iter().filter(|e| e.desktop).count();
        println!("catálogo: {} paquetes, {} apps de escritorio, {:?}", cat.len(), desktop, t.elapsed());
        let gimp = cat.iter().find(|e| e.id == "gimp").unwrap();
        println!("gimp: {:?} {:?} {:?} {:?}", gimp.name, gimp.repo, gimp.category, gimp.icon);
        let plan = p.plan_install(gimp, &Default::default()).unwrap();
        println!("plan: origen={} url={:?} claves={:?} {:?} paquetes={} descarga={:?}", plan.origin, plan.origin_url, plan.signing.keys, plan.signing.detail, plan.packages.len(), plan.download_size);
        println!("comando: {:?}", plan.commands);
        let inst = p.installed().unwrap();
        println!("instaladas explícitas: {}", inst.len());
        let t = std::time::Instant::now();
        match p.updates() {
            Ok((u, n)) => println!("actualizaciones: {} {:?} ({:?})", u.len(), n, t.elapsed()),
            Err(e) => println!("updates error: {e}"),
        }
    }
}
