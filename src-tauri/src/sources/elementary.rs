//! elementary AppCenter: la tienda de elementary OS. Es un repositorio de
//! Flatpak normal (OSTree firmado con GPG), así que sus apps funcionan en
//! cualquier distro con flatpak; no hace falta tener elementary OS.
//!
//! El catálogo es el AppStream que publica el propio repositorio. Mientras no
//! se instale nada, el repositorio no se añade al equipo: los tamaños y los
//! permisos se preguntan desde una instalación de flatpak aparte, vacía, que
//! vive en la caché.

use crate::keep::Hold;
use super::flatpak::{add_remote, build_remote_add, build_update, permissions_summary, Flatpak, Remote};
use super::*;
use crate::exec::{run_capture_for, valid_flatpak_id, NETWORK_TIMEOUT};
use crate::http;
use serde_json::Value;
use std::sync::Mutex;

pub static ELEMENTARY: Remote = Remote {
    kind: SourceKind::Elementary,
    // Como lo llama elementary OS: allí ya está puesto.
    name: "appcenter",
    title: "elementary AppCenter",
    urls: &["https://flatpak.elementaryos.org/repo", "https://flatpak.elementary.io/repo"],
    repo_file: "https://flatpak.elementary.io/repo.flatpakrepo",
    key: "6CA297B211EEBF8E03ADA1AFA74F73EFFE70B91C",
};

/// Plataforma sobre la que se hacen sus apps («io.elementary.Platform/x86_64/8.2»).
const PLATFORM: &str = "io.elementary.Platform";

pub struct Elementary {
    fp: Flatpak,
    sizes: Mutex<HashMap<String, Sizes>>,
}

#[derive(Clone, Debug, PartialEq, Default)]
struct Sizes {
    download: Option<u64>,
    installed: Option<u64>,
}

/// De AppStream al índice. Los iconos vienen como nombre de archivo: el
/// repositorio los sirve sueltos por su web.
fn entry(c: &Component) -> Option<AppEntry> {
    let id = c.id.trim_end_matches(".desktop");
    if !valid_flatpak_id(id) {
        return None;
    }
    let mut e = AppEntry { source: SourceKind::Elementary.as_str().into(), id: id.into(), version: c.version.clone().unwrap_or_default(), repo: Some(ELEMENTARY.name.into()), ..Default::default() };
    enrich(&mut e, c);
    let file = c.icons_cached.iter().filter(|(_, n)| n.ends_with(".png") && !n.contains(['/', '%', '?', '#'])).max_by_key(|(w, _)| *w);
    e.icon = file.map(|(w, n)| format!("{}/appstream/{}/icons/{w}x{w}/{n}", ELEMENTARY.urls[0], std::env::consts::ARCH));
    Some(e)
}

/// El catálogo descargado. Si no está entero no vale: se queda el de antes.
fn entries(gz: &[u8]) -> Result<Vec<AppEntry>, String> {
    let list: Vec<AppEntry> = appstream::parse_gz(gz, 256 * 1024 * 1024).unwrap_or_default().iter().filter_map(entry).collect();
    if list.is_empty() {
        return Err(tr!("{store} no devolvió aplicaciones", store = ELEMENTARY.title));
    }
    Ok(list)
}

/// «io.elementary.Platform/x86_64/8.2» → 8.
fn major(runtime: &str) -> Option<u32> {
    let (name, rest) = runtime.split_once('/')?;
    (name == PLATFORM).then(|| rest.rsplit('/').next()?.split('.').next()?.parse().ok()).flatten()
}

/// Permisos de `remote-info --show-metadata`, con la forma que da Flathub.
fn permissions(metadata: &str) -> Value {
    let ini = parse_ini(metadata);
    let Some((_, kv)) = ini.iter().find(|(s, _)| s == "Context") else { return Value::Null };
    Value::Object(kv.iter().map(|(k, v)| (k.clone(), Value::Array(v.split(';').filter(|x| !x.is_empty()).map(|x| x.into()).collect()))).collect())
}

fn sizes(out: &str) -> HashMap<String, Sizes> {
    out.lines()
        .filter_map(|l| {
            let t: Vec<&str> = l.split('\t').map(str::trim).collect();
            // «app/id/arquitectura/rama» o «runtime/…».
            let r = t.first()?.split_once('/')?.1;
            let id = if t[0].starts_with("app/") { r.split('/').next()? } else { r };
            Some((id.to_string(), Sizes { download: t.get(1).and_then(|s| parse_si_size(s)), installed: t.get(2).and_then(|s| parse_si_size(s)) }))
        })
        .collect()
}

impl Elementary {
    pub fn new() -> Self {
        Elementary { fp: Flatpak::with(&ELEMENTARY), sizes: Mutex::new(HashMap::new()) }
    }

