//! Versiones nuevas de los AppImage instalados desde la pestaña GitHub. De
//! dónde vino cada uno se apunta en su propio lanzador: si se quita la app, se
//! va con él. Aquí solo se avisa: instalar la versión nueva pasa por la misma
//! revisión y la misma casilla que la primera vez.

use super::assets::{Host, Kind};
use super::{Asset, Release};
use crate::local::entry_keys;
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// De qué versión de qué proyecto salió un archivo.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Origin {
    pub repo: String,
    pub tag: String,
    /// Fecha de la versión.
    pub date: String,
    pub prerelease: bool,
    pub asset: String,
    /// Cuándo se subió el archivo: hay proyectos que siempre usan la misma
    /// etiqueta («latest», «continuous») y van cambiando lo que hay dentro.
    pub updated: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct GhUpdate {
    pub desktop_id: String,
    pub name: String,
    pub icon: Option<String>,
    pub repo: String,
    pub current: String,
    pub new: String,
    /// Fecha de la versión nueva.
    pub date: String,
    pub size: u64,
    pub url: String,
}

const KEYS: [&str; 6] = ["X-LinuxStore-Repo", "X-LinuxStore-Tag", "X-LinuxStore-Date", "X-LinuxStore-Prerelease", "X-LinuxStore-Asset", "X-LinuxStore-Updated"];

fn launcher(desktop_id: &str) -> PathBuf {
    crate::paths::data_home().join("applications").join(desktop_id)
}

impl Origin {
    fn lines(&self) -> String {
        let pre = self.prerelease.to_string();
        KEYS.iter()
            .zip([&self.repo, &self.tag, &self.date, &pre, &self.asset, &self.updated])
            .map(|(k, v)| format!("{k}={}\n", v.chars().filter(|c| !c.is_control()).collect::<String>()))
            .collect()
    }

    fn from_keys(k: &HashMap<String, String>) -> Option<Origin> {
        let get = |i: usize| k.get(KEYS[i]).cloned().unwrap_or_default();
        let o = Origin { repo: super::parse_repo(&get(0))?, tag: get(1), date: get(2), prerelease: get(3) == "true", asset: get(4), updated: get(5) };
        (!o.tag.is_empty() && !o.asset.is_empty()).then_some(o)
    }
}

/// Apunta en el lanzador de dónde vino.
pub fn remember(desktop_id: &str, o: &Origin) -> Result<(), String> {
    let p = launcher(desktop_id);
    let mut text = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
    text = text.lines().filter(|l| !KEYS.iter().any(|k| l.strip_prefix(k).is_some_and(|r| r.starts_with('=')))).map(|l| format!("{l}\n")).collect();
    // El lanzador lo escribe Linux Store con un solo grupo: el final es suyo.
    text.push_str(&o.lines());
    crate::appimage::write_atomic(&p, text.as_bytes(), 0o644)
}

// ---------- ¿Es más nueva? ----------

/// Números de una etiqueta, para ordenarlas: «v1.2.0-beta.3» va antes que
/// «v1.2.0». None si no lleva ninguno («continuous»).
fn version(tag: &str) -> Option<(Vec<u64>, bool, Vec<u64>)> {
    const PRE: &[&str] = &["alpha", "beta", "rc", "pre", "preview", "prerelease", "dev", "nightly", "canary", "a", "b"];
    let (mut core, mut after, mut pre) = (vec![], vec![], false);
    let mut word = String::new();
    let mut flush = |w: &mut String| {
        let w = std::mem::take(w).to_ascii_lowercase();
        if let Ok(n) = w.parse::<u64>() {
            if pre { after.push(n) } else { core.push(n) }
        } else if !core.is_empty() && PRE.contains(&w.as_str()) {
            pre = true;
        }
    };
    for c in tag.chars() {
        let joins = c.is_ascii_alphanumeric() && word.chars().last().is_none_or(|l| l.is_ascii_digit() == c.is_ascii_digit());
        if !joins {
            flush(&mut word);
        }
        if c.is_ascii_alphanumeric() {
            word.push(c);
        }
    }
    flush(&mut word);
    while core.last() == Some(&0) && core.len() > 1 {
        core.pop();
    }
    (!core.is_empty()).then_some((core, !pre, after))
}

