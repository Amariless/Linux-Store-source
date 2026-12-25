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

/// El tamaño mínimo: el de diseño o, si no cabe, lo que quepa.
pub fn min_size(design: (f64, f64), work: (i32, i32)) -> (f64, f64) {
    (design.0.min((work.0 as f64 * 0.94).floor()), design.1.min((work.1 as f64 * 0.94).floor()))
}

/// Dónde tiene que caber la ventana, de las áreas de trabajo de cada pantalla.
/// Si no se sabe en cuál se va a abrir, en la más pequeña de cada medida.
pub fn room(areas: &[(i32, i32)], here: Option<usize>) -> Option<(i32, i32)> {
    let ok = |a: &&(i32, i32)| a.0 > 200 && a.1 > 200;
    here.and_then(|i| areas.get(i)).filter(ok).copied().or_else(|| {
        let v: Vec<_> = areas.iter().filter(ok).collect();
        Some((v.iter().map(|a| a.0).min()?, v.iter().map(|a| a.1).min()?))
    })
}

/// Lo que se deja para los paneles donde el sistema no dice cuánto ocupan
/// (Wayland): un panel normal, también el flotante de KDE.
const PANELS: i32 = 56;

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
    /// Área de trabajo en píxeles lógicos: la de la pantalla en la que se abre, y
    /// la menor de todas, para poder pasar la ventana a cualquiera.
    pub work: Option<(i32, i32)>,
    pub least: Option<(i32, i32)>,
    pub transparent: bool,
}

#[cfg(target_os = "linux")]
pub fn screen() -> Screen {
    use gtk::gdk::prelude::*;
    let display = gtk::gdk::Display::default();
    let x11 = display.as_ref().is_some_and(|d| d.type_().name().contains("X11"));
    let monitors: Vec<_> = display.iter().flat_map(|d| (0..d.n_monitors()).filter_map(|i| d.monitor(i))).collect();
    let areas: Vec<_> = monitors
        .iter()
        .map(|m| {
            let (r, all) = (m.workarea(), m.geometry());
            let hidden = if x11 || r.height() < all.height() { 0 } else { PANELS };
            (r.width(), r.height() - hidden)
        })
        .collect();
    // En X11 las ventanas se abren donde está el ratón; en Wayland no se sabe.
    let here = display.as_ref().filter(|_| x11).and_then(|d| {
        let (_, x, y) = d.default_seat()?.pointer()?.position();
        let at = d.monitor_at_point(x, y)?;
        monitors.iter().position(|m| m.geometry() == at.geometry())
    });
    let composited = gtk::gdk::Screen::default().is_some_and(|s| s.is_composited() && s.rgba_visual().is_some());
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    // Para comprobar los dos aspectos: LINUX_STORE_OPAQUE=1 o 0.
    let transparent = match std::env::var("LINUX_STORE_OPAQUE").as_deref() {
        Ok("1") => false,
        Ok("0") => true,
        _ => transparent(composited, x11, &desktop),
    };
    Screen { work: room(&areas, here), least: room(&areas, None), transparent }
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

    /// El inicial y el mínimo, enteros en el área de trabajo de las pantallas
    /// pequeñas de siempre y de una de 1920x1080 al 150 %.
    #[test]
    fn minimo() {
        for (w, h) in [(1366, 768), (1280, 720), (1024, 768), (800, 600)] {
            let work = (w, h - PANELS);
            let (a, b) = (initial_size(work), min_size((760.0, 520.0), work));
            assert!(a.0 <= w as f64 && a.1 <= work.1 as f64, "{work:?} -> {a:?}");
            assert!(b.0 <= a.0 && b.1 <= a.1, "{work:?}: mínimo {b:?}, inicial {a:?}");
        }
        assert_eq!(min_size((760.0, 520.0), (1920, 1040)), (760.0, 520.0));
    }

    #[test]
    fn varias_pantallas() {
        let two = [(3840, 2100), (1366, 728)];
        assert_eq!(room(&two, Some(0)), Some((3840, 2100)));
        assert_eq!(room(&two, None), Some((1366, 728)), "sin saber cuál, que quepa en cualquiera");
        assert_eq!(room(&[(1080, 1880), (1920, 1040)], None), Some((1080, 1040)), "una en vertical");
        assert_eq!(room(&two, Some(7)), Some((1366, 728)));
        assert_eq!(room(&[(0, 0), (1920, 1040)], Some(0)), Some((1920, 1040)), "una que no dice su tamaño no cuenta");
        assert_eq!(room(&[], None), None);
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
