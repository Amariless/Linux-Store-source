//! Lector de catálogos AppStream (XML, opcionalmente .gz). Los publican las
//! propias distros como paquete firmado (archlinux-appstream-data,
//! appstream-data en Fedora) y Flatpak en su remoto verificado.

use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

#[derive(Debug, Default, Clone)]
pub struct Component {
    pub id: String,
    pub pkgname: Option<String>,
    pub name: String,
    pub summary: String,
    pub description: Vec<String>,
    pub categories: Vec<String>,
    pub keywords: Vec<String>,
    /// (ancho, nombre de archivo) de iconos en caché.
    pub icons_cached: Vec<(u32, String)>,
    pub icon_remote: Option<String>,
    pub screenshots: Vec<String>,
    pub homepage: Option<String>,
    pub license: Option<String>,
    pub developer: Option<String>,
    pub origin: String,
    /// `<launchable type="desktop-id">`: el archivo .desktop.
    pub launchable: Option<String>,
    /// `<url type="donation">`.
    pub donate: Option<String>,
    /// `x-appcenter-suggested-price`: lo que el autor propone pagar.
    pub price: Option<u32>,
    /// `<bundle runtime="…">`: plataforma de Flatpak que necesita.
    pub runtime: Option<String>,
    /// Versión más nueva de `<releases>`.
    pub version: Option<String>,
    /// Año en que salió.
    pub year: Option<i64>,
}

/// Categorías principales de freedesktop (las que se muestran en Explorar).
pub const MAIN_CATEGORIES: &[&str] = &[
    "AudioVideo", "Development", "Education", "Game", "Graphics", "Network", "Office", "Science", "System", "Utility",
];

pub fn main_category(cats: &[String]) -> Option<String> {
    for c in cats {
        let c = match c.as_str() {
            "Audio" | "Video" => "AudioVideo",
            other => other,
        };
        if let Some(m) = MAIN_CATEGORIES.iter().find(|m| m.eq_ignore_ascii_case(c)) {
            return Some(m.to_string());
        }
    }
    None
}

fn attr(e: &BytesStart, name: &str) -> Option<String> {
    e.try_get_attribute(name)
        .ok()
        .flatten()
        .and_then(|a| a.unescape_value().ok().map(|v| v.into_owned()))
}

fn entity(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        _ => return None,
    })
}

fn collapse_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Texto de un elemento según su `xml:lang`: el original, una traducción al
/// idioma pedido (con su variante, «es» o «es_ES») u otra que se ignora.
#[derive(Clone, PartialEq)]
enum Lang {
    Base,
    Want(String),
    Skip,
}

/// Traducciones al idioma pedido de un componente (la primera variante que
/// aparece manda: no se mezclan párrafos de «es» y «es_MX»).
#[derive(Default)]
struct Localized {
    name: Option<String>,
    summary: Option<String>,
    variant: Option<String>,
    description: Vec<String>,
}

/// La primera versión de la lista es la más nueva.
fn newest(c: Option<&mut Component>, e: &BytesStart) {
    if let Some(c) = c.filter(|c| c.version.is_none()) {
        c.version = attr(e, "version");
        // En segundos o como fecha.
        c.year = attr(e, "timestamp").and_then(|t| t.parse::<i64>().ok()).map(|t| 1970 + t / 31_556_952).or_else(|| attr(e, "date")?.get(..4)?.parse().ok());
    }
}

/// Parsea un documento AppStream completo (textos en inglés).
pub fn parse<R: BufRead>(input: R) -> Vec<Component> {
    parse_lang(input, None)
}

