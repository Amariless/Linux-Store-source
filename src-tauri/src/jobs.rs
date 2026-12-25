//! Cola de tareas (instalar, desinstalar, actualizar). Una a la vez: los
//! gestores de paquetes bloquean su base de datos. El progreso se emite en
//! vivo al frontend.

use crate::keep::Hold;
use crate::meter::{Live, Stage};
use crate::exec::{pkexec_error, run_streaming_pid, CommandSpec};
use crate::model::SourceKind;
use crate::sources::Source;
use serde::Serialize;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum JobKind {
    Install,
    Remove,
    Update,
    /// Volver a poner los archivos del programa.
    Repair,
}

#[derive(Serialize, Clone, Debug)]
pub struct JobEvent {
    pub id: u64,
    pub kind: JobKind,
    pub source: String,
    pub target: Option<String>,
    pub name: String,
    /// queued | running | done | failed | cancelled
    pub state: String,
    pub progress: Option<f32>,
    pub phase: Option<String>,
    /// prepare | download | install: hasta «install» no se ha cambiado nada.
    pub stage: Stage,
    /// Bytes por segundo de la descarga, si se ha podido medir.
    pub speed: Option<u64>,
    /// Segundos que quedan de la etapa, si hay con qué calcularlos.
    pub eta: Option<u64>,
    /// Paquetes que se acaban de terminar.
    pub finished: Vec<String>,
    /// Líneas nuevas del registro desde el evento anterior (separadas por '\n').
    pub line: Option<String>,
    pub error: Option<String>,
    /// Se puede cancelar ahora (en cola, o en marcha si la fuente sabe parar
    /// de forma ordenada).
    pub cancellable: bool,
}

pub struct Job {
    pub kind: JobKind,
    pub source: Arc<dyn Source>,
    pub target: Option<String>,
    pub name: String,
    pub steps: Vec<CommandSpec>,
}

/// Ha fallado alguna tarea, de la tienda que sea, desde que se miró.
pub static FAILED: AtomicBool = AtomicBool::new(false);

/// Manda el aviso a la ventana. Por aquí pasan los de todas las tiendas.
pub fn tell(app: &tauri::AppHandle, e: &JobEvent) {
    use tauri::Emitter;
    if e.state == "failed" {
        FAILED.store(true, Ordering::SeqCst);
    }
    let _ = app.emit("job", e);
}

type Emit = Arc<dyn Fn(&JobEvent) + Send + Sync>;
type Done = Arc<dyn Fn(SourceKind, bool) + Send + Sync>;
/// Tareas en cola o en marcha, con su aviso de «en cola». Lo que se quita de
/// aquí antes de empezar ya no se hace.
type Active = Arc<Mutex<Vec<JobEvent>>>;

/// ¿`a`, que ya está en la cola, hace lo que se pide? Lo mismo dos veces (doble
/// clic, dos ventanas...) no tiene sentido, ni actualizar una app cuando ya se
/// van a actualizar todas. «Todo» en Flathub es `flatpak update`, que también
/// alcanza a lo de elementary.
fn covers(a: &JobEvent, source: SourceKind, target: &Option<String>, kind: JobKind) -> bool {
    let all = a.kind == JobKind::Update && a.target.is_none();
    a.kind == kind
        && (a.source == source.as_str() && (all || a.target == *target)
            || all && a.source == SourceKind::Flatpak.as_str() && source.flatpak())
}

pub struct Jobs {
    tx: Mutex<Sender<(u64, Job)>>,
    next: AtomicU64,
    emit: Emit,
    active: Active,
    /// Id de la tarea en marcha (0 = ninguna).
    running: Arc<AtomicU64>,
    /// La tarea en marcha: su fuente, el PID de su proceso y si se le ha
    /// pedido que pare.
    current: Arc<Mutex<Option<Arc<dyn Source>>>>,
    pid: Arc<AtomicU32>,
    interrupted: Arc<AtomicBool>,
}

