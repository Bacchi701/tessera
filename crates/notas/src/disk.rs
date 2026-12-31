//! Lo que hay entre los documentos y el disco: reparte lo que piden, les da lo que vuelve, y no deja que
//! la ventana se cierre hasta que está a salvo lo que falte por guardar.

use crate::clerk::{Clerk, Done, Task};
use crate::files;
use crate::nest::{Door, Nest};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tessera_core::docs::Ask;
use tessera_core::notes::Notes;

pub struct Disk {
    clerk: Clerk,
    nest: Arc<Mutex<Nest>>,
    /// De lo que hay que preguntar dónde se guarda, y con qué nombre de partida.
    pub names: Vec<(u64, String)>,
    /// Los encargos que no han contestado: guardar, y apuntar lo que hay abierto.
    writes: usize,
    keeps: usize,
    /// Se está recogiendo lo de otras ventanas. Apuntar algo antes de tenerlo sería darlo por perdido, y
    /// se deja para luego.
    adopts: bool,
    owed: bool,
    /// Lo último que se quiso apuntar no se pudo.
    is_broken: bool,
    /// La ventana se está cerrando. Con verdadero, ya se ha preguntado por lo que no está guardado.
    closes: Option<bool>,
    is_over: bool,
}

impl Disk {
    pub fn new(nest: Nest) -> Self {
        let nest = Arc::new(Mutex::new(nest));
        let own = nest.clone();
        let run = move |t| match t {
            Task::Read { turn, path, kind } => Done::Read(turn, files::read(&path, kind)),
            Task::Write { turn, path, code, text, was } => Done::Written(turn, files::write(&path, code, &text, was)),
            Task::Look { id, path } => Done::Looked(id, files::look(&path)),
            Task::Recover { turn, aside } => Done::Recovered(turn, own.lock().unwrap().text(&aside)),
            Task::Keep(k) => Done::Kept(own.lock().unwrap().keep(k)),
            Task::Adopt => {
                let mut nest = own.lock().unwrap();
                let door = Door::take(&nest.dir);
                Done::Adopted(door.map_or(vec![], |d| nest.adopt(&d)))
            }
        };
        Self {
            clerk: Clerk::new(run),
            nest,
            names: vec![],
            writes: 0,
            keeps: 0,
            adopts: false,
            owed: false,
            is_broken: false,
            closes: None,
            is_over: false,
        }
    }

    /// A quién se avisa cada vez que haya algo para [`Disk::take`].
    pub fn tell(&self, wake: impl Fn() + Send + Sync + 'static) {
        self.clerk.tell(wake);
    }

    /// Reparte lo que hayan pedido los documentos.
    pub fn send(&mut self, n: &mut Notes) {
        for a in std::mem::take(&mut n.docs.asks) {
            match a {
                Ask::Read { turn, path, kind } => self.clerk.ask(Task::Read { turn, path, kind }),
                Ask::Recover { turn, aside } => self.clerk.ask(Task::Recover { turn, aside }),
                Ask::Write { turn, path, code, text, was } => {
                    self.writes += 1;
                    self.clerk.ask(Task::Write { turn, path, code, text, was });
                }
                Ask::Name { id, name } => self.names.push((id, name)),
                Ask::Close { asked } => {
                    self.closes = Some(asked);
                    self.keep(n);
                }
            }
        }
    }

    /// Les da lo que haya vuelto. Si no hay nada, espera un poco a que lo haya. Devuelve si ha cambiado
    /// algo.
    pub fn take(&mut self, n: &mut Notes, now: f64, most: Duration) -> bool {
        let all = self.clerk.done(most);
        let is_any = !all.is_empty();
        for d in all {
            match d {
                Done::Read(turn, got) => n.docs.read(turn, got),
                Done::Recovered(turn, text) => n.docs.recovered(turn, text),
                Done::Written(turn, done) => {
                    self.writes -= 1;
                    n.docs.written(turn, done);
                }
                Done::Looked(id, Ok(now)) => n.docs.noticed(id, now),
                // No se sabe cómo está: ya se mirará otra vez.
                Done::Looked(_, Err(_)) => {}
                Done::Kept(done) => self.kept(n, done, now),
                Done::Adopted(all) => {
                    all.into_iter().for_each(|s| n.docs.adopt(s));
                    self.adopts = false;
                    if std::mem::take(&mut self.owed) {
                        self.keep(n);
                    }
                }
            }
        }
        is_any
    }

