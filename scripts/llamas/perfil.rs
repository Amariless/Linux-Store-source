//! Muestreo de CPU para los gráficos de llamas. No es parte de la app: compilar.sh
//! lo añade a una copia del código. `LINUX_STORE_PERFIL=archivo` muestrea desde el
//! arranque; cada SIGUSR2 para y escribe las pilas (una por línea,
//! «hilo;raíz;…;hoja veces»), o vuelve a empezar. Rara vez, leer la pila desde la
//! señal cuelga el programa: se repite.

use gtk::glib;
use std::cell::RefCell;
use std::fmt::Write;

const HZ: i32 = 997;

fn dump(guard: pprof::ProfilerGuard<'static>, path: &str) {
    let Ok(report) = guard.report().build() else { return };
    let mut out = String::new();
    for (frames, count) in &report.data {
        out.push_str(if frames.thread_name.is_empty() { "hilo" } else { &frames.thread_name });
        for symbol in frames.frames.iter().rev().flat_map(|f| f.iter().rev()) {
            let _ = write!(out, ";{}", rustc_demangle::demangle(&String::from_utf8_lossy(symbol.name.as_deref().unwrap_or_default())).to_string().replace(';', ":"));
        }
        let _ = writeln!(out, " {count}");
    }
    let tmp = format!("{path}.parte");
    if let Err(e) = std::fs::write(&tmp, out).and_then(|_| std::fs::rename(&tmp, path)) {
        eprintln!("perfil: {path}: {e}");
    }
}

pub fn install() {
    let Ok(path) = std::env::var("LINUX_STORE_PERFIL") else { return };
    let start = || pprof::ProfilerGuard::new(HZ).map_err(|e| eprintln!("perfil: {e}")).ok();
    let guard = RefCell::new(start());
    glib::unix_signal_add_local(libc::SIGUSR2, move || {
        let now = guard.borrow_mut().take();
        match now {
            Some(g) => dump(g, &path),
            None => *guard.borrow_mut() = start(),
        }
        glib::ControlFlow::Continue
    });
}