/// Parsea un documento AppStream con los textos traducidos a `lang` («es»)
/// cuando los hay. El nombre original queda en las palabras clave.
pub fn parse_lang<R: BufRead>(input: R, lang: Option<&str>) -> Vec<Component> {
    let wanted = |l: &str| -> Lang {
        if l.is_empty() || l == "C" || l == "en" {
            return Lang::Base;
        }
        match lang {
            Some(w) if l == w || l.starts_with(&format!("{w}_")) || l.starts_with(&format!("{w}-")) => Lang::Want(l.to_string()),
            _ => Lang::Skip,
        }
    };
    let mut loc = Localized::default();
    let mut reader = Reader::from_reader(input);
    reader.config_mut().trim_text(false);
    let mut buf = Vec::new();
    let mut out = Vec::new();
    let mut origin = String::new();
    let mut cur: Option<Component> = None;
    let mut keep = false;
    // Pila de elementos abiertos dentro del componente, con su idioma (el
    // suyo o el heredado del padre).
    let mut stack: Vec<(String, Lang)> = Vec::new();
    let mut text = String::new();
    let mut shot_kind: Option<String> = None;
    let mut icon_meta: Option<(String, u32)> = None;
    let mut url_kind: Option<String> = None;
    let mut launch_kind: Option<String> = None;
    let mut value_key: Option<String> = None;

    loop {
        let ev = match reader.read_event_into(&mut buf) {
            Ok(Event::Eof) | Err(_) => break,
            Ok(ev) => ev,
        };
        match ev {
            Event::Start(e) => {
                let name = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                if name == "components" {
                    origin = attr(&e, "origin").unwrap_or_default();
                    continue;
                }
                if name == "component" && cur.is_none() {
                    let t = attr(&e, "type").unwrap_or_default();
                    keep = matches!(t.as_str(), "desktop-application" | "desktop");
                    cur = Some(Component { origin: origin.clone(), ..Default::default() });
                    loc = Localized::default();
                    stack.clear();
                    stack.push(("component".into(), Lang::Base));
                    continue;
                }
                if cur.is_none() {
                    continue;
                }
                let translated = match attr(&e, "xml:lang") {
                    Some(l) => wanted(&l),
                    None => stack.last().map(|s| s.1.clone()).unwrap_or(Lang::Base),
                };
                match name.as_str() {
                    "image" => {
                        shot_kind = attr(&e, "type");
                    }
                    "icon" => {
                        let w = attr(&e, "width").and_then(|w| w.parse().ok()).unwrap_or(0);
                        icon_meta = Some((attr(&e, "type").unwrap_or_default(), w));
                    }
                    "url" => url_kind = attr(&e, "type"),
                    "launchable" => launch_kind = attr(&e, "type"),
                    "value" => value_key = attr(&e, "key"),
                    "bundle" => {
                        if let (Some(c), Some(r)) = (cur.as_mut(), attr(&e, "runtime")) {
                            c.runtime = Some(r);
                        }
                    }
                    "release" => newest(cur.as_mut(), &e),
                    _ => {}
                }
                // Dentro de <p>/<li> los elementos en línea (<em>, <code>) no
                // cortan el texto del párrafo.
                let in_para = stack.iter().any(|s| s.0 == "p" || s.0 == "li");
                if matches!(name.as_str(), "p" | "li") || !in_para {
                    text.clear();
                }
                stack.push((name, translated));
            }
            Event::Empty(e) if e.local_name().as_ref() == b"release" => newest(cur.as_mut(), &e),
            Event::Text(t) => {
                if cur.is_some() {
                    if let Ok(s) = t.decode() {
                        text.push_str(&s);
                    }
                }
            }
            Event::GeneralRef(r) => {
                if cur.is_some() {
                    if let Ok(Some(c)) = r.resolve_char_ref() {
                        text.push(c);
                    } else if let Ok(n) = r.decode() {
                        if let Some(c) = entity(&n) {
                            text.push(c);
                        }
                    }
                }
            }
            Event::CData(t) => {
                if cur.is_some() {
                    text.push_str(&String::from_utf8_lossy(&t));
                }
            }
            Event::End(e) => {
                let name = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                if name == "component" {
                    if let Some(mut c) = cur.take() {
                        let l = std::mem::take(&mut loc);
                        if let Some(n) = l.name.filter(|n| !n.is_empty() && *n != c.name) {
                            // Se sigue encontrando por su nombre original.
                            c.keywords.push(std::mem::replace(&mut c.name, n));
                        }
                        if let Some(s) = l.summary.filter(|s| !s.is_empty()) {
                            c.summary = s;
                        }
                        // Solo si está traducida entera: media descripción en
                        // español es peor que la completa en inglés.
                        if !l.description.is_empty() && l.description.len() >= c.description.len() {
                            c.description = l.description;
                        }
                        if keep && !c.id.is_empty() && !c.name.is_empty() {
                            out.push(c);
                        }
                    }
                    stack.clear();
                    continue;
                }
                let Some(c) = cur.as_mut() else { continue };
                let Some((top, translated)) = stack.pop() else { continue };
                if top != name || translated == Lang::Skip {
                    text.clear();
                    continue;
                }
                if let Lang::Want(variant) = translated {
                    // Solo textos: el resto (iconos, capturas…) no se traduce.
                    let inline = !matches!(name.as_str(), "p" | "li") && stack.iter().any(|s| s.0 == "p" || s.0 == "li");
                    if inline {
                        continue;
                    }
                    let parent = stack.last().map(|s| s.0.as_str()).unwrap_or("");
                    let value = collapse_ws(&text);
                    match (parent, name.as_str()) {
                        ("component", "name") if loc.name.is_none() => loc.name = Some(value),
                        ("component", "summary") if loc.summary.is_none() => loc.summary = Some(value),
                        ("keywords", "keyword") => c.keywords.push(value),
                        // Solo el primer idioma que aparece: no mezclar párrafos.
                        (_, "p") | (_, "li")
                            if stack.iter().any(|s| s.0 == "description") && !value.is_empty() && *loc.variant.get_or_insert_with(|| variant.clone()) == variant =>
                        {
                            loc.description.push(if name == "li" { format!("• {value}") } else { value });
                        }
                        _ => {}
                    }
                    text.clear();
                    continue;
                }
                let inline = !matches!(name.as_str(), "p" | "li") && stack.iter().any(|s| s.0 == "p" || s.0 == "li");
                if inline {
                    continue;
                }
                let parent = stack.last().map(|s| s.0.as_str()).unwrap_or("");
                let value = collapse_ws(&text);
                match (parent, name.as_str()) {
                    ("component", "id") => c.id = value.clone(),
                    ("component", "pkgname") => c.pkgname = Some(value.clone()),
                    ("component", "launchable") => {
                        if launch_kind.take().as_deref() == Some("desktop-id") && c.launchable.is_none() && value.ends_with(".desktop") {
                            c.launchable = Some(value.clone());
                        }
                    }
                    ("component", "name") => c.name = value.clone(),
                    ("component", "summary") => c.summary = value.clone(),
                    ("component", "project_license") => c.license = Some(value.clone()),
                    ("component", "developer_name") | ("developer", "name") => c.developer = Some(value.clone()),
                    ("categories", "category") => c.categories.push(value.clone()),
                    ("keywords", "keyword") => c.keywords.push(value.clone()),
                    ("component", "url") => {
                        match url_kind.as_deref() {
                            Some("homepage") if value.starts_with("https://") => c.homepage = Some(value.clone()),
                            Some("donation") if value.starts_with("https://") => c.donate = Some(value.clone()),
                            _ => {}
                        }
                    }
                    ("custom", "value") => {
                        if value_key.take().as_deref() == Some("x-appcenter-suggested-price") {
                            c.price = value.parse().ok().filter(|p| *p > 0);
                        }
                    }
                    ("component", "icon") => {
                        if let Some((kind, w)) = icon_meta.take() {
                            match kind.as_str() {
                                "cached" => c.icons_cached.push((w, value.clone())),
                                "remote" if value.starts_with("https://") => c.icon_remote = Some(value.clone()),
                                _ => {}
                            }
                        }
                    }
                    ("screenshot", "image") => {
                        let kind = shot_kind.take().unwrap_or_default();
                        if value.starts_with("https://") && (kind == "source" || c.screenshots.len() < 6)
                            && !c.screenshots.contains(&value) {
                                c.screenshots.push(value.clone());
                            }
                    }
                    (_, "p") | (_, "li") if stack.iter().any(|s| s.0 == "description")
                        && !value.is_empty() => {
                            c.description.push(if name == "li" { format!("• {value}") } else { value.clone() });
                        }
                    _ => {}
                }
                text.clear();
            }
            _ => {}
        }
        buf.clear();
    }
    out
}