/// ¿Va (tag, fecha) `a` después de `b`? Manda el número; si alguna no lleva,
/// la fecha.
fn after(a: (&str, &str), b: (&str, &str)) -> bool {
    match (version(a.0), version(b.0)) {
        (Some(x), Some(y)) if x != y => x > y,
        _ => a.1 > b.1,
    }
}

/// Nombre del archivo sin lo que cambia entre versiones.
fn shape(name: &str, tag: &str) -> String {
    let l = name.to_ascii_lowercase();
    let tag = tag.to_ascii_lowercase();
    let l = match tag.strip_prefix('v').unwrap_or(&tag) {
        "" => l,
        t => l.replace(t, "0"),
    };
    let mut out = String::new();
    for c in l.chars() {
        let c = if c.is_ascii_digit() { '0' } else { c };
        if c != '0' || !(out.ends_with('0') || out.ends_with("0.")) {
            out.push(c);
        } else if out.ends_with("0.") {
            out.pop();
        }
    }
    out
}

/// El mismo archivo en otra versión: el que se llama igual o, si el proyecto
/// solo publica un AppImage para este equipo, ese.
fn same_file<'a>(rel: &'a Release, o: &Origin) -> Option<&'a Asset> {
    let fit: Vec<&Asset> = rel.assets.iter().filter(|a| a.kind == Kind::AppImage && a.why.is_none()).collect();
    let want = shape(&o.asset, &o.tag);
    fit.iter().find(|a| shape(&a.name, &rel.tag) == want).or(fit.first().filter(|_| fit.len() == 1)).copied()
}

/// La versión a la que pasar, si hay una más nueva. Las de prueba solo se
/// ofrecen a quien ya tiene una.
pub fn newest<'a>(o: &Origin, releases: &'a [Release]) -> Option<(&'a Release, &'a Asset)> {
    releases
        .iter()
        .filter(|r| o.prerelease || !r.prerelease)
        .filter_map(|r| same_file(r, o).map(|a| (r, a)))
        .filter(|(r, a)| if r.tag == o.tag { a.updated > o.updated } else { after((&r.tag, &r.date), (&o.tag, &o.date)) })
        .reduce(|best, x| if after((&x.0.tag, &x.0.date), (&best.0.tag, &best.0.date)) { x } else { best })
}

