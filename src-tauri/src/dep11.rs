//! Catálogo AppStream de Debian y derivadas (DEP-11): documentos YAML que APT
//! baja con sus listas, así que van firmados con el Release. De ahí salen el
//! nombre, el icono y la categoría de las apps de los repositorios.
//!
//! Son decenas de MB de YAML y casi todo sobra (tipografías, códecs y las
//! descripciones en todos los idiomas): se lee documento a documento y solo
//! se interpretan las apps de escritorio, ya sin las traducciones de más.

use crate::appstream::Component;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

type Texts = BTreeMap<String, String>;

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
struct Doc {
    #[serde(rename = "ID")]
    id: String,
    package: String,
    name: Option<Texts>,
    summary: Option<Texts>,
    description: Option<Texts>,
    project_license: Option<String>,
    developer_name: Option<Texts>,
    developer: Option<Developer>,
    categories: Vec<String>,
    keywords: Option<BTreeMap<String, Vec<String>>>,
    url: BTreeMap<String, Option<String>>,
    icon: Icons,
    launchable: BTreeMap<String, Vec<String>>,
    screenshots: Vec<Screenshot>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Developer {
    name: Texts,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Icons {
    cached: Vec<CachedIcon>,
    remote: Vec<RemoteIcon>,
}
#[derive(Deserialize)]
struct CachedIcon {
    name: String,
    #[serde(default)]
    width: u32,
}
#[derive(Deserialize)]
struct RemoteIcon {
    url: String,
    #[serde(default)]
    width: u32,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "kebab-case", default)]
struct Screenshot {
    thumbnails: Vec<Image>,
    source_image: Option<Image>,
}
#[derive(Deserialize)]
struct Image {
    url: String,
    #[serde(default)]
    width: u32,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
struct Header {
    origin: String,
    media_base_url: String,
}

/// Claves con un texto por idioma, de las que solo interesan dos idiomas.
const LOCALIZED: &[&str] = &["Name:", "Summary:", "Description:", "Keywords:"];

/// ¿Interesa este idioma? El original (C, en) y el de la interfaz.
fn wanted(code: &str, lang: Option<&str>) -> bool {
    code == "C" || code == "en" || lang.is_some_and(|l| code == l || code.starts_with(&format!("{l}_")) || code.starts_with(&format!("{l}-")))
}

/// Código de idioma de una línea `  es: …` (dos espacios exactos).
fn lang_key(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("  ")?;
    let (code, _) = rest.split_once(':')?;
    (!code.is_empty() && code.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-@".contains(&b))).then_some(code)
}

/// Lee los documentos que describen apps de escritorio.
pub fn parse<R: Read>(input: R, lang: Option<&str>, mut on_app: impl FnMut(Component)) {
    let mut r = BufReader::with_capacity(128 * 1024, input);
    let mut header = Header::default();
    let mut first = true;
    let (mut doc, mut line) = (String::new(), Vec::new());
    let (mut app, mut in_localized, mut skip) = (false, false, false);
    let mut bad = 0;
    loop {
        line.clear();
        let n = r.read_until(b'\n', &mut line).unwrap_or(0);
        let text = String::from_utf8_lossy(&line);
        if n == 0 || text.trim_end() == "---" {
            if first && doc.contains("MediaBaseUrl") || doc.starts_with("File:") {
                header = serde_saphyr::from_str(&doc).unwrap_or_default();
                first = false;
            } else if app {
                match serde_saphyr::from_str::<Doc>(&doc) {
                    Ok(d) => {
                        if let Some(c) = component(d, &header, lang) {
                            on_app(c);
                        }
                    }
                    Err(e) => {
                        bad += 1;
                        if bad == 1 {
                            crate::note!("[dep11] {}: ficha ilegible: {e}", header.origin);
                        }
                    }
                }
            }
            if n == 0 {
                if bad > 1 {
                    crate::note!("[dep11] {}: {bad} fichas ilegibles", header.origin);
                }
                return;
            }
            doc.clear();
            (app, in_localized, skip) = (false, false, false);
            continue;
        }
        // Una línea en blanco sigue siendo de la descripción en la que está.
        if !text.starts_with([' ', '-', '\n', '\r']) {
            in_localized = LOCALIZED.contains(&text.trim_end());
            skip = false;
            app |= text.trim_end() == "Type: desktop-application";
        } else if in_localized {
            if let Some(code) = lang_key(&text) {
                skip = !wanted(code, lang);
            }
        }
        if !skip {
            doc.push_str(&text);
        }
    }
}

fn pick<'a, T>(m: &'a BTreeMap<String, T>, lang: Option<&str>) -> (Option<&'a T>, Option<&'a T>) {
    let base = m.get("C").or_else(|| m.get("en"));
    let local = lang.and_then(|l| m.get(l).or_else(|| m.iter().find(|(k, _)| *k != "C" && wanted(k, Some(l)) && *k != "en").map(|(_, v)| v)));
    (base, local)
}

fn component(d: Doc, h: &Header, lang: Option<&str>) -> Option<Component> {
    let media = |u: &str| -> Option<String> {
        let full = if u.starts_with("https://") { u.to_string() } else { format!("{}/{}", h.media_base_url.trim_end_matches('/'), u.trim_start_matches('/')) };
        crate::http::https_host(&full).map(|_| full)
    };
    // Vacíos si solo estaban en idiomas que no se piden.
    let (names, summaries, descriptions, words) =
        (d.name.unwrap_or_default(), d.summary.unwrap_or_default(), d.description.unwrap_or_default(), d.keywords.unwrap_or_default());
    let (base, local) = pick(&names, lang);
    let original = base.or(local)?.clone();
    let name = local.cloned().unwrap_or_else(|| original.clone());
    if d.id.is_empty() || d.package.is_empty() || name.is_empty() {
        return None;
    }
    let (sb, sl) = pick(&summaries, lang);
    let (db, dl) = pick(&descriptions, lang);
    let (kb, kl) = pick(&words, lang);
    let mut keywords: Vec<String> = [kb, kl].into_iter().flatten().flatten().cloned().collect();
    if name != original {
        // Se sigue encontrando por su nombre original.
        keywords.push(original);
    }
    let mut remote = d.icon.remote;
    remote.sort_by_key(|i| (i.width as i64 - 128).abs());
    let screenshots = d
        .screenshots
        .iter()
        .filter_map(|s| {
            // La miniatura de unos 752 px basta para la ficha; si no hay, el original.
            let t = s.thumbnails.iter().filter(|t| t.width >= 600).min_by_key(|t| (t.width as i64 - 752).abs());
            media(&t.or(s.source_image.as_ref()).or(s.thumbnails.first())?.url)
        })
        .take(6)
        .collect();
    Some(Component {
        id: d.id,
        pkgname: Some(d.package),
        name,
        summary: sl.or(sb).cloned().unwrap_or_default(),
        description: dl.or(db).map(|t| crate::sources::flatpak::html_to_paragraphs(t)).unwrap_or_default(),
        categories: d.categories,
        keywords,
        icons_cached: d.icon.cached.into_iter().map(|i| (i.width, i.name)).collect(),
        icon_remote: remote.first().and_then(|i| media(&i.url)),
        screenshots,
        homepage: d.url.get("homepage").cloned().flatten().filter(|u| u.starts_with("https://")),
        license: d.project_license,
        developer: d.developer.map(|x| x.name).or(d.developer_name).and_then(|n| pick(&n, lang).0.cloned()),
        origin: h.origin.clone(),
        launchable: d.launchable.get("desktop-id").and_then(|v| v.iter().find(|l| l.ends_with(".desktop"))).cloned(),
        ..Default::default()
    })
}

/// Ficheros DEP-11 del sistema: los que enlaza AppStream y, si no está, los
/// que bajó APT directamente.
pub fn files() -> Vec<PathBuf> {
    let list = |dir: &str, ok: &dyn Fn(&str) -> bool| -> Vec<PathBuf> {
        let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
        let mut v: Vec<PathBuf> = rd.flatten().filter(|e| ok(&e.file_name().to_string_lossy())).map(|e| e.path()).filter(|p| p.is_file()).collect();
        v.sort();
        v
    };
    let yaml = |n: &str| n.ends_with(".yml.gz") || n.ends_with(".yml");
    ["/var/lib/swcatalog/yaml", "/usr/share/swcatalog/yaml", "/var/lib/app-info/yaml", "/var/cache/app-info/yaml"]
        .iter()
        .map(|d| list(d, &yaml))
        .find(|v| !v.is_empty())
        .unwrap_or_else(|| list("/var/lib/apt/lists", &|n| n.contains("_dep11_Components-") && yaml(n)))
}

pub fn parse_file(path: &Path, on_app: impl FnMut(Component)) {
    let Ok(f) = std::fs::File::open(path) else { return };
    let lang = crate::paths::lang();
    if path.extension().is_some_and(|e| e == "gz") {
        parse(flate2::read::MultiGzDecoder::new(f), lang.as_deref(), on_app);
    } else {
        parse(f, lang.as_deref(), on_app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"---
File: DEP-11
Version: '1.0'
Origin: ubuntu-noble-universe
MediaBaseUrl: https://appstream.ubuntu.com/media/noble
Priority: 10
---
Type: font
ID: org.x.Font
Package: fonts-x
Name:
  C: X
---
Type: desktop-application
ID: org.gimp.GIMP
Package: gimp
Name:
  C: GNU Image Manipulation Program
  de: "Bildbearbeitung: \u00e4"
  es: Programa de manipulación de imágenes
Summary:
  C: Create images
  es: Crea imágenes
  es_MX: Otra
Description:
  C: >-
    <p>First
      part.</p>
    <ul><li>One</li></ul>
  fr: >-
    <p>Non: pas ça</p>

    <p>Encore.</p>
  es: >-
    <p>Primera parte.</p>
Developer:
  id: org.gimp
  name:
    C: The GIMP Team
Categories:
- Graphics
- 2DGraphics
Keywords:
  C:
  - Photoshop
  de:
  - Foto
Url:
  homepage: https://www.gimp.org/
Icon:
  cached:
  - name: gimp_gimp.png
    width: 64
    height: 64
  remote:
  - url: org/gimp/GIMP/abc/icons/64x64/gimp_gimp.png
    width: 64
    height: 64
  - url: org/gimp/GIMP/abc/icons/128x128/gimp_gimp.png
    width: 128
    height: 128
  stock: gimp
Launchable:
  desktop-id:
  - gimp.desktop
Screenshots:
- default: true
  thumbnails:
  - url: org/gimp/GIMP/abc/screenshots/image-1_752x423@1.png
    width: 752
    height: 423
  source-image:
    url: org/gimp/GIMP/abc/screenshots/image-1_orig.png
    width: 1920
    height: 1080
"#;

    #[test]
    fn lee_solo_las_apps_y_el_idioma_pedido() {
        let mut v = vec![];
        parse(SAMPLE.as_bytes(), Some("es"), |c| v.push(c));
        assert_eq!(v.len(), 1);
        let c = &v[0];
        assert_eq!(c.pkgname.as_deref(), Some("gimp"));
        assert_eq!(c.name, "Programa de manipulación de imágenes");
        assert_eq!(c.summary, "Crea imágenes");
        assert_eq!(c.description, vec!["Primera parte."]);
        assert_eq!(c.keywords, vec!["Photoshop", "GNU Image Manipulation Program"]);
        assert_eq!(c.origin, "ubuntu-noble-universe");
        assert_eq!(c.icon_remote.as_deref(), Some("https://appstream.ubuntu.com/media/noble/org/gimp/GIMP/abc/icons/128x128/gimp_gimp.png"));
        assert_eq!(c.screenshots, vec!["https://appstream.ubuntu.com/media/noble/org/gimp/GIMP/abc/screenshots/image-1_752x423@1.png"]);
        assert_eq!(c.launchable.as_deref(), Some("gimp.desktop"));
        assert_eq!(c.developer.as_deref(), Some("The GIMP Team"));
        assert_eq!(c.icons_cached, vec![(64, "gimp_gimp.png".to_string())]);
    }

    /// Con los ficheros de una distro: DEP11_DIR=carpeta cargo test -- --ignored dep11_real
    #[test]
    #[ignore]
    fn dep11_real() {
        let dir = std::env::var("DEP11_DIR").unwrap();
        let (mut n, t0) = (0, std::time::Instant::now());
        for f in std::fs::read_dir(dir).unwrap().flatten() {
            parse_file(&f.path(), |_| n += 1);
        }
        crate::note!("{n} apps en {:?}", t0.elapsed());
        assert!(n > 1000);
    }

    #[test]
    fn sin_traduccion_queda_el_original() {
        let mut v = vec![];
        parse(SAMPLE.as_bytes(), Some("pt"), |c| v.push(c));
        assert_eq!(v[0].name, "GNU Image Manipulation Program");
        assert_eq!(v[0].description, vec!["First part.", "• One"]);
    }
}
