//! Paleta Material 3 tomada de Caelestia (~/.local/state/caelestia/scheme.json,
//! con ~/.config/caelestia como alternativa). Si el modo del sistema no
//! coincide con el del esquema, o no hay Caelestia, se derivan los roles a
//! partir de los colores clave en OKLCH. También puede tomar los colores del
//! escritorio (ver `desktop_colors`).

use crate::desktop_colors::Colors;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Lo que se elige en Ajustes.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Choice {
    /// Claro u oscuro según el escritorio, con la paleta de la app (o la de
    /// Caelestia, si está).
    #[default]
    Auto,
    Light,
    Dark,
    /// Los colores del escritorio.
    System,
}

#[derive(Serialize, Clone, Debug)]
pub struct Theme {
    pub source: String,
    pub mode: String,
    pub scheme_name: Option<String>,
    /// rol (camelCase de Material 3) -> "#rrggbb"
    pub colors: BTreeMap<String, String>,
}

pub fn scheme_paths() -> Vec<PathBuf> {
    vec![
        crate::paths::state_home().join("caelestia/scheme.json"),
        crate::paths::config_home().join("caelestia/scheme.json"),
    ]
}

fn read_scheme() -> Option<serde_json::Value> {
    scheme_paths().iter().find_map(|p| {
        let t = std::fs::read_to_string(p).ok()?;
        serde_json::from_str(&t).ok()
    })
}

pub fn norm_hex(s: &str) -> Option<String> {
    let h = s.trim().trim_start_matches('#');
    (h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit())).then(|| format!("#{}", h.to_ascii_lowercase()))
}

// --- OKLCH mínimo ---------------------------------------------------------

fn srgb_to_lin(c: f64) -> f64 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}
fn lin_to_srgb(c: f64) -> f64 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

pub fn hex_to_oklch(hex: &str) -> Option<(f64, f64, f64)> {
    let h = norm_hex(hex)?;
    let p = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).map(|v| srgb_to_lin(v as f64 / 255.0));
    let (r, g, b) = (p(1).ok()?, p(3).ok()?, p(5).ok()?);
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    let ll = 0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s;
    let a = 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s;
    let bb = 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s;
    Some((ll, (a * a + bb * bb).sqrt(), bb.atan2(a)))
}

