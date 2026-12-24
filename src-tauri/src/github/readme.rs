//! El README de un proyecto, como bloques de texto. GitHub ya lo da en HTML
//! saneado; aquí se queda solo en textos, enlaces e imágenes con una forma
//! fija, que la interfaz pinta sin insertar nunca HTML de fuera.

use serde::Serialize;

#[derive(Serialize, Clone, Debug, PartialEq, Default)]
pub struct Link {
    pub url: String,
    /// file: un archivo · maybe: parece una descarga · releases: las
    /// versiones de este proyecto · flathub: una app de Flathub · web.
    pub kind: &'static str,
    /// Id de la app (solo flathub).
    pub id: Option<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq, Default)]
pub struct Span {
    pub text: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub bold: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub code: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<Link>,
    /// Dirección de la imagen (entonces `text` es su descripción).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub img: Option<String>,
    /// Ancho que pide el README, en píxeles.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
}

#[derive(Serialize, Clone, Debug, PartialEq, Default)]
pub struct Block {
    /// h | p | li | quote | code | table | hr
    pub t: &'static str,
    /// Nivel del título o sangría de la lista.
    pub level: u8,
    /// El README lo pide centrado.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub center: bool,
    pub spans: Vec<Span>,
    /// Filas y celdas (solo table).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<Vec<Vec<Span>>>,
}

const MAX_BLOCKS: usize = 500;

/// Servidores de GitHub de los que se sirven imágenes. Las de fuera ya vienen
/// pasadas por camo, su intermediario: nadie más ve quién mira el README.
const IMG_HOSTS: &[&str] = &["camo.githubusercontent.com", "raw.githubusercontent.com", "user-images.githubusercontent.com", "private-user-images.githubusercontent.com", "github.com", "img.itch.zone"];

fn entity(e: &str) -> Option<char> {
    Some(match e {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        "copy" => '©',
        "mdash" => '—',
        "ndash" => '–',
        "hellip" => '…',
        "bull" => '•',
        _ => {
            let n = e.strip_prefix('#')?;
            let v = match n.strip_prefix(['x', 'X']) {
                Some(h) => u32::from_str_radix(h, 16).ok()?,
                None => n.parse().ok()?,
            };
            char::from_u32(v)?
        }
    })
}

