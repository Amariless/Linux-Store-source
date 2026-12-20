//! Disposición de los botones de la barra de título, la misma que usa el
//! gestor de ventanas: KWin (~/.config/kwinrc, grupo org.kde.kdecoration2) o
//! GNOME y derivados (gsettings button-layout).

use crate::exec::{run_capture, system_bin, CommandSpec};
use serde::Serialize;

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Button {
    Menu,
    Minimize,
    Maximize,
    Close,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Layout {
    pub left: Vec<Button>,
    pub right: Vec<Button>,
    /// "kde" | "gnome" | "generic": estilo visual de los botones.
    pub style: String,
}

/// Valores por defecto de KWin cuando kwinrc no define las claves.
pub const KDE_DEFAULT_LEFT: &str = "MS";
pub const KDE_DEFAULT_RIGHT: &str = "HIAX";

/// Letras de KDecoration: M menú, S todos los escritorios, H ayuda, I
/// minimizar, A maximizar, X cerrar, F/B encima/debajo, L sombra, N...
/// Solo se dibujan los que tienen sentido en esta ventana.
pub fn parse_kde(spec: &str) -> Vec<Button> {
    spec.chars()
        .filter_map(|c| match c {
            'M' => Some(Button::Menu),
            'I' => Some(Button::Minimize),
            'A' => Some(Button::Maximize),
            'X' => Some(Button::Close),
            _ => None,
        })
        .collect()
}

/// "appmenu:minimize,maximize,close"
pub fn parse_gnome(spec: &str) -> (Vec<Button>, Vec<Button>) {
    let spec = spec.trim().trim_matches('\'').trim_matches('"');
    let (l, r) = spec.split_once(':').unwrap_or(("", spec));
    let conv = |s: &str| {
        s.split(',')
            .filter_map(|b| match b.trim() {
                "appmenu" | "icon" | "menu" => Some(Button::Menu),
                "minimize" => Some(Button::Minimize),
                "maximize" => Some(Button::Maximize),
                "close" => Some(Button::Close),
                _ => None,
            })
            .collect()
    };
    (conv(l), conv(r))
}

/// Lee ButtonsOnLeft / ButtonsOnRight del texto de kwinrc.
pub fn from_kwinrc(text: &str) -> Layout {
    let mut left = None;
    let mut right = None;
    let mut in_group = false;
    for line in text.lines() {
        let l = line.trim();
        if l.starts_with('[') {
            // KWin 6 sigue usando org.kde.kdecoration2; se acepta también la 3.
            in_group = l == "[org.kde.kdecoration2]" || l == "[org.kde.kdecoration3]";
            continue;
        }
        if !in_group {
            continue;
        }
        if let Some((k, v)) = l.split_once('=') {
            match k.trim() {
                "ButtonsOnLeft" => left = Some(v.trim().to_string()),
                "ButtonsOnRight" => right = Some(v.trim().to_string()),
                _ => {}
            }
        }
    }
    Layout {
        left: parse_kde(left.as_deref().unwrap_or(KDE_DEFAULT_LEFT)),
        right: parse_kde(right.as_deref().unwrap_or(KDE_DEFAULT_RIGHT)),
        style: "kde".into(),
    }
}

/// El menú lleva a los ajustes: si el escritorio no lo pone, va a la izquierda
/// (o a la derecha del todo si los botones están a la izquierda).
fn with_menu(mut l: Layout) -> Layout {
    if !l.left.contains(&Button::Menu) && !l.right.contains(&Button::Menu) {
        if l.left.is_empty() {
            l.left.push(Button::Menu);
        } else {
            l.right.push(Button::Menu);
        }
    }
    l
}

pub fn detect() -> Layout {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_ascii_uppercase();
    if desktop.contains("KDE") {
        let text = std::fs::read_to_string(crate::paths::config_home().join("kwinrc")).unwrap_or_default();
        return with_menu(from_kwinrc(&text));
    }
    // Cada escritorio guarda sus botones en su propio esquema. Cinnamon y MATE
    // tienen los tres; GNOME solo cerrar.
    let (schemas, default): (&[&str], &str) = if desktop.contains("CINNAMON") {
        (&["org.cinnamon.desktop.wm.preferences"], ":minimize,maximize,close")
    } else if desktop.contains("MATE") {
        (&["org.mate.Marco.general"], ":minimize,maximize,close")
    } else if ["GNOME", "UNITY", "BUDGIE", "PANTHEON"].iter().any(|d| desktop.contains(d)) {
        (&["org.gnome.desktop.wm.preferences"], ":close")
    } else {
        (&[], "")
    };
    if !default.is_empty() {
        let read = |schema: &&str| {
            let (code, out, _) = run_capture(&CommandSpec::new(system_bin("gsettings")?, &["get", schema, "button-layout"])).ok()?;
            let l = parse_gnome(&out);
            (code == 0 && !(l.0.is_empty() && l.1.is_empty())).then_some(l)
        };
        let (left, right) = schemas.iter().find_map(read).unwrap_or_else(|| parse_gnome(default));
        return with_menu(Layout { left, right, style: "gnome".into() });
    }
    Layout { left: vec![Button::Menu], right: vec![Button::Minimize, Button::Maximize, Button::Close], style: "generic".into() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Button::*;

    #[test]
    fn kwinrc_por_defecto() {
        let l = from_kwinrc("[org.kde.kdecoration2]\nlibrary=org.kde.darkly\ntheme=@darkly\n");
        assert_eq!(l.left, vec![Menu]);
        assert_eq!(l.right, vec![Minimize, Maximize, Close]);
    }

    #[test]
    fn kwinrc_personalizado() {
        let l = from_kwinrc("[Other]\nButtonsOnLeft=X\n[org.kde.kdecoration2]\nButtonsOnLeft=XAI\nButtonsOnRight=M\n");
        assert_eq!(l.left, vec![Close, Maximize, Minimize]);
        assert_eq!(l.right, vec![Menu]);
        let l = from_kwinrc("[org.kde.kdecoration2]\nButtonsOnLeft=\nButtonsOnRight=SHIAX\n");
        assert!(l.left.is_empty());
        assert_eq!(l.right, vec![Minimize, Maximize, Close]);
    }

    #[test]
    fn gnome() {
        assert_eq!(parse_gnome("'appmenu:minimize,maximize,close'\n"), (vec![Menu], vec![Minimize, Maximize, Close]));
        assert_eq!(parse_gnome("'close,minimize:'"), (vec![Close, Minimize], vec![]));
        assert_eq!(parse_gnome("':close'"), (vec![], vec![Close]));
        // Sin menú no habría forma de abrir los ajustes.
        let l = |left, right| with_menu(Layout { left, right, style: "gnome".into() });
        assert_eq!(l(vec![], vec![Close]).left, vec![Menu]);
        assert_eq!(l(vec![Close], vec![]).right, vec![Menu]);
    }
}