    fn extra(e: &AppEntry) -> AppstreamExtra {
        e.extra.as_deref().and_then(|s| serde_json::from_str(s).ok()).unwrap_or_default()
    }

    /// Dónde se instala: donde ya esté el repositorio, y si no, en tu usuario
    /// (que es donde se añade, sin pedir la contraseña).
    fn scope(&self) -> FlatpakScope {
        self.fp.ready_scope().unwrap_or(FlatpakScope::User)
    }

    /// Orden de flatpak que pregunta al repositorio.
    fn ask(&self, args: &[&str]) -> Result<String, String> {
        let spec = match self.fp.ready_scope() {
            Some(s) => CommandSpec::new(self.fp.bin()?, &[args[0], s.flag()]),
            None => {
                let dir = crate::paths::cache_dir().join("elementary");
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                let ready = std::fs::read_to_string(dir.join("repo/config")).is_ok_and(|c| super::flatpak::check_remote_config(&c, &ELEMENTARY).is_ok());
                if !ready {
                    add_remote(&ELEMENTARY, Some(&dir))?;
                }
                CommandSpec::new(self.fp.bin()?, &[args[0], "--user"]).env("FLATPAK_USER_DIR", dir.to_string_lossy())
            }
        };
        let (code, out, err) = run_capture_for(&args[1..].iter().fold(spec, |s, a| s.arg(*a)), NETWORK_TIMEOUT)?;
        if code == 0 { Ok(out) } else { Err(err.trim().to_string()) }
    }

    /// Tamaño de una app o de una plataforma. Se piden todos de una vez.
    fn size(&self, id: &str) -> Sizes {
        let mut all = self.sizes.hold();
        if all.is_empty() {
            match self.ask(&["remote-ls", "-a", "--columns=ref,download-size,installed-size", ELEMENTARY.name]) {
                Ok(t) => *all = sizes(&t),
                Err(e) => crate::note!("[elementary] {e}"),
            }
        }
        all.get(id).cloned().unwrap_or_default()
    }
}

impl Source for Elementary {
    fn kind(&self) -> SourceKind {
        SourceKind::Elementary
    }

    /// Solo publica para estos dos procesadores.
    fn available(&self) -> bool {
        matches!(std::env::consts::ARCH, "x86_64" | "aarch64") && self.fp.available()
    }

    fn catalog_stamp(&self) -> Option<String> {
        None
    }

    fn load_catalog(&self) -> Result<Vec<AppEntry>, String> {
        let base = ELEMENTARY.urls[0];
        let data = http::get_bytes_from(&format!("{base}/appstream/{}/appstream.xml.gz", std::env::consts::ARCH), base, 32 * 1024 * 1024)?;
        entries(&data)
    }

    fn installed(&self) -> Result<Vec<InstalledApp>, String> {
        self.fp.installed()
    }

    fn updates(&self) -> Result<(Vec<UpdateInfo>, Vec<String>), String> {
        self.fp.updates()
    }

    fn verify(&self) -> VerifyReport {
        if self.fp.ready_scope().is_none() && !self.fp.named() {
            return VerifyReport::from_problems(vec![], vec![tr!("Su repositorio se añade, solo para tu usuario, la primera vez que instalas algo de esta tienda.")]);
        }
        self.fp.verify()
    }

    fn detail(&self, e: &AppEntry) -> Result<AppDetail, String> {
        let x = Self::extra(e);
        let size = self.size(&e.id);
        let mut d = native_detail(e, &self.kind().label());
        d.download_size = size.download;
        d.installed_size = size.installed;
        d.installed_version = self.installed().unwrap_or_default().into_iter().find(|a| a.id == e.id).map(|a| a.version);
        if x.price.is_some() || x.donate.is_some() {
            d.payment = Some(Payment { price: x.price, url: x.donate });
        }
        if let Some(y) = x.year.filter(|y| *y + 3 <= current_year()) {
            d.notes.push(tr!("Su última versión es de {year}: puede que ya no se mantenga.", year = y));
        }
        // elementary OS va por la 8: lo anterior a la 7 es de hace años.
        if let Some(v) = x.runtime.as_deref().and_then(major).filter(|v| *v < 7) {
            d.notes.push(tr!("Se hizo para elementary OS {version}, que ya no recibe arreglos. Suele funcionar, pero sus componentes son antiguos.", version = v));
        }
        Ok(d)
    }

    fn prepare(&self) -> Result<(), String> {
        match self.fp.ready_scope() {
            Some(_) => Ok(()),
            // Hay un remoto con ese nombre que no es de fiar: no se toca.
            None if self.fp.named() => self.fp.verify_scope(FlatpakScope::User).map(|_| ()),
            None => add_remote(&ELEMENTARY, None),
        }
    }