pub fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        match rest.find(';').filter(|j| *j <= 10).and_then(|j| entity(&rest[1..j]).map(|c| (c, j))) {
            Some((c, j)) => {
                out.push(c);
                rest = &rest[j + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Una etiqueta: nombre, si cierra y sus atributos.
struct Tag<'a> {
    name: String,
    close: bool,
    raw: &'a str,
}

impl Tag<'_> {
    fn attr(&self, key: &str) -> Option<String> {
        let mut rest = self.raw;
        while let Some(i) = rest.find('=') {
            let name = rest[..i].trim().rsplit(|c: char| c.is_whitespace()).next().unwrap_or("");
            let v = rest[i + 1..].trim_start();
            let (val, after) = match v.chars().next() {
                Some(q @ ('"' | '\'')) => v[1..].split_once(q)?,
                _ => v.split_once(char::is_whitespace).unwrap_or((v, "")),
            };
            if name.eq_ignore_ascii_case(key) {
                return Some(unescape(val));
            }
            rest = after;
        }
        None
    }
}

/// Fin de la etiqueta que empieza en `s[0] == '<'`, sin contar los `>` que
/// van dentro de un atributo.
fn tag_end(s: &str) -> Option<usize> {
    let mut quote = None;
    for (i, b) in s.bytes().enumerate() {
        match (quote, b) {
            (None, b'"' | b'\'') => quote = Some(b),
            (Some(q), _) if q == b => quote = None,
            (None, b'>') => return Some(i),
            _ => {}
        }
    }
    None
}

fn percent_free(url: &str) -> bool {
    !url.chars().any(|c| c.is_control() || c.is_whitespace() || "\"<>\\^`{|}".contains(c))
}

/// Dirección absoluta de un enlace del README. None para las que no llevan a
/// ninguna parte (secciones de la misma página, correos…).
pub fn resolve(href: &str, repo: &str) -> Option<String> {
    let h = href.trim();
    if h.is_empty() || h.starts_with('#') {
        return None;
    }
    let url = if h.starts_with("https://") || h.starts_with("http://") {
        h.to_string()
    } else if let Some(r) = h.strip_prefix("//") {
        format!("https://{r}")
    } else if h.split('/').next().is_some_and(|s| s.contains(':')) {
        return None; // mailto:, javascript:, data:…
    } else {
        // Relativa al repositorio. «../../releases» es un truco habitual.
        let up = h.strip_prefix("../../");
        match up {
            Some(r) => format!("https://github.com/{repo}/{r}"),
            None => format!("https://github.com/{repo}/blob/HEAD/{}", h.trim_start_matches("./").trim_start_matches('/')),
        }
    };
    percent_free(&url).then_some(url)
}

/// En otros idiomas. «Download» se busca como palabra suelta: «Downloader» es
/// parte del nombre de muchos programas y «Downloads: 12 k», un contador.
const DOWNLOAD_WORDS: &[&str] = &["descarg", "télécharg", "telecharg", "herunterlad", "baixar", "scarica", "скача", "下载", "下載", "ダウンロード"];

/// A qué lleva un enlace. `label`: su texto y la descripción de su imagen.
pub fn classify(url: &str, label: &str, repo: &str) -> Link {
    let web = |url: String, kind: &'static str| Link { url, kind, id: None };
    let path = url.split("://").nth(1).and_then(|r| r.find('/').map(|i| &r[i..])).unwrap_or("/");
    let path = path.split(['?', '#']).next().unwrap_or("/");
    let host = crate::http::https_host(url).unwrap_or_default();
    if host == "flathub.org" && path.contains("/apps/") {
        let id = path.trim_end_matches('/').rsplit('/').next().unwrap_or("");
        if crate::exec::valid_flatpak_id(id) {
            return Link { url: url.into(), kind: "flathub", id: Some(id.into()) };
        }
    }
    if host == "github.com" {
        let own = path.to_ascii_lowercase();
        let rest = own.strip_prefix(&format!("/{}/releases", repo.to_ascii_lowercase()));
        if rest.is_some_and(|r| r.is_empty() || r == "/" || r == "/latest" || r == "/latest/" || r.starts_with("/tag/")) {
            return web(url.into(), "releases");
        }
        if path.contains("/blob/") && super::assets::looks_like_file(path) {
            // /blob/ es la página que enseña el archivo; /raw/, el archivo.
            return web(url.replacen("/blob/", "/raw/", 1), "file");
        }
    }
    if url.starts_with("https://") && super::assets::looks_like_file(path) {
        return web(url.into(), "file");
    }
    let l = label.to_lowercase();
    let says = l.split(|c: char| !c.is_alphanumeric()).any(|w| w == "download") || DOWNLOAD_WORDS.iter().any(|w| l.contains(w));
    if url.starts_with("https://") && host != "github.com" && says {
        return web(url.into(), "maybe");
    }
    web(url.into(), "web")
}

fn image_url(src: &str, repo: &str) -> Option<String> {
    let url = resolve(src, repo)?;
    let blob = format!("https://github.com/{repo}/blob/");
    let raw = format!("https://github.com/{repo}/raw/");
    let url = match url.strip_prefix(&blob).or_else(|| url.strip_prefix(&raw)) {
        Some(r) => format!("https://raw.githubusercontent.com/{repo}/{}", r.split('?').next().unwrap_or(r)),
        None => url,
    };
    crate::http::host_allowed(&url, IMG_HOSTS).then_some(url)
}

/// ¿El enlace lleva a una imagen (no a una página)?
fn is_picture(url: &str) -> bool {
    let path = url.split(['?', '#']).next().unwrap_or("").to_ascii_lowercase();
    crate::http::host_allowed(url, &IMG_HOSTS[..4]) || path.starts_with("https://github.com/user-attachments/") || [".png", ".jpg", ".jpeg", ".gif", ".webp", ".svg", ".avif"].iter().any(|e| path.ends_with(e))
}

/// La imagen del README que parece el logo de la app: la primera que se llama
/// así. Que sea cuadrada lo mira la interfaz al cargarla.
pub fn logo(blocks: &[Block], name: &str) -> Option<String> {
    let name = name.to_lowercase();
    spans(&blocks[..blocks.len().min(12)])
        .filter_map(|s| Some((s.img.as_ref()?, s)))
        .find(|(u, s)| {
            let t = format!("{} {}", u.rsplit('/').next().unwrap_or(""), s.text).to_lowercase();
            !["badge", "banner", "screenshot", "shield", "build", "license", "release", "download", "version"].iter().any(|w| t.contains(w)) && (t.contains("logo") || t.contains("icon") || s.text.to_lowercase() == name)
        })
        .map(|(u, _)| u.clone())
}

struct Builder<'a> {
    repo: &'a str,
    out: Vec<Block>,
    cur: Block,
    bold: u32,
    code: u32,
    /// Enlace abierto: dirección y dónde empiezan sus trozos.
    link: Option<(String, usize)>,
    /// Listas abiertas: contador si es numerada.
    lists: Vec<Option<u32>>,
    quote: u32,
    /// Bloques abiertos que cuentan para centrar: (etiqueta, centrado).
    aligned: Vec<(String, bool)>,
    table: Option<Vec<Vec<Vec<Span>>>>,
}

