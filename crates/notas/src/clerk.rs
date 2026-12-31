//! Los encargos que tardan se hacen en otros hilos: la ventana no espera nunca al disco.

use std::collections::{HashMap, VecDeque};
use std::path::{Component, Path};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Duration;
use tessera_core::codec::{Code, Contents, Kind};
use tessera_core::docs::{Keep, Mark, Session, Trouble, Was};
use tessera_core::text::Text;

pub enum Task {
    Read {
        turn: u64,
        path: String,
        kind: Option<Kind>,
    },
    Write {
        turn: u64,
        path: String,
        code: Code,
        text: Text,
        was: Was,
    },
    /// Mirar si otro programa ha cambiado un archivo.
    Look {
        id: u64,
        path: String,
    },
    /// Leer lo que se apuntó aparte.
    Recover {
        turn: u64,
        aside: String,
    },
    Keep(Keep),
    /// Recoger lo que dejaron las ventanas que ya no están.
    Adopt,
}

/// Lo que ha salido de cada uno.
pub enum Done {
    Read(u64, Result<(Contents, Mark), Trouble>),
    Written(u64, Result<Mark, Trouble>),
    Looked(u64, Result<Option<Mark>, Trouble>),
    Recovered(u64, Option<String>),
    /// Si no se pudo, lo que sigue sobrando.
    Kept(Result<(), Vec<String>>),
    Adopted(Vec<Session>),
}

struct Desk {
    run: Box<dyn Fn(Task) -> Done + Send + Sync>,
    /// Lo que falta de cada cola. Si está, hay un hilo con ella.
    lanes: Mutex<HashMap<String, VecDeque<Task>>>,
    done: Mutex<Vec<Done>>,
    more: Condvar,
    wake: OnceLock<Box<dyn Fn() + Send + Sync>>,
}

impl Desk {
    /// Lo que toca en una cola. Si no queda nada, la quita.
    fn next(&self, lane: &str) -> Option<Task> {
        let mut lanes = self.lanes.lock().unwrap();
        let t = lanes.get_mut(lane)?.pop_front();
        if t.is_none() {
            lanes.remove(lane);
        }
        t
    }

    fn work(&self, lane: &str) {
        while let Some(t) = self.next(lane) {
            let d = (self.run)(t);
            self.done.lock().unwrap().push(d);
            self.more.notify_all();
            if let Some(wake) = self.wake.get() {
                wake();
            }
        }
    }
}

/// Quien reparte los encargos. Lo de un mismo disco se hace en orden y de uno en uno; lo de otro no lo
/// espera: puede ser una carpeta de red que ya no contesta.
pub struct Clerk(Arc<Desk>);

/// En qué cola va: una por disco o carpeta de red, y otra para lo que se recuerda.
fn lane(t: &Task) -> String {
    let (Task::Read { path, .. } | Task::Write { path, .. } | Task::Look { path, .. }) = t else {
        return String::new();
    };
    match Path::new(path).components().next() {
        Some(Component::Prefix(p)) => p.as_os_str().to_string_lossy().to_lowercase(),
        _ => r"\".into(),
    }
}

impl Clerk {
    pub fn new(run: impl Fn(Task) -> Done + Send + Sync + 'static) -> Self {
        let (run, more) = (Box::new(run), Condvar::new());
        Self(Arc::new(Desk { run, lanes: Mutex::default(), done: Mutex::default(), more, wake: OnceLock::new() }))
    }

    /// A quién se avisa cada vez que acaba algo.
    pub fn tell(&self, wake: impl Fn() + Send + Sync + 'static) {
        let _ = self.0.wake.set(Box::new(wake));
    }

    pub fn ask(&self, t: Task) {
        let lane = lane(&t);
        let mut lanes = self.0.lanes.lock().unwrap();
        if let Some(all) = lanes.get_mut(&lane) {
            let looks = |o: &Task| if let Task::Look { id, .. } = o { Some(*id) } else { None };
            // Un disco que no contesta no tiene que acumular miradas al mismo archivo.
            if looks(&t).is_none() || !all.iter().any(|o| looks(o) == looks(&t)) {
                all.push_back(t);
            }
            return;
        }
        lanes.insert(lane.clone(), [t].into());
        let desk = self.0.clone();
        std::thread::spawn(move || desk.work(&lane));
    }