    /// Apunta lo que hay abierto y lo que no está guardado.
    pub fn keep(&mut self, n: &mut Notes) {
        self.owed = self.adopts;
        if !self.owed {
            self.keeps += 1;
            self.clerk.ask(Task::Keep(n.docs.keep()));
        }
    }

    fn kept(&mut self, n: &mut Notes, done: Result<(), Vec<String>>, now: f64) {
        self.keeps -= 1;
        self.is_broken = done.is_err();
        if let Err(gone) = done {
            n.not_kept(gone, now);
        }
        let Some(asked) = self.closes.filter(|_| self.keeps == 0) else { return };
        if self.is_broken && !asked {
            self.closes = None;
            n.docs.quit(false);
        } else if !self.is_broken && n.docs.unkept().is_some() {
            self.keep(n);
        } else {
            // Desde ahora lo puede recoger otra ventana.
            self.nest.lock().unwrap().leave();
            self.is_over = true;
        }
    }

    /// Mira si otro programa ha cambiado alguno de los archivos abiertos.
    pub fn look(&self, n: &Notes) {
        n.docs.watched().into_iter().for_each(|(id, path)| self.clerk.ask(Task::Look { id, path }));
    }

    /// Recoge lo que dejaron las ventanas que ya no están.
    pub fn adopt(&mut self) {
        if !std::mem::replace(&mut self.adopts, true) {
            self.clerk.ask(Task::Adopt);
        }
    }

    /// Hay algo nuevo que ver: si la ventana se estaba cerrando, ya no.
    pub fn stay(&mut self) {
        self.closes = None;
    }

    pub fn is_closing(&self) -> bool {
        self.closes.is_some()
    }

    /// Todo está a salvo y la ventana se puede cerrar.
    pub fn is_over(&self) -> bool {
        self.is_over
    }