    fn plan_install(&self, e: &AppEntry, opts: &ActionOptions) -> Result<InstallPlan, String> {
        let x = Self::extra(e);
        let scope = self.scope();
        self.fp.check_free(&e.id)?;
        let ready = self.fp.ready_scope();
        let keys = match ready {
            Some(s) => self.fp.verify_scope(s)?,
            None => vec![ELEMENTARY.key.to_string()],
        };
        let size = self.size(&e.id);
        let meta = self.ask(&["remote-info", "--show-metadata", ELEMENTARY.name, &e.id])?;
        let (permissions, mut warnings) = permissions_summary(&permissions(&meta));
        let mut packages = vec![PlanPackage { name: e.id.clone(), version: e.version.clone(), size: size.download, repo: Some(ELEMENTARY.name.into()) }];
        if let Some(r) = &x.runtime {
            let s = self.size(r).download;
            packages.push(PlanPackage { name: tr!("{runtime} (runtime, si no está ya)", runtime = r), version: String::new(), size: s, repo: Some(ELEMENTARY.name.into()) });
            if let Some(mb) = s.map(|s| s / 1_000_000) {
                warnings.push(tr!("Además de la app se descarga la plataforma de elementary que usa ({mb} MB), si aún no la tienes. La comparten las demás apps hechas para la misma versión.", mb = mb));
            }
        }
        let mut commands: Vec<Vec<String>> = vec![];
        if ready.is_none() {
            commands.push(build_remote_add(&self.fp.bin()?, &ELEMENTARY, ELEMENTARY.repo_file).argv());
        }
        commands.extend(self.install_steps(e, opts)?.iter().map(|c| c.argv()));
        Ok(InstallPlan {
            source: self.kind().as_str().into(),
            source_label: self.kind().label(),
            id: e.id.clone(),
            name: e.name.clone(),
            version: e.version.clone(),
            origin: self.fp.origin(scope),
            origin_url: Some(ELEMENTARY.urls[0].into()),
            signing: SigningInfo { detail: ready.is_none().then(|| tr!("El repositorio se añade solo para tu usuario, y solo si el servidor entrega esta clave.")), ..self.fp.signing(&keys, ready) },
            download_size: size.download,
            installed_size: size.installed,
            packages,
            permissions,
            warnings,
            commands,
            needs_root: scope == FlatpakScope::System,
            scope: Some(scope.as_str().into()),
        })
    }

    fn install_steps(&self, e: &AppEntry, _: &ActionOptions) -> Result<Vec<CommandSpec>, String> {
        self.fp.install_steps(e, &ActionOptions { scope: Some(self.scope()) })
    }

    fn remove_steps(&self, id: &str, opts: &ActionOptions) -> Result<Vec<CommandSpec>, String> {
        self.fp.remove_steps(id, opts)
    }

    fn repair_steps(&self, id: &str, opts: &ActionOptions) -> Result<Vec<CommandSpec>, String> {
        self.fp.repair_steps(id, opts)
    }

    /// `flatpak update` sin nombres actualizaría también lo de Flathub.
    fn update_steps(&self, id: Option<&str>, opts: &ActionOptions) -> Result<Vec<CommandSpec>, String> {
        if id.is_some() {
            return self.fp.update_steps(id, opts);
        }
        let bin = self.fp.bin()?;
        let (ups, _) = self.updates()?;
        Ok([FlatpakScope::System, FlatpakScope::User]
            .into_iter()
            .filter_map(|s| {
                let mut ids = ups.iter().filter(|u| u.scope.as_deref() == Some(s.as_str())).map(|u| u.id.as_str());
                let first = build_update(&bin, s, Some(ids.next()?));
                Some(ids.fold(first, |c, i| c.arg(i)))
            })
            .collect())
    }

    fn can_interrupt(&self) -> bool {
        true
    }

    fn interrupt(&self, pid: u32) -> Result<(), String> {
        self.fp.interrupt(pid)
    }

    fn tracker(&self) -> Box<dyn Tracker + '_> {
        self.fp.tracker()
    }
}