    /// Lo que se ha acabado desde la última vez. Si no hay nada, espera un poco a que lo haya.
    pub fn done(&self, most: Duration) -> Vec<Done> {
        let done = self.0.done.lock().unwrap();
        let mut done = self.0.more.wait_timeout_while(done, most, |d| d.is_empty()).unwrap().0;
        std::mem::take(&mut *done)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;
    use std::time::Instant;

    const NOW: Duration = Duration::ZERO;
    const LONG: Duration = Duration::from_secs(10);

    fn look(id: u64, path: &str) -> Task {
        Task::Look { id, path: path.into() }
    }

    fn mark(size: u64) -> Result<Option<Mark>, Trouble> {
        Ok(Some(Mark { time: 0, size }))
    }

    /// Un disco de mentira, que se para con cada cosa hasta que se le deja seguir. Devuelve de qué se
    /// ha encargado cada vez.
    fn slow() -> (Clerk, mpsc::Receiver<String>, mpsc::Sender<()>) {
        let ((said, says), (go, goes)) = (mpsc::channel(), mpsc::channel());
        let goes = Mutex::new(goes);
        let run = move |t| {
            let Task::Look { id, path } = t else { panic!() };
            said.send(path.clone()).unwrap();
            if !path.starts_with('Z') {
                goes.lock().unwrap().recv().unwrap();
            }
            Done::Looked(id, mark(path.len() as u64))
        };
        (Clerk::new(run), says, go)
    }

    fn ids(all: Vec<Done>) -> Vec<u64> {
        all.into_iter().map(|d| if let Done::Looked(id, _) = d { id } else { 0 }).collect()
    }

    /// Espera a que no quede ningún hilo.
    fn alone(c: &Clerk) {
        let start = Instant::now();
        while Arc::strong_count(&c.0) > 1 {
            assert!(start.elapsed() < LONG);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn lo_de_un_disco_va_en_orden_y_lo_de_otro_no_espera() {
        let (c, says, go) = slow();
        for (id, path) in [(1, r"C:\a"), (2, r"c:\b"), (3, r"C:\c")] {
            c.ask(look(id, path));
        }
        assert_eq!(says.recv_timeout(LONG).unwrap(), r"C:\a");
        // Lo de otro disco se hace ya, y aquí sigue siendo el turno del primero.
        c.ask(look(4, r"Z:\d"));
        assert_eq!(says.recv_timeout(LONG).unwrap(), r"Z:\d");
        assert_eq!(ids(c.done(LONG)), [4]);
        assert!(says.try_recv().is_err() && c.done(NOW).is_empty());
        for (id, next) in [(1, Some(r"c:\b")), (2, Some(r"C:\c")), (3, None)] {
            go.send(()).unwrap();
            assert_eq!(ids(c.done(LONG)), [id]);
            assert_eq!(next.map(|_| says.recv_timeout(LONG).unwrap()).as_deref(), next);
        }
        // Y después se le puede pedir más.
        c.ask(look(5, r"Z:\e"));
        assert_eq!(ids(c.done(LONG)), [5]);
    }

    #[test]
    fn cada_sitio_tiene_su_cola() {
        let read = |path: &str| lane(&Task::Read { turn: 1, path: path.into(), kind: None });
        let same = [r"C:\a.txt", r"c:\b\c.txt", r"C:\"];
        assert!(same.iter().all(|p| read(p) == read(same[0])));
        let all = [r"C:\a", r"D:\a", r"\\casa\fotos\a", r"\\casa\notas\a", r"\\otra\fotos\a"].map(read);
        assert!((0..all.len()).all(|i| !all[..i].contains(&all[i])), "{all:?}");
        assert_eq!(read(r"\\CASA\fotos\b"), read(r"\\casa\Fotos\a"));
        // Lo que se recuerda va por su lado, esté donde esté la carpeta.
        let own = [Task::Recover { turn: 1, aside: "a".into() }, Task::Keep(Keep::default()), Task::Adopt];
        let own = own.map(|t| lane(&t));
        assert!(own[1..].iter().all(|l| *l == own[0]) && !all.contains(&own[0]));
    }

    #[test]
    fn se_espera_lo_justo() {
        let (c, says, go) = slow();
        let start = Instant::now();
        assert!(c.done(Duration::from_millis(60)).is_empty());
        assert!(start.elapsed() >= Duration::from_millis(60));
        c.ask(look(1, r"C:\a"));
        says.recv_timeout(LONG).unwrap();
        assert!(c.done(Duration::from_millis(60)).is_empty());
        go.send(()).unwrap();
        let start = Instant::now();
        assert_eq!(ids(c.done(LONG)), [1]);
        assert!(start.elapsed() < LONG / 2);
    }

    #[test]
    fn avisa_de_cada_cosa() {
        let (c, _says, _go) = slow();
        // Antes de tener a quién avisar no pasa nada.
        c.ask(look(1, r"Z:\a"));
        assert_eq!(ids(c.done(LONG)), [1]);
        // Se recoge antes de que toque avisar: sin esperar al hilo, ese aviso contaría entre los de abajo.
        alone(&c);
        let (times, (said, says)) = (Arc::new(AtomicUsize::new(0)), mpsc::channel());
        let count = times.clone();
        c.tell(move || {
            count.fetch_add(1, Ordering::Relaxed);
            said.send(()).unwrap();
        });
        for id in 2..5 {
            c.ask(look(id, r"Z:\a"));
            says.recv_timeout(LONG).unwrap();
            // Al avisar ya está para recogerlo.
            assert_eq!(ids(c.done(NOW)), [id]);
        }
        assert_eq!(times.load(Ordering::Relaxed), 3);
    }

    #[test]
    fn lo_que_ya_se_va_a_mirar_no_se_pide_otra_vez() {
        let (c, says, go) = slow();
        c.ask(look(1, r"C:\a"));
        says.recv_timeout(LONG).unwrap();
        // El primero ya se está mirando: de él se pide uno más.
        [2, 3, 2, 3, 1, 1].iter().for_each(|id| c.ask(look(*id, r"C:\a")));
        for _ in 0..4 {
            go.send(()).unwrap();
        }
        let mut got = vec![];
        while got.len() < 4 {
            got.extend(ids(c.done(LONG)));
        }
        assert_eq!(got, [1, 2, 3, 1]);
        assert!(c.done(Duration::from_millis(60)).is_empty());
    }

    #[test]
    fn sin_nada_que_hacer_no_queda_ningun_hilo() {
        let (c, _says, _go) = slow();
        for id in 0..50 {
            c.ask(look(id, r"Z:\a"));
        }
        let mut n = 0;
        while n < 50 {
            n += c.done(LONG).len();
        }
        alone(&c);
    }
}
