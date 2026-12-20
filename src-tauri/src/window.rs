//! Tamaño y aspecto de la ventana según la pantalla y el escritorio.

/// Tamaño inicial que cabe entero en el área de trabajo (la pantalla sin los
/// paneles): el de diseño, algo más en pantallas grandes, y menos si no cabe.
pub fn initial_size(work: (i32, i32)) -> (f64, f64) {
    let fit = |design: f64, share: f64, max: f64, room: i32| {
        let room = room as f64;
        (room * share).clamp(design, max).min(room * 0.94).floor()
    };
    (fit(1180.0, 0.55, 1560.0, work.0), fit(760.0, 0.68, 1000.0, work.1))
}

/// ¿La ventana puede tener esquinas transparentes de verdad? Sin compositor,
/// lo que debería verse a través sale negro. En X11, los escritorios de
/// Cinnamon, MATE y Xfce dicen que lo tienen y aun así dejan las esquinas
/// negras con WebKitGTK (visto en Linux Mint 22), y sus ventanas son rectas.
pub fn transparent(composited: bool, x11: bool, desktop: &str) -> bool {
    let square = ["CINNAMON", "MATE", "XFCE", "LXDE", "LXQT", "I3"];
    let desktop = desktop.to_ascii_uppercase();
    composited && !(x11 && square.iter().any(|d| desktop.contains(d)))
}

#[cfg(target_os = "linux")]
pub struct Screen {
    /// Área de trabajo en píxeles lógicos.
    pub work: Option<(i32, i32)>,
    pub transparent: bool,
}

#[cfg(target_os = "linux")]
pub fn screen() -> Screen {
    use gtk::gdk::prelude::*;
    let display = gtk::gdk::Display::default();
    let work = display.as_ref().and_then(|d| d.primary_monitor().or_else(|| d.monitor(0))).map(|m| {
        let r = m.workarea();
        (r.width(), r.height())
    });
    let x11 = display.is_some_and(|d| d.type_().name().contains("X11"));
    let composited = gtk::gdk::Screen::default().is_some_and(|s| s.is_composited() && s.rgba_visual().is_some());
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    // Para comprobar los dos aspectos: LINUX_STORE_OPAQUE=1 o 0.
    let transparent = match std::env::var("LINUX_STORE_OPAQUE").as_deref() {
        Ok("1") => false,
        Ok("0") => true,
        _ => transparent(composited, x11, &desktop),
    };
    Screen { work: work.filter(|w| w.0 > 200 && w.1 > 200), transparent }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cabe_en_la_pantalla() {
        for work in [(1366, 728), (1366, 768), (1024, 728), (1280, 680)] {
            let (w, h) = initial_size(work);
            assert!(w <= work.0 as f64 && h <= work.1 as f64, "{work:?} -> {w}x{h}");
        }
        assert_eq!(initial_size((1920, 1040)), (1180.0, 760.0), "el tamaño de diseño");
        let (w, h) = initial_size((3840, 2100));
        assert_eq!((w, h), (1560.0, 1000.0));
    }

    #[test]
    fn esquinas() {
        assert!(transparent(true, false, "KDE"));
        assert!(transparent(true, true, "ubuntu:GNOME"));
        assert!(!transparent(false, true, "KDE"), "sin compositor");
        assert!(!transparent(true, true, "X-Cinnamon"));
        assert!(transparent(true, false, "X-Cinnamon"), "en Wayland sí");
    }
}