/// Un catálogo descargado, comprimido con gzip. None si no ha llegado entero o
/// al descomprimirlo pasa de `max`: con la mitad de la lista se borraría del
/// índice la otra mitad.
pub fn parse_gz(data: &[u8], max: u64) -> Option<Vec<Component>> {
    /// Deja pasar lo que se lee y se queda con el final.
    struct Tail<R>(R, Vec<u8>);
    impl<R: Read> Read for &mut Tail<R> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let n = self.0.read(buf)?;
            self.1.extend_from_slice(&buf[..n]);
            let extra = self.1.len().saturating_sub(64);
            self.1.drain(..extra);
            Ok(n)
        }
    }
    let mut r = Tail(flate2::read::GzDecoder::new(data).take(max), vec![]);
    let v = parse_lang(BufReader::new(&mut r), crate::paths::lang().as_deref());
    let whole = r.1.windows(13).any(|w| w == b"</components>");
    whole.then_some(v)
}

pub fn parse_file(path: &Path) -> Vec<Component> {
    let Ok(f) = std::fs::File::open(path) else { return vec![] };
    let gz = path.extension().is_some_and(|e| e == "gz");
    let r: Box<dyn Read> = if gz { Box::new(flate2::read::GzDecoder::new(f)) } else { Box::new(f) };
    parse_lang(BufReader::with_capacity(256 * 1024, r), crate::paths::lang().as_deref())
}

