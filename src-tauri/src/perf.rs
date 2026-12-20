//! Modo ligero: en un equipo modesto la interfaz se mueve menos y carga menos
//! cosas por adelantado. Se decide solo, y se puede forzar en Ajustes.

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Performance {
    /// Según el equipo.
    #[default]
    Auto,
    Light,
    Full,
}

/// Dos núcleos o menos, o menos de unos 4 GB (los equipos de «4 GB» dan algo
/// menos, porque la gráfica integrada se queda una parte).
fn modest(cores: usize, mem_kb: u64) -> bool {
    cores <= 2 || (mem_kb > 0 && mem_kb < 4_300_000)
}

fn mem_total_kb() -> u64 {
    std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|t| t.lines().find_map(|l| l.strip_prefix("MemTotal:")?.split_whitespace().next()?.parse().ok()))
        .unwrap_or(0)
}

/// ¿Hay una GPU que dibuje? Sin ella (máquinas virtuales sobre todo) OpenGL lo
/// emula el procesador, que es más caro que no usarlo.
pub fn has_gpu() -> bool {
    std::fs::read_dir("/dev/dri").is_ok_and(|d| d.flatten().any(|e| e.file_name().to_string_lossy().starts_with("renderD")))
}

pub fn light(p: Performance) -> bool {
    match p {
        Performance::Light => true,
        Performance::Full => false,
        Performance::Auto => modest(std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4), mem_total_kb()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equipos() {
        assert!(modest(2, 3_400_000), "Athlon 3050U con 3,3 GB");
        assert!(modest(2, 8_000_000));
        assert!(modest(4, 3_900_000));
        assert!(!modest(4, 7_900_000));
        assert!(!modest(8, 0), "sin poder leer la memoria no se supone lo peor");
        assert!(light(Performance::Light) && !light(Performance::Full));
    }
}