impl Builder<'_> {
    fn close_link(&mut self) {
        let Some((url, from)) = self.link.take() else { return };
        let from = from.min(self.cur.spans.len());
        let label: String = self.cur.spans[from..].iter().map(|s| s.text.as_str()).collect::<Vec<_>>().join(" ");
        let link = classify(&url, &label, self.repo);
        for s in &mut self.cur.spans[from..] {
            if !s.text.trim().is_empty() || s.img.is_some() {
                // GitHub envuelve cada imagen en un enlace a sí misma: se ve
                // en grande aquí, no en el navegador.
                if s.img.is_some() && link.kind == "web" && is_picture(&link.url) {
                    continue;
                }
                s.link = Some(link.clone());
            }
        }
    }

    /// Los trozos del bloque en curso, sin espacios a los lados.
    fn take_spans(&mut self) -> Vec<Span> {
        let open = self.link.as_ref().map(|l| l.0.clone());
        self.close_link();
        let mut v = std::mem::take(&mut self.cur.spans);
        self.link = open.map(|u| (u, 0));
        while v.first().is_some_and(|s| s.img.is_none() && s.text.trim().is_empty()) {
            v.remove(0);
        }
        while v.last().is_some_and(|s| s.img.is_none() && s.text.trim().is_empty()) {
            v.pop();
        }
        if let Some(f) = v.first_mut().filter(|s| s.img.is_none()) {
            f.text = f.text.trim_start().to_string();
        }
        v
    }

    fn flush(&mut self) {
        // Dentro de una tabla, todo va a la celda en curso.
        if self.table.is_some() {
            return;
        }
        let spans = self.take_spans();
        let (t, level) = (self.cur.t, self.cur.level);
        self.cur = Block { t: if self.quote > 0 { "quote" } else { "p" }, ..Default::default() };
        if !spans.is_empty() && self.out.len() < MAX_BLOCKS {
            let center = self.aligned.last().is_some_and(|a| a.1) && matches!(t, "h" | "p");
            self.out.push(Block { t, level, center, spans, rows: vec![] });
        }
    }

    /// El primer párrafo de un punto de lista es el propio punto.
    fn flush_unless_item(&mut self) {
        if !(self.cur.t == "li" && self.cur.spans.is_empty()) {
            self.flush();
        }
    }

    fn text(&mut self, raw: &str, pre: bool) {
        let s = unescape(raw);
        let s = if pre {
            s
        } else {
            // Espacios seguidos, uno solo; también entre trozos.
            let after_space = self.cur.spans.last().is_none_or(|p| p.img.is_none() && p.text.ends_with(' '));
            let mut out = String::new();
            for c in s.chars() {
                let c = if c.is_whitespace() && c != '\u{a0}' { ' ' } else { c };
                if c != ' ' || !(out.ends_with(' ') || out.is_empty() && after_space) {
                    out.push(c);
                }
            }
            out
        };
        if s.is_empty() {
            return;
        }
        let (bold, code) = (self.bold > 0, self.code > 0 && !pre);
        let fresh = self.link.as_ref().is_some_and(|l| l.1 == self.cur.spans.len());
        match self.cur.spans.last_mut() {
            Some(p) if !fresh && p.img.is_none() && p.link.is_none() && p.bold == bold && p.code == code => p.text.push_str(&s),
            _ => self.cur.spans.push(Span { text: s, bold, code, ..Default::default() }),
        }
    }
}

