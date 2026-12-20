//! Cuánto lleva una tarea, medido en lo que de verdad cuesta: los bytes que se
//! han descargado y el tamaño de cada paquete instalado. Con pasos iguales, un
//! paquete de 300 MB movía la barra lo mismo que uno de 10 kB.

use serde::Serialize;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Lo que cuesta instalar un byte frente a descargarlo.
const INSTALL_WEIGHT: f32 = 0.3;
/// Coste fijo de cada paquete, por pequeño que sea.
const ITEM_COST: f32 = 200_000.0;
/// Antes y después de lo que se puede medir.
const HEAD: f32 = 0.02;
const TAIL: f32 = 0.97;
/// La velocidad es la de los últimos segundos, no la media.
const WINDOW: Duration = Duration::from_secs(12);
const MIN_SPAN: Duration = Duration::from_secs(3);

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    /// Aún no se ha cambiado nada (autorización, listas, cálculos).
    #[default]
    Prepare,
    /// Descargando: tampoco se ha cambiado nada todavía.
    Download,
    /// Cambiando programas.
    Install,
}

struct Item {
    name: String,
    weight: f32,
    done: f32,
    told: bool,
}

/// Medidas de una tarea en marcha.
#[derive(Default, Clone, Debug, PartialEq)]
pub struct Live {
    pub stage: Stage,
    /// Bytes por segundo, si se está descargando y ya se ha medido.
    pub speed: Option<u64>,
    /// Segundos que quedan, si hay con qué calcularlos.
    pub eta: Option<u64>,
    /// Paquetes terminados desde la última vez.
    pub finished: Vec<String>,
}

#[derive(Default)]
pub struct Meter {
    items: Vec<Item>,
    total: u64,
    got: u64,
    /// Flatpak instala cada app mientras la descarga: solo cuentan los bytes.
    together: bool,
    stage: Stage,
    samples: VecDeque<(Instant, u64)>,
    installing_since: Option<Instant>,
}

impl Meter {
    /// Plan de la tarea: paquetes con su tamaño y bytes por descargar.
    pub fn plan(&mut self, items: impl IntoIterator<Item = (String, u64)>, download: u64) {
        self.items = items.into_iter().map(|(name, size)| Item { name, weight: size as f32 + ITEM_COST, done: 0.0, told: false }).collect();
        self.total = download;
    }

    pub fn together(mut self) -> Self {
        self.together = true;
        self
    }

    pub fn planned(&self) -> bool {
        !self.items.is_empty()
    }

    pub fn total(&self) -> u64 {
        self.total
    }

    pub fn got(&self) -> u64 {
        self.got
    }

    pub fn stage(&self) -> Stage {
        self.stage
    }

    /// Bytes descargados hasta ahora (nunca van hacia atrás).
    pub fn downloaded(&mut self, got: u64, now: Instant) {
        self.stage = self.stage.max(if self.together { Stage::Install } else { Stage::Download });
        self.got = self.got.max(got.min(self.total));
        self.samples.push_back((now, self.got));
        while self.samples.len() > 2 && now.duration_since(self.samples[1].0) >= WINDOW {
            self.samples.pop_front();
        }
    }

    /// Termina la descarga y empieza a cambiar programas.
    pub fn installing(&mut self, now: Instant) {
        self.stage = Stage::Install;
        if !self.together {
            self.got = self.total;
            self.installing_since.get_or_insert(now);
        }
    }

    /// Un paquete va por `done` (0..1) de su instalación.
    pub fn item(&mut self, name: &str, done: f32) {
        if let Some(i) = self.items.iter_mut().find(|i| i.name == name) {
            i.done = i.done.max(done);
        }
    }

    /// Un plan sin nombres (un solo paquete): avanza con el total.
    pub fn single(&mut self, done: f32) {
        if let [i] = self.items.as_mut_slice() {
            if i.name.is_empty() {
                i.done = i.done.max(done);
                i.told = true;
            }
        }
    }

    /// Los primeros `n` del plan ya están (puede haber nombres repetidos).
    pub fn first_done(&mut self, n: usize) {
        self.items.iter_mut().take(n).for_each(|i| i.done = 1.0);
    }

    pub fn all_done(&mut self) {
        self.items.iter_mut().for_each(|i| i.done = 1.0);
    }

    /// (hecho, total) de la instalación, en peso.
    fn installed(&self) -> (f32, f32) {
        self.items.iter().fold((0.0, 0.0), |(d, t), i| (d + i.weight * i.done, t + i.weight))
    }

    pub fn fraction(&self) -> f32 {
        let (d, t) = if self.together { (0.0, 0.0) } else { self.installed() };
        let all = self.total as f32 + INSTALL_WEIGHT * t;
        if all <= 0.0 {
            return HEAD;
        }
        HEAD + (TAIL - HEAD) * ((self.got as f32 + INSTALL_WEIGHT * d) / all).clamp(0.0, 1.0)
    }

    fn speed(&self) -> Option<u64> {
        let ((t0, b0), (t1, b1)) = (*self.samples.front()?, *self.samples.back()?);
        let span = t1.duration_since(t0);
        (span >= MIN_SPAN).then(|| ((b1 - b0) as f64 / span.as_secs_f64()) as u64)
    }