impl Jobs {
    pub fn new(emit: Emit, on_done: Done) -> Self {
        let (tx, rx) = channel::<(u64, Job)>();
        let emit2 = emit.clone();
        let active: Active = Default::default();
        let running = Arc::new(AtomicU64::new(0));
        let current: Arc<Mutex<Option<Arc<dyn Source>>>> = Default::default();
        let pid = Arc::new(AtomicU32::new(0));
        let interrupted = Arc::new(AtomicBool::new(false));
        let (a2, r2) = (active.clone(), running.clone());
        let (cur2, pid2, int2) = (current.clone(), pid.clone(), interrupted.clone());
        std::thread::Builder::new()
            .name("jobs".into())
            .spawn(move || {
                for (id, job) in rx {
                    {
                        // Sin soltar la lista: o se cancela antes, o ya está en marcha.
                        let active = a2.hold();
                        if !active.iter().any(|a| a.id == id) {
                            continue;
                        }
                        int2.store(false, Ordering::SeqCst);
                        *cur2.hold() = Some(job.source.clone());
                        r2.store(id, Ordering::SeqCst);
                    }
                    // Un fallo inesperado no puede dejar la cola parada para siempre.
                    let ok = catch_unwind(AssertUnwindSafe(|| run_job(id, &job, &emit2, &pid2, &int2))).unwrap_or_else(|_| {
                        pid2.store(0, Ordering::SeqCst);
                        emit2(&event(id, &job, "failed", None, None, None, Some(tr!("Ha fallado algo inesperado en Linux Store. Mira en Instaladas cómo ha quedado."))));
                        false
                    });
                    r2.store(0, Ordering::SeqCst);
                    *cur2.hold() = None;
                    a2.hold().retain(|a| a.id != id);
                    let _ = catch_unwind(AssertUnwindSafe(|| on_done(job.source.kind(), ok)));
                }
            })
            .expect("hilo de tareas");
        Jobs { tx: Mutex::new(tx), next: AtomicU64::new(1), emit, active, running, current, pid, interrupted }
    }

    /// Cuántas hay en marcha o en la cola.
    pub fn count(&self) -> usize {
        self.active.hold().len()
    }

    pub fn enqueue(&self, job: Job) -> Result<u64, String> {
        if job.steps.is_empty() {
            return Err(tr!("No hay nada que hacer."));
        }
        let mut active = self.active.hold();
        if active.iter().any(|a| covers(a, job.source.kind(), &job.target, job.kind)) {
            return Err(tr!("«{a}» ya está en la cola.", a = job.name));
        }
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let ev = event(id, &job, "queued", None, None, None, None);
        active.push(ev.clone());
        drop(active);
        (self.emit)(&ev);
        self.tx.hold().send((id, job)).map_err(|_| tr!("La cola de tareas no responde"))?;
        Ok(id)
    }

    /// Cancela una tarea. En cola: no llega a empezar. En marcha: solo si su
    /// fuente sabe parar de forma ordenada (pacman con Ctrl+C termina el
    /// paquete en curso; flatpak despliega cada app de forma atómica). Nunca
    /// se mata un proceso a la fuerza.
    pub fn cancel(&self, id: u64) -> Result<(), String> {
        let mut active = self.active.hold();
        if self.running.load(Ordering::SeqCst) == id {
            drop(active);
            let src = self.current.hold().clone().ok_or_else(|| tr!("La tarea acaba de terminar."))?;
            if !src.can_interrupt() {
                return Err(tr!("Esta tarea ya ha empezado y no se puede parar sin riesgo."));
            }
            let pid = self.pid.load(Ordering::SeqCst);
            if pid == 0 {
                return Err(tr!("La tarea está entre dos pasos; inténtalo otra vez en un momento."));
            }
            self.interrupted.store(true, Ordering::SeqCst);
            if let Err(e) = src.interrupt(pid) {
                self.interrupted.store(false, Ordering::SeqCst);
                return Err(e);
            }
            return Ok(());
        }
        let Some(i) = active.iter().position(|a| a.id == id) else {
            return Err(tr!("Esa tarea ya no está en la cola."));
        };
        let ev = active.remove(i);
        drop(active);
        (self.emit)(&JobEvent { state: "cancelled".into(), cancellable: false, ..ev });
        Ok(())
    }
}

fn event(id: u64, j: &Job, state: &str, progress: Option<f32>, phase: Option<String>, line: Option<String>, error: Option<String>) -> JobEvent {
    JobEvent {
        id,
        kind: j.kind,
        source: j.source.kind().as_str().into(),
        target: j.target.clone(),
        name: j.name.clone(),
        state: state.into(),
        progress,
        phase,
        stage: Stage::Prepare,
        speed: None,
        eta: None,
        finished: vec![],
        line,
        error,
        cancellable: state == "queued" || (state == "running" && j.source.can_interrupt()),
    }
}