/// HTML de GitHub → bloques.
pub fn blocks(html: &str, repo: &str) -> Vec<Block> {
    let mut b = Builder { repo, out: vec![], cur: Block { t: "p", ..Default::default() }, bold: 0, code: 0, link: None, lists: vec![], quote: 0, aligned: vec![], table: None };
    let mut rest = html;
    let mut pre = false;
    while !rest.is_empty() && b.out.len() < MAX_BLOCKS {
        let Some(i) = rest.find('<') else {
            b.text(rest, pre);
            break;
        };
        if i > 0 {
            b.text(&rest[..i], pre);
            rest = &rest[i..];
        }
        if rest.starts_with("<!--") {
            rest = rest.find("-->").map(|j| &rest[j + 3..]).unwrap_or("");
            continue;
        }
        let Some(end) = tag_end(rest) else { break };
        let inner = &rest[1..end];
        rest = &rest[end + 1..];
        let close = inner.starts_with('/');
        let inner = inner.trim_start_matches('/');
        let name: String = inner.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-').collect::<String>().to_ascii_lowercase();
        let tag = Tag { raw: &inner[name.len()..], name, close };
        let step = |n: &mut u32| *n = if close { n.saturating_sub(1) } else { *n + 1 };
        if matches!(tag.name.as_str(), "p" | "div" | "center" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6") {
            // Lo que se cierra aún va con la alineación de dentro.
            b.flush_unless_item();
            if close {
                if let Some(i) = b.aligned.iter().rposition(|a| a.0 == tag.name) {
                    b.aligned.truncate(i);
                }
            } else {
                let on = match tag.attr("align") {
                    Some(a) => a.eq_ignore_ascii_case("center"),
                    None => tag.name == "center" || b.aligned.last().is_some_and(|a| a.1),
                };
                b.aligned.push((tag.name.clone(), on));
            }
        }
        match tag.name.as_str() {
            // Nada de lo que hay dentro es texto.
            "svg" | "script" | "style" | "template" | "video" if !tag.close => {
                let end = format!("</{}>", tag.name);
                rest = rest.find(&end).map(|j| &rest[j + end.len()..]).unwrap_or("");
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                b.flush();
                if !tag.close && b.table.is_none() {
                    b.cur.t = "h";
                    b.cur.level = tag.name.as_bytes()[1] - b'0';
                }
            }
            "p" | "div" | "details" | "summary" | "center" | "section" | "dl" | "dt" | "dd" | "article" => b.flush_unless_item(),
            "blockquote" => {
                b.flush();
                step(&mut b.quote);
                b.cur.t = if b.quote > 0 { "quote" } else { "p" };
            }
            "ul" | "ol" => {
                b.flush();
                if tag.close {
                    b.lists.pop();
                } else {
                    b.lists.push((tag.name == "ol").then(|| tag.attr("start").and_then(|s| s.parse().ok()).unwrap_or(1)));
                }
            }
            "li" => {
                b.flush();
                if !tag.close && b.table.is_none() {
                    b.cur.t = "li";
                    b.cur.level = b.lists.len().clamp(1, 6) as u8;
                    if let Some(Some(n)) = b.lists.last_mut() {
                        let label = format!("{n}. ");
                        *n += 1;
                        b.cur.spans.push(Span { text: label, ..Default::default() });
                    }
                }
            }
            "pre" => {
                b.flush();
                pre = !tag.close;
                if pre {
                    b.cur.t = "code";
                }
            }
            "code" | "kbd" | "samp" => step(&mut b.code),
            "strong" | "b" => step(&mut b.bold),
            "br" => {
                if b.cur.spans.last().is_some_and(|s| s.img.is_none()) {
                    b.text("\n", true);
                }
            }
            "hr" => {
                b.flush();
                if b.table.is_none() {
                    b.out.push(Block { t: "hr", ..Default::default() });
                }
            }
            "table" => {
                if tag.close {
                    if let Some(rows) = b.table.take() {
                        let rows: Vec<_> = rows.into_iter().filter(|r| r.iter().any(|c| !c.is_empty())).collect();
                        if !rows.is_empty() {
                            b.out.push(Block { t: "table", rows, ..Default::default() });
                        }
                    }
                    b.cur = Block { t: "p", ..Default::default() };
                } else if b.table.is_none() {
                    b.flush();
                    b.table = Some(vec![]);
                }
            }
            "tr" if !tag.close => {
                if let Some(t) = &mut b.table {
                    t.push(vec![]);
                }
            }
            "td" | "th" => {
                if b.table.is_some() {
                    let spans = b.take_spans();
                    if tag.close {
                        if let Some(r) = b.table.as_mut().and_then(|t| t.last_mut()) {
                            r.push(spans);
                        }
                    }
                }
            }
            "a" => {
                b.close_link();
                if !tag.close {
                    if let Some(u) = tag.attr("href").and_then(|h| resolve(&h, repo)) {
                        b.link = Some((u, b.cur.spans.len()));
                    }
                }
            }
            "img" => {
                let alt = tag.attr("alt").unwrap_or_default();
                let width = tag.attr("width").and_then(|w| w.trim_end_matches("px").parse().ok()).filter(|w| (1..=2000).contains(w));
                match tag.attr("src").and_then(|s| image_url(&s, repo)) {
                    Some(u) => b.cur.spans.push(Span { text: alt, img: Some(u), width, ..Default::default() }),
                    None if !alt.is_empty() => b.text(&alt, false),
                    None => {}
                }
            }
            _ => {}
        }
    }
    b.table = None;
    b.flush();
    b.out
}