/// Directorios donde las distros dejan su catálogo AppStream.
const XML_DIRS: &[&str] = &["/usr/share/swcatalog/xml", "/usr/share/app-info/xmls", "/var/cache/swcatalog/xml", "/var/cache/app-info/xmls"];
const ICON_DIRS: &[&str] = &["/usr/share/swcatalog/icons", "/usr/share/app-info/icons", "/var/cache/swcatalog/icons", "/var/cache/app-info/icons", "/var/lib/swcatalog/icons", "/var/lib/app-info/icons"];

/// Raíces de las que se permite servir iconos locales.
pub fn icon_roots() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = ICON_DIRS.iter().map(PathBuf::from).collect();
    v.push(PathBuf::from("/var/lib/flatpak/appstream"));
    v.push(crate::paths::data_home().join("flatpak/appstream"));
    v.push(PathBuf::from("/usr/share/icons"));
    v.push(crate::paths::data_home().join("icons"));
    v.push(PathBuf::from("/usr/share/pixmaps"));
    v
}

pub fn system_catalog_files() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for d in XML_DIRS {
        let Ok(rd) = std::fs::read_dir(d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let n = p.to_string_lossy();
            if n.ends_with(".xml") || n.ends_with(".xml.gz") {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

/// Ruta local del mejor icono en caché (prefiere 128 px).
pub fn resolve_cached_icon(c: &Component) -> Option<String> {
    let mut icons = c.icons_cached.clone();
    icons.sort_by_key(|(w, _)| if *w == 128 { 0 } else if *w > 128 { 1 } else { 1000 - *w as i32 });
    for (w, name) in icons {
        if name.contains('/') || name.contains("..") {
            continue;
        }
        for root in ICON_DIRS {
            for size in [format!("{w}x{w}"), "128x128".into(), "64x64".into()] {
                let p = Path::new(root).join(&c.origin).join(&size).join(&name);
                if p.is_file() {
                    return Some(p.to_string_lossy().into_owned());
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = r#"<?xml version="1.0"?>
<components version="1.0" origin="archlinux-arch-extra">
<component type="desktop-application">
  <id>org.gimp.GIMP</id>
  <name>GNU Image Manipulation Program</name>
  <name xml:lang="es">Programa de manipulación</name>
  <summary>Create images &amp; edit photographs</summary>
  <description>
    <p>GIMP is an <em>image</em> editor.</p>
    <p xml:lang="es">Traducción</p>
    <ul><li>Layers</li><li>Filters</li></ul>
  </description>
  <pkgname>gimp</pkgname>
  <icon type="cached" width="64" height="64">gimp_gimp.png</icon>
  <icon type="cached" width="128" height="128">gimp_gimp.png</icon>
  <icon type="remote">https://example.org/i.png</icon>
  <categories><category>Graphics</category><category>2DGraphics</category></categories>
  <keywords><keyword>photo</keyword><keyword xml:lang="es">foto</keyword></keywords>
  <url type="homepage">https://www.gimp.org/</url>
  <url type="bugtracker">https://gitlab.gnome.org/</url>
  <project_license>GPL-3.0+</project_license>
  <developer><name>The GIMP Team</name></developer>
  <screenshots>
    <screenshot type="default"><image type="source">https://shots.example/1.png</image><image type="thumbnail" width="224">https://shots.example/1t.png</image></screenshot>
    <screenshot><image type="source">http://inseguro.example/2.png</image></screenshot>
  </screenshots>
</component>
<component type="font"><id>font.x</id><name>Fuente</name></component>
<component type="desktop-application"><id>sin.nombre</id></component>
</components>"#;

    #[test]
    fn textos_traducidos() {
        let v = parse_lang(XML.as_bytes(), Some("es"));
        let c = &v[0];
        assert_eq!(c.name, "Programa de manipulación");
        // El nombre original se sigue encontrando al buscar.
        assert!(c.keywords.contains(&"GNU Image Manipulation Program".to_string()));
        assert!(c.keywords.contains(&"foto".to_string()) && c.keywords.contains(&"photo".to_string()));
        // Sin resumen traducido: el original. Descripción a medias: la original entera.
        assert_eq!(c.summary, "Create images & edit photographs");
        assert_eq!(c.description.len(), 3);
        // Otro idioma: nada traducido.
        assert_eq!(parse_lang(XML.as_bytes(), Some("de"))[0].name, "GNU Image Manipulation Program");
        let full = r#"<components origin="x"><component type="desktop-application"><id>a.b.C</id>
            <name>Maps</name><summary>Find places</summary><summary xml:lang="es_MX">Buscar lugares (MX)</summary><summary xml:lang="es">Buscar lugares</summary>
            <description><p>One</p><p>Two</p></description>
            <description xml:lang="es_ES"><p>Uno</p><p>Dos</p></description>
            <description xml:lang="es"><p>Otro</p></description>
        </component></components>"#;
        let c = &parse_lang(full.as_bytes(), Some("es"))[0];
        assert_eq!(c.summary, "Buscar lugares (MX)", "la primera variante");
        assert_eq!(c.description, vec!["Uno", "Dos"], "sin mezclar variantes");
    }

    #[test]
    fn parsea_componente() {
        let v = parse(XML.as_bytes());
        assert_eq!(v.len(), 1, "solo apps de escritorio con nombre");
        let c = &v[0];
        assert_eq!(c.id, "org.gimp.GIMP");
        assert_eq!(c.name, "GNU Image Manipulation Program");
        assert_eq!(c.summary, "Create images & edit photographs");
        assert_eq!(c.pkgname.as_deref(), Some("gimp"));
        assert_eq!(c.origin, "archlinux-arch-extra");
        assert_eq!(c.description, vec!["GIMP is an image editor.", "• Layers", "• Filters"]);
        assert_eq!(c.keywords, vec!["photo"]);
        assert_eq!(c.homepage.as_deref(), Some("https://www.gimp.org/"));
        assert_eq!(c.developer.as_deref(), Some("The GIMP Team"));
        assert_eq!(c.license.as_deref(), Some("GPL-3.0+"));
        assert_eq!(c.icons_cached.len(), 2);
        // Las capturas http se descartan.
        assert!(c.screenshots.iter().all(|s| s.starts_with("https://")));
        assert!(c.screenshots.contains(&"https://shots.example/1.png".to_string()));
        assert_eq!(main_category(&c.categories).as_deref(), Some("Graphics"));
    }

    #[test]
    fn categorias() {
        assert_eq!(main_category(&["Audio".into()]).as_deref(), Some("AudioVideo"));
        assert_eq!(main_category(&["2DGraphics".into(), "game".into()]).as_deref(), Some("Game"));
        assert_eq!(main_category(&["Foo".into()]), None);
    }
}