/// Estado de la tarea en marcha, compartido entre las líneas y los ticks.
struct State {
    progress: f32,
    phase: Option<String>,
    live: Live,
    /// Parte de la barra del paso en curso.
    span: (f32, f32),
}

impl State {
    /// Aplica un progreso nuevo (que nunca retrocede) y una fase. Devuelve si
    /// la fase ha cambiado.
    fn apply(&mut self, p: Option<f32>, ph: Option<String>, live: Live) -> bool {
        if let Some(p) = p {
            let (a, b) = self.span;
            self.progress = self.progress.max(a + (b - a) * p.clamp(0.0, 1.0));
        }
        // Los terminados se acumulan hasta que salga el siguiente evento.
        let mut finished = std::mem::take(&mut self.live.finished);
        finished.extend(live.finished);
        let changed = ph.is_some() && ph != self.phase;
        self.live = Live { finished, ..live };
        if ph.is_some() {
            self.phase = ph;
        }
        changed
    }

    fn event(&mut self, id: u64, job: &Job, state: &str, line: Option<String>, error: Option<String>) -> JobEvent {
        JobEvent {
            stage: self.live.stage,
            speed: self.live.speed,
            eta: self.live.eta,
            finished: std::mem::take(&mut self.live.finished),
            ..event(id, job, state, Some(self.progress), self.phase.clone(), line, error)
        }
    }
}

fn run_job(id: u64, job: &Job, emit: &Emit, pid: &AtomicU32, interrupted: &AtomicBool) -> bool {
    use std::cell::RefCell;
    let n = job.steps.len();
    let state = RefCell::new(State { progress: 0.0, phase: Some(tr!("Esperando autorización")), live: Live::default(), span: (0.0, 1.0) });
    emit(&state.borrow_mut().event(id, job, "running", None, None));
    if job.steps.iter().any(|s| s.privileged) && !std::path::Path::new(crate::exec::PKEXEC).exists() {
        emit(&state.borrow_mut().event(id, job, "failed", None, Some(tr!("Falta polkit, que es lo que pide la autorización de administrador. Instala «polkitd» y «pkexec» (Debian, Ubuntu) o «polkit» (las demás)."))));
        return false;
    }
    let tracker = RefCell::new(job.source.tracker());
    for (i, step) in job.steps.iter().enumerate() {
        state.borrow_mut().span = tracker.borrow_mut().step(i, n);
        let mut tail: Vec<String> = Vec::new();
        // Líneas del registro aún no enviadas: se mandan juntas en el
        // siguiente evento, así no se pierde ninguna por limitar la frecuencia.
        let pending: RefCell<Vec<String>> = RefCell::new(Vec::new());
        let take = || {
            let mut pend = pending.borrow_mut();
            (!pend.is_empty()).then(|| std::mem::take(&mut *pend).join("\n"))
        };
        let last_emit = std::cell::Cell::new(Instant::now() - EVERY);
        let res = run_streaming_pid(
            step,
            pid,
            |line, is_err| {
                let (p, mut ph) = tracker.borrow_mut().line(line);
                if crate::exec::waiting(line) {
                    ph = Some(tr!("Esperando a que termine otra instalación"));
                }
                let live = tracker.borrow_mut().live();
                // Ruido para el registro: las líneas de estado de APT y las
                // barras de progreso (ya se ven en la barra y el porcentaje).
                let bar = p.is_some() && line.contains('%');
                let visible = !(line.starts_with("pmstatus:") || line.starts_with("dlstatus:") || bar);
                let phase_changed = state.borrow_mut().apply(p, ph, live);
                if is_err || visible {
                    tail.push(line.to_string());
                    if tail.len() > 6 {
                        tail.remove(0);
                    }
                    let mut pend = pending.borrow_mut();
                    if pend.len() < 400 {
                        pend.push(line.to_string());
                    }
                }
                let quiet = last_emit.get().elapsed();
                if quiet > EVERY || (phase_changed && quiet > EVERY / 3) {
                    last_emit.set(Instant::now());
                    emit(&state.borrow_mut().event(id, job, "running", take(), None));
                }
            },
            || {
                // Cada segundo: lo que no sale de las líneas (descargas,
                // velocidad y tiempo que queda) y lo que quedara por enviar.
                let (p, ph) = tracker.borrow_mut().tick();
                let live = tracker.borrow_mut().live();
                let idle = p.is_none() && ph.is_none() && live == state.borrow().live && pending.borrow().is_empty();
                state.borrow_mut().apply(p, ph, live);
                if idle && last_emit.get().elapsed() < Duration::from_secs(5) {
                    return;
                }
                last_emit.set(Instant::now());
                emit(&state.borrow_mut().event(id, job, "running", take(), None));
            },
        );
        if let Some(rest) = take() {
            emit(&state.borrow_mut().event(id, job, "running", Some(rest), None));
        }
        let fail = |s: &str, e: String| {
            if s == "failed" {
                crate::note!("[{}] {}: {e}", job.source.kind().as_str(), job.name);
            }
            emit(&state.borrow_mut().event(id, job, s, None, Some(e)));
            false
        };
        // Se pidió parar: lo que ya estaba hecho se queda y no se sigue.
        if interrupted.load(Ordering::SeqCst) {
            return fail("cancelled", tr!("Cancelada. Lo que ya se había completado se queda; lo que faltaba no se ha aplicado."));
        }
        let code = match res {
            Ok(c) => c,
            Err(e) => return fail("failed", e),
        };
        if !job.source.succeeded(code) && !step.optional {
            let msg = if step.privileged { pkexec_error(code) } else { None }.unwrap_or_else(|| {
                let t = tail.join("\n");
                if t.is_empty() {
                    tr!("El proceso terminó con código {code}.", code = code)
                } else {
                    crate::exec::explain(&t).map_or(t.clone(), |e| format!("{e}\n\n{t}"))
                }
            });
            return fail("failed", msg);
        }
        let mut s = state.borrow_mut();
        s.progress = s.span.1;
    }
    emit(&event(id, job, "done", Some(1.0), Some(tr!("Completado")), None, None));
    true
}