fn current_year() -> i64 {
    let days = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64 / 86400).unwrap_or(0);
    1970 + days * 400 / 146_097
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::flatpak::{check_repo_file, parse_list};

    const XML: &str = include_str!("../../tests/salidas/elementary.xml");

    #[test]
    fn repositorio_con_su_clave() {
        let f = include_str!("../../tests/salidas/elementary.flatpakrepo");
        assert_eq!(check_repo_file(f, &ELEMENTARY), Ok(()));
        assert!(check_repo_file(f, &crate::sources::flatpak::FLATHUB).is_err());
        assert!(check_repo_file(&f.replace("flatpak.elementaryos.org", "example.org"), &ELEMENTARY).is_err());
        assert_eq!(build_remote_add("flatpak", &ELEMENTARY, "/x").args, ["remote-add", "--user", "--if-not-exists", "--from", "appcenter", "/x"]);
    }

    #[test]
    fn del_catalogo_al_indice() {
        let v: Vec<AppEntry> = appstream::parse(XML.as_bytes()).iter().filter_map(entry).collect();
        let e = v.iter().find(|e| e.id == "com.github.phase1geo.annotator").unwrap();
        assert!(e.desktop && !e.version.is_empty());
        assert!(e.icon.as_ref().unwrap().starts_with("https://flatpak.elementaryos.org/repo/appstream/") && e.icon.as_ref().unwrap().ends_with("128x128/com.github.phase1geo.annotator.png"));
        let x = Elementary::extra(e);
        assert_eq!((x.price, x.runtime.as_deref()), (Some(10), Some("io.elementary.Platform/x86_64/8.2")));
        assert!(x.year.is_some_and(|y| y >= 2024), "{:?}", x.year);
    }

    #[test]
    fn plataforma_y_permisos() {
        assert_eq!(major("io.elementary.Platform/x86_64/8.2"), Some(8));
        assert_eq!(major("io.elementary.Platform/x86_64/daily"), None);
        assert_eq!(major("org.gnome.Platform/x86_64/45"), None);
        let (list, warn) = permissions_summary(&permissions("[Application]\nname=a\n\n[Context]\nshared=network;ipc;\nfilesystems=home;\n"));
        assert_eq!((list.len(), warn.len()), (2, 1));
        let s = sizes("app/org.a.B/x86_64/stable\t1.3 MB\t2.3 MB\nruntime/io.elementary.Platform/x86_64/8.2\t409.6 MB\t1.1 GB\n");
        assert_eq!(s["org.a.B"].download, Some(1_300_000));
        assert_eq!(s["io.elementary.Platform/x86_64/8.2"].download, Some(409_600_000));
        assert!((2026..2100).contains(&current_year()));
    }

    #[test]
    fn cada_tienda_lista_lo_suyo() {
        let out = "org.a.B\tB\t1\tuser\tflathub\t1 MB\tcurrent\norg.c.D\tD\t1\tuser\tappcenter\t1 MB\tcurrent\norg.e.F\tF\t1\tsystem\tfedora\t1 MB\tcurrent\n";
        let ids = |r| parse_list(out, r).into_iter().map(|a| a.id).collect::<Vec<_>>();
        assert_eq!(ids(&ELEMENTARY), ["org.c.D"]);
        assert_eq!(ids(&crate::sources::flatpak::FLATHUB), ["org.a.B", "org.e.F"]);
    }

    /// Contra el repositorio de verdad: cargo test -- --ignored elementary_real --nocapture
    #[test]
    #[ignore]
    fn elementary_real() {
        let s = Elementary::new();
        let v = s.load_catalog().unwrap();
        println!("{} apps, {} con precio sugerido", v.len(), v.iter().filter(|e| Elementary::extra(e).price.is_some()).count());
        let e = v.iter().find(|e| e.id == "com.github.phase1geo.annotator").unwrap();
        println!("{:#?}", s.plan_install(e, &ActionOptions::default()).unwrap());
        let d = s.detail(e).unwrap();
        println!("{:?} {:?} {:?}", d.payment, d.notes, d.download_size);
    }

    fn gz(text: &[u8]) -> Vec<u8> {
        use std::io::Write;
        let mut e = flate2::write::GzEncoder::new(vec![], flate2::Compression::fast());
        e.write_all(text).unwrap();
        e.finish().unwrap()
    }

    #[test]
    fn respuestas_rotas() {
        let good = gz(XML.as_bytes());
        let n = entries(&good).unwrap().len();
        assert!(n > 1);
        // Cortada, vacía o cambiada: error, y el índice se queda como estaba.
        for cut in (0..good.len() - 8).step_by((good.len() / 200).max(1)) {
            assert!(entries(&good[..cut]).is_err(), "{cut}/{}", good.len());
        }
        for bad in ["", "<html>502</html>", "<components></components>", "<components><component/></components>", &XML[..XML.len() / 2]] {
            assert!(entries(&gz(bad.as_bytes())).is_err());
            assert!(entries(bad.as_bytes()).is_err());
        }
        let t = std::time::Instant::now();
        for bad in crate::keep::broken(XML) {
            let _ = entries(&gz(bad.as_bytes()));
        }
        // Una bomba: pequeña al bajar, enorme al descomprimir.
        let mut bomb = b"<components>".to_vec();
        bomb.resize(20 << 20, b' ');
        assert!(appstream::parse_gz(&gz(&bomb), 1 << 20).is_none());
        assert!(t.elapsed() < std::time::Duration::from_secs(60), "{:?}", t.elapsed());
    }
}