/// Busca versiones nuevas. Una consulta por proyecto; devuelve también los que
/// no han contestado.
pub fn check(host: Host, ttl: u64) -> (Vec<GhUpdate>, Vec<String>) {
    let own = crate::appimage::own();
    let mine: Vec<_> = crate::local::scan()
        .into_iter()
        // La propia Linux Store se actualiza aparte, con su firma.
        .filter(|a| a.kind == "appimage" && own.as_deref() != Some(Path::new(&a.path)))
        .filter_map(|a| Origin::from_keys(&entry_keys(&launcher(&a.desktop_id))).map(|o| (a, o)))
        .collect();
    let mut seen: HashMap<String, Result<Vec<Release>, String>> = HashMap::new();
    let (mut updates, mut notes) = (vec![], vec![]);
    for (a, o) in mine {
        let rel = seen.entry(o.repo.clone()).or_insert_with(|| super::releases(&o.repo, host, ttl));
        match rel {
            Ok(rel) => {
                if let Some((r, f)) = newest(&o, rel) {
                    updates.push(GhUpdate {
                        desktop_id: a.desktop_id,
                        name: a.name,
                        icon: a.icon,
                        repo: o.repo.clone(),
                        current: o.tag.clone(),
                        new: r.tag.clone(),
                        date: r.date.clone(),
                        size: f.size,
                        url: f.url.clone(),
                    });
                }
            }
            Err(e) => notes.push(format!("{}: {e}", a.name)),
        }
    }
    (updates, notes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rel(tag: &str, date: &str, prerelease: bool, files: &[&str]) -> Release {
        let assets = files.iter().map(|n| Asset { name: n.to_string(), url: format!("https://github.com/o/r/releases/download/{tag}/{n}"), size: 1, updated: date.into(), kind: Kind::AppImage, why: None, signed: false, downloads: 0 }).collect();
        Release { tag: tag.into(), name: tag.into(), date: date.into(), prerelease, url: String::new(), assets }
    }
    fn has(tag: &str, date: &str, asset: &str) -> Origin {
        Origin { repo: "o/r".into(), tag: tag.into(), date: date.into(), prerelease: false, asset: asset.into(), updated: date.into() }
    }

    #[test]
    fn orden_de_versiones() {
        for (a, b) in [("v1.10.0", "v1.9.9"), ("1.2.0", "v1.2.0-beta.3"), ("v1.2.0-beta.10", "v1.2.0-beta.3"), ("1.2.0", "1.2.0rc1"), ("v0.1-13173", "v0.1-13100"), ("app-v2.0", "app-v1.9"), ("2026.12.20", "2026.9.1"), ("v1.2.1-beta1", "v1.2")] {
            assert!(after((a, ""), (b, "")), "{a} > {b}");
            assert!(!after((b, ""), (a, "")), "{b} < {a}");
        }
        assert!(!after(("v1.2", "1"), ("1.2.0", "1")), "es la misma");
        assert!(after(("continuous", "2026-12-02"), ("nightly", "2026-12-01")), "sin número manda la fecha");
    }

    #[test]
    fn la_version_que_toca() {
        let o = has("v1.9.0", "2026-01-01", "App-1.9.0-x86_64.AppImage");
        let pick = |o: &Origin, r: &[Release]| newest(o, r).map(|(r, a)| (r.tag.clone(), a.name.clone()));
        // Un arreglo de una rama vieja, publicado después, no tapa la buena.
        let r = [
            rel("v1.9.5", "2026-06-01", false, &["App-1.9.5-x86_64.AppImage"]),
            rel("v3.0.0-beta.1", "2026-05-01", true, &["App-3.0.0-beta.1-x86_64.AppImage"]),
            rel("v2.1.0", "2026-04-01", false, &["App-2.1.0-x86_64.AppImage"]),
        ];
        assert_eq!(pick(&o, &r).unwrap().0, "v2.1.0");
        assert_eq!(pick(&Origin { prerelease: true, ..o.clone() }, &r).unwrap().0, "v3.0.0-beta.1");
        assert_eq!(pick(&has("v2.1.0", "2026-04-01", "App-2.1.0-x86_64.AppImage"), &r), None, "no se ofrece bajar de versión");
        // El mismo archivo, no su variante; y si no está claro, nada.
        let r = [rel("v2", "2026-04-01", false, &["App-SSE2.AppImage", "App.AppImage"])];
        assert_eq!(pick(&has("v1", "2026-01-01", "App.AppImage"), &r).unwrap().1, "App.AppImage");
        assert_eq!(pick(&has("v1", "2026-01-01", "Otra.AppImage"), &r), None);
        // Cambia de nombre, pero solo hay uno.
        assert_eq!(pick(&o, &[rel("v2", "2026-04-01", false, &["Nueva.AppImage"])]).unwrap().1, "Nueva.AppImage");
        // Siempre la misma etiqueta: lo que cambia es el archivo.
        let o = has("latest", "2026-01-01", "App.AppImage");
        assert_eq!(pick(&o, &[rel("latest", "2026-01-01", false, &["App.AppImage"])]), None);
        assert!(pick(&o, &[rel("latest", "2026-02-01", false, &["App.AppImage"])]).is_some());
    }

    #[test]
    fn nombres_entre_versiones() {
        assert_eq!(shape("LocalSend-1.19.1-linux-x86-64.AppImage", "v1.19.1"), shape("LocalSend-1.20-linux-x86-64.AppImage", "v1.20"));
        assert_eq!(shape("a-3.0.0-beta.3.AppImage", "v3.0.0-beta.3"), shape("a-3.0.0.AppImage", "v3.0.0"));
        assert_ne!(shape("App-x64.AppImage", "v1"), shape("App-x64-SSE2.AppImage", "v1"));
    }

    #[test]
    fn se_apunta_en_el_lanzador() {
        let o = Origin { tag: "v1\nExec=mal".into(), ..has("", "2026-01-01", "a b.AppImage") };
        let text = o.lines();
        assert_eq!(text.lines().count(), KEYS.len(), "ningún valor añade líneas");
        let k = text.lines().filter_map(|l| l.split_once('=')).map(|(a, b)| (a.to_string(), b.to_string())).collect();
        assert_eq!(Origin::from_keys(&k), Some(Origin { tag: "v1Exec=mal".into(), ..o }));
        assert_eq!(Origin::from_keys(&HashMap::new()), None);
    }
}