/// Como mucho, unos cinco avisos por segundo: cada uno repinta la ventana.
const EVERY: Duration = Duration::from_millis(200);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{model::ActionOptions, sources};

    #[test]
    fn un_fallo_inesperado_no_para_la_cola() {
        let (tx, rx) = channel();
        let tx = Mutex::new(tx);
        let jobs = Jobs::new(
            Arc::new(move |e: &JobEvent| {
                assert!(!(e.name == "malo" && e.state == "running"), "a propósito");
                if !matches!(e.state.as_str(), "queued" | "running") {
                    let _ = tx.hold().send((e.name.clone(), e.state.clone()));
                }
            }),
            Arc::new(|_, _| {}),
        );
        let job = |name: &str| Job { kind: JobKind::Install, source: Arc::new(sources::flatpak::Flatpak::new()), target: Some(name.into()), name: name.into(), steps: vec![CommandSpec::new("/bin/true", &[])] };
        jobs.enqueue(job("malo")).unwrap();
        jobs.enqueue(job("bueno")).unwrap();
        let next = || rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(next(), ("malo".into(), "failed".into()));
        assert_eq!(next(), ("bueno".into(), "done".into()));
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(jobs.count(), 0);
    }

    #[test]
    fn lo_que_ya_esta_en_la_cola_no_se_repite() {
        let (tx, rx) = channel();
        let tx = Mutex::new(tx);
        let jobs = Jobs::new(
            Arc::new(move |e: &JobEvent| {
                let _ = tx.hold().send((e.id, e.state.clone()));
            }),
            Arc::new(|_, _| {}),
        );
        let fh: Arc<dyn Source> = Arc::new(sources::flatpak::Flatpak::new());
        let el: Arc<dyn Source> = Arc::new(sources::elementary::Elementary::new());
        let add = |s: &Arc<dyn Source>, kind: JobKind, target: Option<&str>, secs: &str| {
            jobs.enqueue(Job { kind, source: s.clone(), target: target.map(Into::into), name: "x".into(), steps: vec![CommandSpec::new("/bin/sleep", &[secs])] })
        };
        use JobKind::{Remove, Update};
        let first = add(&fh, Update, Some("a"), "1").unwrap();
        assert!(add(&fh, Update, Some("a"), "0").is_err());
        // «Todo» después de una sí vale: quedan las demás. Al revés, no.
        let all = add(&el, Update, None, "0").unwrap();
        assert!(add(&el, Update, Some("b"), "0").is_err() && add(&el, Update, None, "0").is_err());
        add(&fh, Update, Some("b"), "0").unwrap();
        // Quitar una de la cola se dice al momento y la deja libre.
        jobs.cancel(all).unwrap();
        assert!(jobs.cancel(all).is_err());
        let seen: Vec<_> = rx.try_iter().collect();
        assert!(seen.contains(&(all, "cancelled".into())) && !seen.contains(&(first, "done".into())), "{seen:?}");
        // «Todo» de Flathub alcanza a elementary; desinstalar es otra cosa.
        add(&fh, Update, None, "0").unwrap();
        assert!(add(&el, Update, Some("b"), "0").is_err() && add(&el, Update, None, "0").is_err());
        let last = add(&el, Remove, Some("b"), "0").unwrap();
        loop {
            let (id, state) = rx.recv_timeout(Duration::from_secs(10)).unwrap();
            assert!(id != all, "se ha hecho lo cancelado: {state}");
            if id == last && state == "done" {
                break;
            }
        }
    }

    /// Solo para un contenedor desechable: LS_PKG=mousepad instala y quita ese
    /// programa con cada gestor que haya, por el mismo camino que la app.
    /// LS_FLATPAK hace lo mismo con una app de Flathub.
    #[test]
    #[ignore]
    fn instalar_y_quitar_en_este_sistema() {
        assert!(std::path::Path::new("/.dockerenv").exists(), "solo dentro de un contenedor");
        let mut todo: Vec<(Arc<dyn Source>, String)> = vec![];
        if let Ok(id) = std::env::var("LS_PKG") {
            let all: [Arc<dyn Source>; 4] =
                [Arc::new(sources::apt::Apt::new()), Arc::new(sources::dnf::Dnf::new()), Arc::new(sources::zypper::Zypper::new()), Arc::new(sources::pacman::Pacman::new())];
            todo.extend(all.into_iter().filter(|s| s.available()).map(|s| (s, id.clone())));
        }
        if let Ok(id) = std::env::var("LS_FLATPAK") {
            todo.push((Arc::new(sources::flatpak::Flatpak::new()), id));
        }
        assert!(!todo.is_empty());
        let opts = ActionOptions { scope: None };
        for (src, id) in todo {
            let mut found = None;
            src.load_batches(&mut |b| {
                found = found.take().or(b.into_iter().find(|e| e.id == id));
                Ok(())
            })
            .unwrap();
            let entry = found.expect("en el catálogo");
            let v = src.verify();
            assert!(v.ok, "firmas: {:?}", v.problems);
            let plan = src.plan_install(&entry, &opts).unwrap();
            println!("PLAN {} {} de {} descarga={:?} claves={:?}", id, plan.version, plan.origin, plan.download_size, plan.signing.keys);
            let run = |kind: JobKind, steps: Vec<CommandSpec>| {
                let phases = Arc::new(Mutex::new(Vec::<String>::new()));
                let p2 = phases.clone();
                let emit: Emit = Arc::new(move |e: &JobEvent| {
                    let mut p = p2.hold();
                    let t = format!("{} {}", e.state, e.phase.clone().unwrap_or_default());
                    if p.last() != Some(&t) {
                        p.push(t);
                    }
                    if let Some(x) = &e.error {
                        p.push(format!("ERROR {x}"));
                    }
                });
                let job = Job { kind, source: src.clone(), target: Some(id.clone()), name: id.clone(), steps };
                let ok = run_job(1, &job, &emit, &AtomicU32::new(0), &AtomicBool::new(false));
                println!("{kind:?} {ok}: {}", phases.hold().join(" | "));
                assert!(ok);
            };
            let there = || src.installed().unwrap().iter().any(|a| a.id == id);
            run(JobKind::Install, src.install_steps(&entry, &opts).unwrap());
            assert!(there(), "instalado");
            println!("REPARAR {:?}", src.repair_steps(&id, &opts).unwrap()[0].argv());
            let d = src.detail(&entry).unwrap();
            println!("FICHA versión={:?} tamaño={:?}", d.installed_version, d.installed_size);
            let (ups, notes, total) = src.updates_sized().unwrap();
            println!("ACTUALIZACIONES {} ({total:?} bytes) {notes:?} p. ej. {:?}", ups.len(), ups.first().map(|u| (&u.id, &u.current, &u.new, u.size)));
            run(JobKind::Remove, src.remove_steps(&id, &opts).unwrap());
            assert!(!there(), "quitado");
            println!("BIEN {}", src.kind().label());
        }
    }
}