    /// Windows se apaga: pone a salvo lo que falte, en el tiempo que haya. Devuelve si se recordará todo.
    pub fn finish(&mut self, n: &mut Notes, now: f64, most: Duration) -> bool {
        let end = Instant::now() + most;
        self.send(n);
        self.keep(n);
        loop {
            let is_kept = self.keeps == 0 && !self.adopts;
            if self.is_over || is_kept && self.is_broken {
                return self.is_over;
            }
            if is_kept && n.docs.unkept().is_some() {
                self.keep(n);
                continue;
            }
            let left = end.saturating_duration_since(Instant::now());
            if is_kept && self.writes == 0 || left.is_zero() {
                return is_kept;
            }
            self.take(n, now, left);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::tests::Dir;
    use std::fs;
    use std::os::windows::fs::OpenOptionsExt;
    use tessera_core::codec::Code;
    use tessera_core::docs::{Answer, Doubt};
    use tessera_core::notes::{Here, Prefs};

    const LONG: Duration = Duration::from_secs(10);

    /// El bloc de notas sin ventana, con lo que recuerda en una carpeta.
    struct Life {
        n: Notes,
        d: Disk,
    }

    impl Life {
        /// Se abre, y recoge lo que haya de antes.
        fn new(nest: &Dir) -> Self {
            Self::with(nest, "nido", false)
        }

        fn with(nest: &Dir, dir: &str, fresh: bool) -> Self {
            let here = Here { spanish: true, ansi: 1252, group: None, date: String::new, double: 0.5, blink: None };
            let dir = nest.0.join(dir);
            let mut own = Nest::new(dir.clone(), fresh);
            let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos() as u64;
            let mut n = Notes::new(Prefs::default(), here, seed);
            if !fresh {
                own.adopt(&Door::take(&dir).unwrap()).into_iter().for_each(|s| n.docs.adopt(s));
            }
            let mut l = Self { n, d: Disk::new(own) };
            l.until(|l| l.is_quiet());
            l
        }

        /// Todo lo que se ve se ha leído, y nada está a medias.
        fn is_quiet(&self) -> bool {
            self.n.doc().is_ready()
                && self.d.writes + self.d.keeps == 0
                && !self.d.adopts
                && self.n.docs.asks.is_empty()
        }

        fn until(&mut self, done: impl Fn(&Self) -> bool) {
            let start = Instant::now();
            self.d.send(&mut self.n);
            while !done(self) {
                assert!(start.elapsed() < LONG, "no acaba");
                self.d.take(&mut self.n, 0.0, Duration::from_millis(20));
                self.d.send(&mut self.n);
            }
        }

        fn serve(&mut self) {
            self.until(|l| l.is_quiet());
        }

        fn write(&mut self, t: &str) {
            let w = &mut self.n.docs.now().pad.writer;
            w.go(w.text().len(), false);
            w.put(t);
        }

        fn open(&mut self, path: &str) {
            self.n.docs.open(vec![path.into()]);
            self.serve();
        }

        fn quit(&mut self) {
            self.n.docs.quit(self.n.docs.keeps);
        }

        fn answer(&mut self, a: Answer) {
            assert!(self.n.docs.question().unwrap().answers().contains(&a));
            self.n.docs.answer(a);
        }

        /// Lo que dice cada pestaña, y si está sin guardar.
        fn all(&mut self) -> Vec<String> {
            let mut out = vec![];
            for i in 0..self.n.docs.all().len() {
                self.n.docs.show(i);
                self.serve();
                let d = self.n.doc();
                let t = d.pad.writer.text();
                let mark = if d.is_clean() { "" } else { "*" };
                out.push(format!("{mark}{}", t.read(0..t.len())));
            }
            out
        }
    }

    /// Un archivo que nadie puede usar durante un momento, en milisegundos.
    fn hold(path: &str, ms: u64) {
        let held = fs::OpenOptions::new().read(true).share_mode(0).open(path).unwrap();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(ms));
            drop(held);
        });
    }

    #[test]
    fn se_abre_se_cambia_y_se_guarda() {
        let d = Dir::new("vida");
        let path = d.put("a.txt", b"hola");
        let mut l = Life::new(&d);
        l.open(&path);
        assert_eq!(l.all(), ["hola"]);
        l.write(", mundo");
        assert_eq!(l.all(), ["*hola, mundo"]);
        l.n.docs.save(0);
        l.serve();
        assert_eq!((l.all(), fs::read_to_string(&path).unwrap()), (vec!["hola, mundo".into()], "hola, mundo".into()));
        // De lo que no tiene nombre hay que preguntar dónde.
        l.n.docs.add();
        l.write("otra");
        l.n.docs.save(1);
        l.serve();
        let id = l.n.doc().id;
        assert_eq!(std::mem::take(&mut l.d.names), [(id, "otra".to_string())]);
        l.n.docs.named(id, Some((d.path("b.txt"), Code::default())));
        l.serve();
        assert_eq!(fs::read_to_string(d.path("b.txt")).unwrap(), "otra");
        assert_eq!(l.all(), ["hola, mundo", "otra"]);
        // Solo hay algo que dar si se ha pedido.
        assert!(!l.d.take(&mut l.n, 0.0, Duration::ZERO));
        l.d.look(&l.n);
        assert!(l.d.take(&mut l.n, 0.0, LONG));
    }

    #[test]
    fn lo_que_cambia_otro_programa_se_ve() {
        let d = Dir::new("ajeno");
        let (a, b) = (d.put("a.txt", b"uno"), d.put("b.txt", b"dos"));
        let mut l = Life::new(&d);
        l.open(&a);
        l.open(&b);
        l.write("!");
        std::thread::sleep(Duration::from_millis(30));
        d.put("a.txt", b"otro uno");
        d.put("b.txt", b"otro dos");
        l.d.look(&l.n);
        l.until(|l| l.n.docs.all()[0].pad.writer.text().len() == 8 && l.n.docs.all()[1].notice.is_some());
        assert_eq!(l.all(), ["otro uno", "*dos!"]);
    }

    #[test]
    fn al_cerrar_no_se_pierde_nada() {
        let d = Dir::new("cerrar");
        let path = d.put("a.txt", b"hola");
        let mut l = Life::new(&d);
        l.open(&path);
        l.write(", mundo");
        l.n.docs.add();
        l.write("una nota");
        l.quit();
        assert!(!l.d.is_closing());
        l.until(|l| l.d.is_over());
        assert!(l.n.docs.question().is_none());
        // Quien se abra ahora mismo ya lo recoge, aunque el programa aún no haya acabado.
        let mut b = Life::new(&d);
        assert_eq!(b.all(), ["*hola, mundo", "*una nota"]);
        assert_eq!(fs::read_to_string(&path).unwrap(), "hola");
        b.quit();
        b.until(|l| l.d.is_over());
    }

    #[test]
    fn si_no_se_recuerda_se_pregunta() {
        let d = Dir::new("sin-recordar");
        let mut l = Life::new(&d);
        l.write("una nota");
        l.d.keep(&mut l.n);
        l.serve();
        assert_eq!(Dir(d.0.join("nido")).names().len(), 2);
        l.n.docs.keeps = false;
        l.quit();
        l.serve();
        assert_eq!(l.n.docs.question().unwrap().doubt, Doubt::Unsaved);
        assert!(!l.d.is_closing());
        l.answer(Answer::Discard);
        l.until(|l| l.d.is_over());
        // Y de lo que se recordaba no queda nada.
        assert_eq!(Dir(d.0.join("nido")).names(), [""; 0]);
    }

    #[test]
    fn si_no_se_puede_recordar_se_pregunta() {
        let d = Dir::new("sin-sitio");
        // Un archivo donde tenía que ir la carpeta.
        d.put("nido", b"");
        let mut l = Life::new(&d);
        l.write("una nota");
        for _ in 0..2 {
            l.quit();
            l.until(|l| l.n.docs.question().is_some());
            assert_eq!(l.n.docs.question().unwrap().doubt, Doubt::Unsaved);
            assert!(!l.d.is_over() && !l.d.is_closing() && l.n.docs.unkept().is_some());
            l.answer(Answer::Cancel);
            l.serve();
            assert_eq!(l.all(), ["*una nota"]);
        }
        // Guardándola en otra parte, se cierra.
        l.quit();
        l.until(|l| l.n.docs.question().is_some());
        l.answer(Answer::Save);
        l.serve();
        let (id, _) = l.d.names.remove(0);
        l.n.docs.named(id, Some((d.path("a.txt"), Code::default())));
        l.until(|l| l.d.is_over());
        assert_eq!(fs::read_to_string(d.path("a.txt")).unwrap(), "una nota");
        // Y si se dice que no se guarde, también. Sin nada por guardar no se pregunta.
        for (text, answer) in [("otra", Some(Answer::Discard)), ("", None)] {
            let mut l = Life::new(&d);
            l.write(text);
            l.quit();
            if let Some(a) = answer {
                l.until(|l| l.n.docs.question().is_some());
                l.answer(a);
            }
            l.until(|l| l.d.is_over());
        }
        // Si luego se puede, no hace falta preguntar.
        let mut l = Life::new(&d);
        l.write("la última");
        l.d.keep(&mut l.n);
        l.serve();
        fs::remove_file(d.path("nido")).unwrap();
        l.quit();
        l.until(|l| l.d.is_over());
        assert_eq!(Life::new(&d).all(), ["*la última"]);
    }

    #[test]
    fn si_llega_algo_no_se_cierra() {
        let d = Dir::new("llega");
        let path = d.put("a.txt", b"hola");
        let mut l = Life::new(&d);
        l.write("una nota");
        l.quit();
        l.d.send(&mut l.n);
        assert!(l.d.is_closing());
        // Se pincha un archivo justo entonces.
        l.d.stay();
        l.open(&path);
        assert!(!l.d.is_over() && !l.d.is_closing());
        assert_eq!(l.all(), ["*una nota", "hola"]);
        l.quit();
        l.until(|l| l.d.is_over());
        drop(l);
        assert_eq!(Life::new(&d).all(), ["*una nota", "hola"]);
    }

    #[test]
    fn lo_de_otra_ventana_se_recoge_sin_perderlo() {
        let d = Dir::new("recoge");
        let (mut a, mut b) = (Life::new(&d), Life::with(&d, "nido", true));
        a.write("de la primera");
        b.write("de la segunda");
        b.n.docs.add();
        b.write("otra más");
        b.open(&d.put("a.txt", b"un archivo"));
        b.quit();
        b.until(|l| l.d.is_over());
        // Apuntar lo que hay antes de tener lo recogido lo daría por perdido.
        let all = ["*de la primera", "*de la segunda", "*otra más", "un archivo"];
        a.d.adopt();
        a.d.keep(&mut a.n);
        a.until(|l| l.d.keeps == 0 && !l.d.adopts);
        // Se cae justo entonces.
        drop(a);
        let mut c = Life::new(&d);
        assert_eq!(c.all(), all);
        // Cerrarla mientras lo recoge tampoco lo pierde.
        let mut e = Life::with(&d, "nido", true);
        e.write("la última");
        e.quit();
        e.until(|l| l.d.is_over());
        c.d.adopt();
        c.quit();
        c.until(|l| l.d.is_over());
        assert_eq!(c.all(), [&all[..], &["*la última"]].concat());
        assert_eq!(Life::new(&d).all(), c.all());
    }

    #[test]
    fn windows_se_apaga() {
        let d = Dir::new("apagar");
        let path = d.put("a.txt", b"hola");
        let mut l = Life::new(&d);
        l.open(&path);
        l.write(", mundo");
        // Lo que se estaba guardando se acaba de guardar.
        hold(&path, 120);
        l.n.docs.save(0);
        l.n.docs.add();
        l.write("una nota");
        assert!(l.d.finish(&mut l.n, 0.0, LONG));
        assert_eq!(fs::read_to_string(&path).unwrap(), "hola, mundo");
        // Si al final no se apaga, se sigue igual.
        assert!(!l.d.is_over() && !l.d.is_closing());
        l.write("!");
        drop(l);
        assert_eq!(Life::new(&d).all(), ["hola, mundo", "*una nota"]);

        // Sin sitio donde apuntarlo, se dice.
        d.put("roto", b"");
        let mut l = Life::with(&d, "roto", false);
        l.write("una nota");
        let start = Instant::now();
        assert!(!l.d.finish(&mut l.n, 0.0, LONG));
        assert!(start.elapsed() < LONG / 2);
        // Otra vez, ya con sitio.
        fs::remove_file(d.path("roto")).unwrap();
        assert!(l.d.finish(&mut l.n, 0.0, LONG));
        assert_eq!(Life::with(&d, "roto", false).all(), [""]);
        drop(l);
        assert_eq!(Life::with(&d, "roto", false).all(), ["*una nota"]);
        // Y no se espera más de lo que se puede.
        let mut l = Life::with(&d, "otro", true);
        l.open(&path);
        l.write("?");
        hold(&path, 250);
        l.n.docs.save(0);
        let start = Instant::now();
        assert!(l.d.finish(&mut l.n, 0.0, Duration::from_millis(100)));
        assert!(start.elapsed() < Duration::from_millis(200));
        l.write("!");
        let nest = l.d.nest.clone();
        let _busy = nest.lock().unwrap();
        assert!(!l.d.finish(&mut l.n, 0.0, Duration::from_millis(50)));
    }
}