pub fn oklch_to_hex(l: f64, c: f64, h: f64) -> String {
    let (a, b) = (c * h.cos(), c * h.sin());
    let l_ = (l + 0.3963377774 * a + 0.2158037573 * b).powi(3);
    let m_ = (l - 0.1055613458 * a - 0.0638541728 * b).powi(3);
    let s_ = (l - 0.0894841775 * a - 1.2914855480 * b).powi(3);
    let r = 4.0767416621 * l_ - 3.3077115913 * m_ + 0.2309699292 * s_;
    let g = -1.2684380046 * l_ + 2.6097574011 * m_ - 0.3413193965 * s_;
    let bl = -0.0041960863 * l_ - 0.7034186147 * m_ + 1.7076147010 * s_;
    let to = |v: f64| (lin_to_srgb(v) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", to(r), to(g), to(bl))
}

/// Tono: misma tonalidad, luminosidad `l` y croma limitada.
fn tone(key: (f64, f64, f64), l: f64, cmax: f64) -> String {
    oklch_to_hex(l, key.1.min(cmax), key.2)
}

/// Roles Material 3 aproximados a partir de colores clave.
pub fn derive(keys: &BTreeMap<&str, String>, dark: bool) -> BTreeMap<String, String> {
    let k = |n: &str, def: &str| hex_to_oklch(keys.get(n).map(|s| s.as_str()).unwrap_or(def)).unwrap_or((0.6, 0.1, 4.7));
    let p = k("primary", "#6750a4");
    let s = k("secondary", "#625b71");
    let t = k("tertiary", "#7d5260");
    let n = k("neutral", "#605d62");
    let e = k("error", "#ba1a1a");
    let nc = 0.02;
    let mut m = BTreeMap::new();
    let mut put = |r: &str, v: String| {
        m.insert(r.to_string(), v);
    };
    if dark {
        put("primary", tone(p, 0.80, 0.14));
        put("onPrimary", tone(p, 0.28, 0.10));
        put("primaryContainer", tone(p, 0.36, 0.10));
        put("onPrimaryContainer", tone(p, 0.90, 0.08));
        put("secondary", tone(s, 0.80, 0.10));
        put("onSecondary", tone(s, 0.28, 0.08));
        put("secondaryContainer", tone(s, 0.36, 0.07));
        put("onSecondaryContainer", tone(s, 0.90, 0.06));
        put("tertiary", tone(t, 0.80, 0.12));
        put("onTertiary", tone(t, 0.28, 0.08));
        put("tertiaryContainer", tone(t, 0.36, 0.08));
        put("onTertiaryContainer", tone(t, 0.90, 0.06));
        put("error", tone(e, 0.78, 0.16));
        put("onError", tone(e, 0.28, 0.10));
        put("errorContainer", tone(e, 0.36, 0.12));
        put("onErrorContainer", tone(e, 0.90, 0.06));
        put("background", tone(n, 0.18, nc));
        put("surface", tone(n, 0.18, nc));
        put("surfaceContainerLowest", tone(n, 0.14, nc));
        put("surfaceContainerLow", tone(n, 0.21, nc));
        put("surfaceContainer", tone(n, 0.23, nc));
        put("surfaceContainerHigh", tone(n, 0.27, nc));
        put("surfaceContainerHighest", tone(n, 0.31, nc));
        put("onSurface", tone(n, 0.92, nc));
        put("onSurfaceVariant", tone(n, 0.78, nc * 1.5));
        put("outline", tone(n, 0.60, nc * 1.5));
        put("outlineVariant", tone(n, 0.36, nc * 1.5));
        put("inverseSurface", tone(n, 0.92, nc));
        put("inverseOnSurface", tone(n, 0.25, nc));
    } else {
        put("primary", tone(p, 0.48, 0.16));
        put("onPrimary", "#ffffff".into());
        put("primaryContainer", tone(p, 0.90, 0.07));
        put("onPrimaryContainer", tone(p, 0.26, 0.10));
        put("secondary", tone(s, 0.48, 0.10));
        put("onSecondary", "#ffffff".into());
        put("secondaryContainer", tone(s, 0.90, 0.05));
        put("onSecondaryContainer", tone(s, 0.26, 0.07));
        put("tertiary", tone(t, 0.48, 0.12));
        put("onTertiary", "#ffffff".into());
        put("tertiaryContainer", tone(t, 0.90, 0.06));
        put("onTertiaryContainer", tone(t, 0.26, 0.08));
        put("error", tone(e, 0.50, 0.19));
        put("onError", "#ffffff".into());
        put("errorContainer", tone(e, 0.92, 0.05));
        put("onErrorContainer", tone(e, 0.30, 0.12));
        put("background", tone(n, 0.985, nc * 0.6));
        put("surface", tone(n, 0.985, nc * 0.6));
        put("surfaceContainerLowest", "#ffffff".into());
        put("surfaceContainerLow", tone(n, 0.965, nc * 0.6));
        put("surfaceContainer", tone(n, 0.945, nc * 0.6));
        put("surfaceContainerHigh", tone(n, 0.925, nc * 0.6));
        put("surfaceContainerHighest", tone(n, 0.905, nc * 0.6));
        put("onSurface", tone(n, 0.22, nc));
        put("onSurfaceVariant", tone(n, 0.42, nc * 1.5));
        put("outline", tone(n, 0.58, nc * 1.5));
        put("outlineVariant", tone(n, 0.84, nc * 1.5));
        put("inverseSurface", tone(n, 0.28, nc));
        put("inverseOnSurface", tone(n, 0.95, nc));
    }
    m
}

/// Mezcla `t` (0..1) de `b` en `a`.
fn mix(a: &str, b: &str, t: f64) -> String {
    let p = |h: &str, i: usize| u8::from_str_radix(&h[i..i + 2], 16).unwrap_or(0) as f64;
    let m = |i| (p(a, i) + (p(b, i) - p(a, i)) * t).round() as u8;
    format!("#{:02x}{:02x}{:02x}", m(1), m(3), m(5))
}

/// Paleta con los colores del escritorio. El contraste final de cada texto lo
/// asegura la interfaz (`guardContrast`), como con cualquier otra paleta.
pub fn from_desktop(c: &Colors, dark: bool) -> Theme {
    let dark = c.dark().unwrap_or(dark);
    let accent = c.accent.clone();
    let mut keys = BTreeMap::new();
    if let Some(a) = &accent {
        keys.insert("primary", a.clone());
        // Las fuentes de la distro, en un tono vecino al acento.
        let (l, ch, h) = hex_to_oklch(a).unwrap_or((0.6, 0.1, 4.7));
        keys.insert("tertiary", oklch_to_hex(l, ch.max(0.08), h + 1.2));
    }
    // «Todo bien» es verde aunque el acento sea rojo.
    keys.insert("secondary", c.ok.clone().unwrap_or_else(|| "#2e9e63".into()));
    if let Some(b) = &c.background {
        keys.insert("neutral", b.clone());
    }
    if let Some(e) = &c.error {
        keys.insert("error", e.clone());
    }
    let mut m = derive(&keys, dark);
    let bg = c.background.clone().unwrap_or_else(|| m["surface"].clone());
    let text = c.text.clone().unwrap_or_else(|| m["onSurface"].clone());
    let mut put = |k: &str, v: String| {
        m.insert(k.to_string(), v);
    };
    // En claro, las tarjetas son del color del contenido (blanco casi
    // siempre); en oscuro, un poco más claras que el fondo.
    let view = c.view.clone().filter(|_| !dark).unwrap_or_else(|| mix(&bg, &text, 0.055));
    let steps = if dark { [0.035, 0.09, 0.13] } else { [0.02, 0.045, 0.075] };
    put("background", bg.clone());
    put("surface", bg.clone());
    put("surfaceContainerLowest", if dark { mix(&bg, "#000000", 0.2) } else { "#ffffff".into() });
    put("surfaceContainerLow", if dark { mix(&bg, &text, steps[0]) } else { view.clone() });
    put("surfaceContainer", view);
    put("surfaceContainerHigh", mix(&bg, &text, steps[1]));
    put("surfaceContainerHighest", mix(&bg, &text, steps[2]));
    put("onSurface", text.clone());
    put("onSurfaceVariant", c.dim.clone().unwrap_or_else(|| mix(&text, &bg, 0.28)));
    put("outline", mix(&bg, &text, 0.45));
    put("outlineVariant", mix(&bg, &text, 0.17));
    put("inverseSurface", text.clone());
    put("inverseOnSurface", bg.clone());
    if let Some(a) = accent {
        put("primaryContainer", mix(&bg, &a, if dark { 0.35 } else { 0.22 }));
        put("onPrimaryContainer", text.clone());
        put("secondaryContainer", mix(&bg, &a, if dark { 0.24 } else { 0.15 }));
        put("onSecondaryContainer", text);
        if let Some(on) = &c.on_accent {
            put("onPrimary", on.clone());
        }
        put("primary", a);
    }
    if let Some(e) = &c.error {
        put("error", e.clone());
    }
    Theme { source: "desktop".into(), mode: if dark { "dark" } else { "light" }.into(), scheme_name: None, colors: m }
}

/// ¿Hay una paleta de Caelestia? Ya sigue al escritorio por su cuenta.
pub fn has_scheme() -> bool {
    scheme_paths().iter().any(|p| p.is_file())
}

/// Tema para el modo pedido ("dark" | "light").
pub fn load(mode: &str) -> Theme {
    let dark = mode != "light";
    let want = if dark { "dark" } else { "light" };
    if let Some(v) = read_scheme() {
        let name = v.get("name").and_then(|x| x.as_str()).map(String::from);
        let smode = v.get("mode").and_then(|x| x.as_str()).unwrap_or("dark");
        let colours = v.get("colours").and_then(|c| c.as_object()).cloned().unwrap_or_default();
        let get = |k: &str| colours.get(k).and_then(|x| x.as_str()).and_then(norm_hex);
        if smode == want {
            let colors: BTreeMap<String, String> = colours
                .iter()
                .filter_map(|(k, x)| x.as_str().and_then(norm_hex).map(|h| (k.clone(), h)))
                .filter(|(k, _)| k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
                .collect();
            if colors.contains_key("primary") && colors.contains_key("surface") {
                return Theme { source: "caelestia".into(), mode: want.into(), scheme_name: name, colors };
            }
        }
        // Esquema en el otro modo: se conservan los colores clave.
        let mut keys = BTreeMap::new();
        for (role, key) in [
            ("primary", "primary_paletteKeyColor"),
            ("secondary", "secondary_paletteKeyColor"),
            ("tertiary", "tertiary_paletteKeyColor"),
            ("neutral", "neutral_paletteKeyColor"),
            ("error", "error"),
        ] {
            if let Some(h) = get(key).or_else(|| get(role)) {
                keys.insert(role, h);
            }
        }
        return Theme { source: "caelestia-derived".into(), mode: want.into(), scheme_name: name, colors: derive(&keys, dark) };
    }
    Theme { source: "default".into(), mode: want.into(), scheme_name: None, colors: derive(&BTreeMap::new(), dark) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oklch_ida_y_vuelta() {
        for h in ["#7fbbb3", "#2d353b", "#e67e80", "#ffffff", "#000000", "#6750a4"] {
            let (l, c, hh) = hex_to_oklch(h).unwrap();
            let back = oklch_to_hex(l, c, hh);
            let diff: i32 = (1..7)
                .step_by(2)
                .map(|i| (i32::from_str_radix(&h[i..i + 2], 16).unwrap() - i32::from_str_radix(&back[i..i + 2], 16).unwrap()).abs())
                .max()
                .unwrap();
            assert!(diff <= 1, "{h} -> {back}");
        }
        assert!(hex_to_oklch("nope").is_none());
    }

    #[test]
    fn colores_del_escritorio() {
        let c = |s: &str| Some(s.to_string());
        let breeze = Colors { background: c("#eff0f1"), view: c("#ffffff"), text: c("#232629"), accent: c("#3daee9"), on_accent: c("#ffffff"), ..Default::default() };
        let t = from_desktop(&breeze, true);
        assert_eq!(t.mode, "light", "el modo lo dice el fondo");
        assert_eq!((t.colors["background"].as_str(), t.colors["surfaceContainer"].as_str(), t.colors["primary"].as_str()), ("#eff0f1", "#ffffff", "#3daee9"));
        // Sin saber nada, la paleta de la app en el modo pedido.
        let t = from_desktop(&Colors::default(), true);
        assert_eq!((t.mode.as_str(), &t.colors["surface"], &t.colors["primary"]), ("dark", &derive(&BTreeMap::new(), true)["surface"], &derive(&BTreeMap::new(), true)["primary"]));
        // Los mismos nombres de color que las demás paletas.
        assert!(derive(&BTreeMap::new(), true).keys().eq(t.colors.keys()));
    }

    #[test]
    fn derivados_tienen_contraste() {
        for dark in [true, false] {
            let m = derive(&BTreeMap::new(), dark);
            let l = |k: &str| hex_to_oklch(&m[k]).unwrap().0;
            assert!((l("onSurface") - l("surface")).abs() > 0.6, "contraste texto/fondo");
            assert!((l("onPrimary") - l("primary")).abs() > 0.4);
        }
    }
}
