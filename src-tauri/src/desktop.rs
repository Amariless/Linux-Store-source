//! Lectura mínima de archivos `.desktop` (solo el grupo [Desktop Entry]).
//! Sirve para reconocer apps instaladas que no traen AppStream: paquetes de
//! repos de terceros (`brave-bin` en CachyOS) o del AUR (`osu-lazer-bin`).

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub struct DesktopApp {
    /// Nombre del archivo, p. ej. `brave-browser.desktop`.
    pub id: String,
    pub name: String,
    pub comment: String,
    pub icon: Option<String>,
    /// Línea `Exec=` tal cual (solo se lee para saber qué programa abre).
    pub exec: Option<String>,
}

/// Lee un `.desktop`. Devuelve None si no es una app visible en el menú.
pub fn read(path: &Path) -> Option<DesktopApp> {
    // Un .desktop real ocupa unos pocos KB; se descarta lo desmesurado.
    if std::fs::metadata(path).ok()?.len() > 256 * 1024 {
        return None;
    }
    let text = std::fs::read_to_string(path).ok()?;
    let id = path.file_name()?.to_str()?.to_string();
    parse(&id, &text)
}

pub fn parse(id: &str, text: &str) -> Option<DesktopApp> {
    let mut in_entry = false;
    let (mut name, mut comment, mut icon, mut kind, mut exec) = (None, None, None, None, None);
    let (mut name_l, mut comment_l) = (None, None);
    // Name[es] / Name[es_ES]: el nombre en el idioma del sistema, si lo hay.
    let lang = crate::paths::lang();
    let localized = |k: &str, base: &str| -> bool {
        let Some(l) = &lang else { return false };
        k.strip_prefix(base).and_then(|r| r.strip_prefix('[')).and_then(|r| r.strip_suffix(']')).is_some_and(|v| v == l || v.starts_with(&format!("{l}_")))
    };
    let mut hidden = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry || line.starts_with('#') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else { continue };
        let v = v.trim();
        match k.trim() {
            "Name" => name = Some(v.to_string()),
            "Comment" => comment = Some(v.to_string()),
            "Icon" => icon = Some(v.to_string()),
            "Type" => kind = Some(v.to_string()),
            "Exec" => exec = Some(v.to_string()),
            "NoDisplay" | "Hidden" if v.eq_ignore_ascii_case("true") => hidden = true,
            k if name_l.is_none() && localized(k, "Name") => name_l = Some(v.to_string()),
            k if comment_l.is_none() && localized(k, "Comment") => comment_l = Some(v.to_string()),
            _ => {}
        }
    }
    let name = name_l.filter(|n: &String| !n.is_empty()).or(name);
    let comment = comment_l.filter(|n: &String| !n.is_empty()).or(comment);
    if hidden || kind.as_deref() != Some("Application") {
        return None;
    }
    let name = name.filter(|n| !n.is_empty())?;
    Some(DesktopApp { id: id.to_string(), name, comment: comment.unwrap_or_default(), icon: icon.filter(|i| !i.is_empty()), exec })
}

/// Ruta del icono de un `.desktop` en el tema hicolor o en pixmaps (los
/// mismos sitios de los que media:// sirve archivos locales).
pub fn icon_path(icon: &str) -> Option<String> {
    if icon.starts_with('/') {
        let p = Path::new(icon);
        return (p.is_file() && crate::appstream::icon_roots().iter().any(|r| p.starts_with(r))).then(|| icon.to_string());
    }
    if icon.is_empty() || icon.contains('/') || icon.starts_with('.') {
        return None;
    }
    let sizes = ["scalable", "512x512", "256x256", "192x192", "128x128", "96x96", "64x64", "48x48"];
    let user = crate::paths::data_home().join("icons/hicolor");
    for base in [Path::new("/usr/share/icons/hicolor"), user.as_path()] {
        for s in sizes {
            for ext in ["svg", "png"] {
                let p = base.join(s).join("apps").join(format!("{icon}.{ext}"));
                if p.is_file() {
                    return Some(p.to_string_lossy().into_owned());
                }
            }
        }
    }
    ["svg", "png"].iter().map(|ext| format!("/usr/share/pixmaps/{icon}.{ext}")).find(|p| Path::new(p).is_file())
}

/// Icono que deja una app de Flatpak al instalarse.
pub fn flatpak_icon(id: &str) -> Option<String> {
    if id.is_empty() || id.contains('/') || id.starts_with('.') {
        return None;
    }
    [PathBuf::from("/var/lib/flatpak"), crate::paths::data_home().join("flatpak")].iter().find_map(|b| {
        ["scalable", "512x512", "256x256", "128x128", "64x64"].iter().find_map(|s| {
            ["svg", "png"].iter().map(|e| b.join("exports/share/icons/hicolor").join(s).join("apps").join(format!("{id}.{e}"))).find(|p| p.is_file()).map(|p| p.to_string_lossy().into_owned())
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lee_la_entrada_principal() {
        let t = "[Desktop Entry]\nType=Application\nName=Brave\nName[es]=Brave\nComment=Navegador\nIcon=brave-desktop\nExec=brave %U\n\n[Desktop Action new-window]\nName=New Window\n";
        let d = parse("brave-browser.desktop", t).unwrap();
        assert_eq!(d.name, "Brave");
        assert_eq!(d.comment, "Navegador");
        assert_eq!(d.icon.as_deref(), Some("brave-desktop"));
    }

    #[test]
    fn ignora_ocultas_y_no_apps() {
        assert!(parse("x.desktop", "[Desktop Entry]\nType=Application\nName=X\nNoDisplay=true\n").is_none());
        assert!(parse("x.desktop", "[Desktop Entry]\nType=Link\nName=X\n").is_none());
        assert!(parse("x.desktop", "[Desktop Entry]\nType=Application\n").is_none());
        // Las claves de las acciones no cuentan como las de la app.
        assert!(parse("x.desktop", "[Desktop Action a]\nName=X\nType=Application\n").is_none());
    }
}