    pub fn live(&mut self, now: Instant) -> Live {
        let mut finished = vec![];
        for i in self.items.iter_mut().filter(|i| i.done >= 1.0 && !i.told) {
            i.told = true;
            finished.push(i.name.clone());
        }
        let loading = self.stage == Stage::Download || (self.together && self.stage == Stage::Install);
        let speed = if loading && self.got < self.total { self.speed() } else { None };
        let eta = if loading {
            speed.filter(|s| *s > 0).map(|s| (self.total - self.got) / s)
        } else {
            // Al instalar, al ritmo que se lleva. Con muy poco hecho no se
            // puede saber, y no se dice nada.
            let (d, t) = self.installed();
            self.installing_since
                .map(|s| now.duration_since(s))
                .filter(|e| *e >= MIN_SPAN && t > 0.0 && d / t >= 0.05 && d < t)
                .map(|e| (e.as_secs_f32() * (t - d) / d) as u64)
        };
        Live { stage: self.stage, speed, eta, finished }
    }

    /// «Descargando: 120 de 430 MB».
    pub fn download_label(&self) -> String {
        if self.total == 0 {
            return tr!("Descargando paquetes");
        }
        tr!("Descargando: {done} de {total}", done = size(self.got), total = size(self.total))
    }
}

impl Stage {
    fn max(self, other: Stage) -> Stage {
        if self as u8 >= other as u8 {
            self
        } else {
            other
        }
    }
}

/// Como `bytes` en la interfaz.
fn size(b: u64) -> String {
    let (mut v, mut i) = (b as f64, 0);
    while v >= 1024.0 && i < 4 {
        v /= 1024.0;
        i += 1;
    }
    let unit = ["B", "KB", "MB", "GB", "TB"][i];
    if v < 10.0 && i > 0 {
        format!("{v:.1} {unit}")
    } else {
        format!("{v:.0} {unit}")
    }
}

/// Bytes recibidos por las tarjetas de red de verdad. pacman y dnf descargan
/// como root en carpetas privadas y sin escribir nada: es lo único que se ve
/// desde fuera. Siempre se acota con lo que se sabe de la lista de paquetes.
#[derive(Default)]
pub struct Net(Option<u64>);

impl Net {
    pub fn start() -> Self {
        Net(Self::total())
    }

    pub fn since(&self) -> u64 {
        self.0.zip(Self::total()).map_or(0, |(a, b)| b.saturating_sub(a))
    }

    fn total() -> Option<u64> {
        let mut sum = None;
        for e in std::fs::read_dir("/sys/class/net").ok()?.flatten() {
            let p = e.path();
            // Sin «device» es virtual (puentes, túneles): contaría dos veces.
            if !p.join("device").exists() {
                continue;
            }
            if let Some(n) = std::fs::read_to_string(p.join("statistics/rx_bytes")).ok().and_then(|s| s.trim().parse::<u64>().ok()) {
                *sum.get_or_insert(0) += n;
            }
        }
        sum
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1_000_000;

    fn meter() -> (Meter, Instant) {
        let mut m = Meter::default();
        m.plan([("grande".into(), 300 * MB), ("a".into(), MB), ("b".into(), MB)], 302 * MB);
        (m, Instant::now())
    }

    #[test]
    fn cada_paquete_pesa_lo_suyo() {
        let (mut m, t) = meter();
        m.installing(t);
        let start = m.fraction();
        m.item("a", 1.0);
        m.item("b", 1.0);
        assert!(m.fraction() - start < 0.01, "dos paquetes pequeños no son dos tercios");
        m.item("grande", 1.0);
        assert!((m.fraction() - TAIL).abs() < 1e-4);
    }

    #[test]
    fn el_tiempo_sale_de_la_velocidad_medida() {
        let (mut m, t) = meter();
        m.downloaded(0, t);
        assert_eq!((m.live(t).speed, m.live(t).eta), (None, None), "sin medir no se inventa");
        for s in 1..=10 {
            m.downloaded(10 * MB * s, t + Duration::from_secs(s));
        }
        let l = m.live(t + Duration::from_secs(10));
        assert_eq!((l.stage, l.speed, l.eta), (Stage::Download, Some(10 * MB), Some(20)));
        // Se para la red: velocidad cero y ningún tiempo.
        m.downloaded(100 * MB, t + Duration::from_secs(40));
        m.downloaded(100 * MB, t + Duration::from_secs(50));
        let l = m.live(t + Duration::from_secs(50));
        assert_eq!((l.speed, l.eta), (Some(0), None));
    }

    #[test]
    fn al_instalar_al_ritmo_que_se_lleva() {
        let mut m = Meter::default();
        m.plan([("a".into(), 100 * MB), ("b".into(), 300 * MB)], 0);
        let t = Instant::now();
        m.installing(t);
        assert_eq!(m.live(t + Duration::from_secs(9)).eta, None);
        m.item("a", 1.0);
        let l = m.live(t + Duration::from_secs(10));
        assert_eq!(l.eta, Some(29));
        assert_eq!(l.finished, ["a"]);
        assert!(m.live(t + Duration::from_secs(10)).finished.is_empty(), "cada uno se avisa una vez");
    }

    #[test]
    fn la_descarga_no_retrocede_ni_se_pasa() {
        let (mut m, t) = meter();
        m.downloaded(50 * MB, t);
        m.downloaded(10 * MB, t);
        assert_eq!(m.download_label(), "Descargando: 48 MB de 288 MB");
        m.downloaded(900 * MB, t);
        assert_eq!(m.got, 302 * MB);
    }
}