/// Direcciones de las imágenes (para permitirlas en media://).
pub fn images(blocks: &[Block]) -> impl Iterator<Item = String> + '_ {
    spans(blocks).filter_map(|s| s.img.clone())
}

pub fn spans(blocks: &[Block]) -> impl Iterator<Item = &Span> {
    blocks.iter().flat_map(|b| b.spans.iter().chain(b.rows.iter().flatten().flatten()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: &str = "autor/app";

    #[test]
    fn parrafos_titulos_y_listas() {
        let h = r##"<div id="readme"><article><div class="markdown-heading"><h1 dir="auto">Mi &amp; app</h1><a class="anchor" href="#mi"><svg viewBox="0 0 16 16"><path d="m7 > 1"></path></svg></a></div>
<p dir="auto">Hola   <strong>mundo</strong>
 y <code>cosas</code>.</p><ul><li>uno</li><li><p>dos</p><ul><li>tres</li></ul></li></ul><ol start="3"><li>c</li></ol><pre><code>a
  b</code></pre></article></div>"##;
        let b = blocks(h, R);
        let v: Vec<(&str, u8, String)> = b.iter().map(|b| (b.t, b.level, b.spans.iter().map(|s| s.text.as_str()).collect())).collect();
        assert_eq!(
            v,
            [
                ("h", 1, "Mi & app".into()),
                ("p", 0, "Hola mundo y cosas.".into()),
                ("li", 1, "uno".into()),
                ("li", 1, "dos".into()),
                ("li", 2, "tres".into()),
                ("li", 1, "3. c".into()),
                ("code", 0, "a\n  b".into()),
            ]
        );
        assert!(b[1].spans[1].bold && b[1].spans[3].code);
    }

    #[test]
    fn nada_ejecutable() {
        let b = blocks(r#"<p><script>alert(1)</script><a href="javascript:alert(1)">x</a> <a href="data:text/html,y">y</a><img src="https://evil.example/p.png" alt="foto"></p>"#, R);
        let s: Vec<&Span> = spans(&b).collect();
        assert!(s.iter().all(|s| s.link.is_none() && s.img.is_none()), "{s:?}");
        assert!(!format!("{b:?}").contains("alert"));
    }

    #[test]
    fn enlaces() {
        let k = |u: &str, l: &str| classify(u, l, R).kind;
        assert_eq!(k("https://github.com/Autor/App/releases/latest", "x"), "releases");
        assert_eq!(k("https://github.com/otro/app/releases/latest", "x"), "web");
        assert_eq!(k("https://github.com/autor/app/releases/download/v1/App.AppImage", "x"), "file");
        assert_eq!(k("https://dl.example.com/App-1.deb?x=1", "x"), "file");
        assert_eq!(k("https://example.com/get", "Download for Linux"), "maybe");
        assert_eq!(k("https://example.com/stats", "Downloads 12k"), "web");
        assert_eq!(k("https://trendshift.io/x", "autor/ytDownloader | Trendshift"), "web");
        assert_eq!(k("http://dl.example.com/App-1.deb", "Download"), "web", "sin https no se descarga");
        let f = classify("https://flathub.org/apps/org.gimp.GIMP", "x", R);
        assert_eq!((f.kind, f.id.as_deref()), ("flathub", Some("org.gimp.GIMP")));
        assert_eq!(classify("https://github.com/autor/app/blob/main/dist/a.deb", "", R).url, "https://github.com/autor/app/raw/main/dist/a.deb");
    }

    #[test]
    fn direcciones_relativas() {
        assert_eq!(resolve("../../releases", R).as_deref(), Some("https://github.com/autor/app/releases"));
        assert_eq!(resolve("docs/a.md", R).as_deref(), Some("https://github.com/autor/app/blob/HEAD/docs/a.md"));
        assert_eq!(resolve("#x", R), None);
        assert_eq!(resolve("mailto:a@b.c", R), None);
        assert_eq!(image_url("img/a.png", R).as_deref(), Some("https://raw.githubusercontent.com/autor/app/HEAD/img/a.png"));
        assert_eq!(image_url("https://github.com/autor/app/raw/main/a.png?raw=true", R).as_deref(), Some("https://raw.githubusercontent.com/autor/app/main/a.png"));
        assert_eq!(image_url("https://evil.example/a.png", R), None);
    }

    #[test]
    fn tabla_de_descargas() {
        let h = r#"<table><thead><tr><th>Linux</th></tr></thead><tbody><tr><td><a href="https://flathub.org/apps/a.b.C">Flathub</a><br><a href="https://x.example/a.AppImage">AppImage</a></td></tr></tbody></table><p>fin</p>"#;
        let b = blocks(h, R);
        assert_eq!((b.len(), b[0].t, b[0].rows.len()), (2, "table", 2));
        let kinds: Vec<_> = spans(&b).filter_map(|s| s.link.as_ref().map(|l| l.kind)).collect();
        assert_eq!(kinds, ["flathub", "file"]);
    }

    #[test]
    fn boton_de_descarga_con_imagen() {
        let h = r#"<a href="https://example.com/latest"><img src="https://camo.githubusercontent.com/x/y" alt="Download AppImage" width="180"></a>"#;
        let b = blocks(h, R);
        let s = &b[0].spans[0];
        assert_eq!((s.link.as_ref().unwrap().kind, s.width), ("maybe", Some(180)));
    }

    #[test]
    fn html_roto_no_rompe() {
        for h in ["<", "<a href=\"", "<p>a</p", "&#xZZ; &nada; &", "</table></ul></li></td>", "<table><td>x", "<a href='x'><a href='y'>", "<É>ñ</É>"] {
            blocks(h, R);
        }
    }
}
