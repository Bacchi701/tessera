//! Lo que Windows sabe y enseñan los paneles: el sonido, lo que suena, las radios, la energía, la red, el
//! brillo y los avisos. Lo mira y lo cambia un proceso que solo vive mientras hay uno abierto, porque
//! Windows carga mucho para contarlo; y cada cosa en su hilo, porque algunas tardan.
//!
//! Nada de lo que cuenta se apunta en ningún sitio.

mod media;
mod notices;
mod radios;
mod screens;
mod sound;
mod state;

use crate::side::{self, tell};
use crate::{log, paths};
use serde::Deserialize;
use std::collections::HashMap;
use std::io::Write;
use std::mem::discriminant;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use tessera_core::center::{Ask, Tell, Watch, latest};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::core::Result;

/// Orden con la que se arranca.
pub const ORDER: &str = "--centro";

/// Lo que se junta antes de volver a mirar: Windows avisa varias veces de lo mismo.
const GATHER: Duration = Duration::from_millis(30);
/// Lo que se espera tras hacer algo. De una barra que se arrastra llega una cosa tras otra.
const SETTLE: Duration = Duration::from_millis(60);
/// Lo que se descansa después de mirar algo sin que nadie avise: las veces lo que se tarda, y como mucho.
const REST: (u32, Duration) = (1000, Duration::from_secs(30));
/// Lo que se da, al acabar, a lo que esté a medias.
const LAST: Duration = Duration::from_secs(3);

/// Algo de lo que se ocupa un hilo.
trait Part {
    /// Cada cuánto se vuelve a mirar lo que Windows cambia sin avisar. Lo que cueste más, menos veces.
    const EVERY: Option<Duration> = None;

    /// Cómo está ahora. Solo se cuenta lo que haya cambiado.
    fn look(&mut self, say: &mut dyn FnMut(Tell));

    /// Dentro de cuánto hay que volver a mirar aunque nadie avise, si algo ha fallado.
    fn again(&self) -> Option<Duration> {
        None
    }

    fn does(&mut self, a: &Ask) -> Result<()>;
}

enum Word {
    Ask(Ask),
    /// Algo ha cambiado.
    Stir,
    /// Ya no se va a pedir nada más.
    Bye,
}

/// Por dónde le llegan las cosas a un hilo. Lo guarda también lo que Windows llama cuando algo cambia.
#[derive(Clone)]
struct Post(Sender<Word>);

impl Post {
    fn stir(&self) {
        let _ = self.0.send(Word::Stir);
    }
}

/// Todas, aunque alguna falle. Falla si ha fallado alguna.
fn every(all: impl Iterator<Item = Result<()>>) -> Result<()> {
    let mut so_far = Ok(());
    all.for_each(|one| so_far = std::mem::replace(&mut so_far, Ok(())).and(one));
    so_far
}

/// Lo que hace un hilo: mira, lo cuenta, y espera a que algo cambie o a que se le pida algo.
fn work<P: Part>(mut part: P, words: &Receiver<Word>, mut say: impl FnMut(&Tell)) {
    let mut told: Vec<Tell> = vec![];
    // Lo que se ha tardado las dos últimas veces que se ha mirado sin que nadie avisara. Cuenta la menor: una vez
    // puede tardar más porque Windows esté cargando algo, o porque de verdad haya algo nuevo.
    let mut took = [Duration::ZERO; 2];
    let mut look = |part: &mut P, say: &mut dyn FnMut(&Tell), called: bool| {
        let start = Instant::now();
        part.look(&mut |t| {
            if !told.contains(&t) {
                say(&t);
                told.retain(|o| discriminant(o) != discriminant(&t));
                told.push(t);
            }
        });
        if !called {
            took = [took[1], start.elapsed()];
        }
        let rest = P::EVERY.map(|e| e.max(REST.1.min(took[0].min(took[1]) * REST.0)));
        let again = part.again();
        (again.into_iter().chain(rest).min().map(|t| Instant::now() + t), again.is_some())
    };
    // Antes de hacer nada hay que saber cómo está todo. Lo otro es si lo siguiente que se mire va a ser porque algo ha
    // cambiado o ha fallado.
    let (mut due, mut called) = look(&mut part, &mut say, true);
    loop {
        let word = match due {
            Some(at) => words.recv_timeout(at.saturating_duration_since(Instant::now())),
            None => words.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        let word = match word {
            Ok(word) => word,
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {
                (due, called) = look(&mut part, &mut say, called);
                continue;
            }
        };
        let (mut asks, mut bye) = (vec![], false);
        for word in std::iter::once(word).chain(words.try_iter()) {
            match word {
                Word::Ask(a) => asks.push(a),
                Word::Stir => {
                    let soon = Instant::now() + GATHER;
                    (due, called) = (Some(due.map_or(soon, |d| d.min(soon))), true);
                }
                Word::Bye => bye = true,
            }
        }
        if !asks.is_empty() {
            for a in latest(asks) {
                if part.does(&a).is_err() {
                    say(&Tell::Failed(a));
                }
            }
            (due, called) = (Some(Instant::now() + SETTLE), true);
        }
        if bye {
            return;
        }
    }
}

/// De qué hilo es cada cosa.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Who {
    State,
    Sound,
    Media,
    Radios,
    Screens,
    Notices,
}

fn whose(a: &Ask) -> Option<Who> {
    Some(match a {
        Ask::Watch(_) => return None,
        Ask::Energy(_) | Ask::Night(_) => Who::State,
        Ask::Level(..) | Ask::Hush(..) | Ask::Output(_) | Ask::Input(_) => Who::Sound,
        Ask::Media(_) => Who::Media,
        Ask::Wifi(_) | Ask::Bluetooth(_) | Ask::Airplane(_) => Who::Radios,
        Ask::Light(_) | Ask::Project(_) => Who::Screens,
        Ask::Dismiss(_) => Who::Notices,
    })
}

struct Crew {
    posts: HashMap<Who, Post>,
    /// Cada hilo suelta el suyo al acabar.
    busy: Sender<()>,
    done: Receiver<()>,
}

impl Crew {
    fn new() -> Self {
        let (busy, done) = mpsc::channel();
        Self { posts: HashMap::new(), busy, done }
    }

    fn start<P: Part>(&mut self, who: Who, open: impl FnOnce(Post) -> P + Send + 'static) {
        let (send, words) = mpsc::channel();
        let (post, busy) = (Post(send), self.busy.clone());
        self.posts.insert(who, post.clone());
        std::thread::spawn(move || {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            work(open(post), &words, |t| _ = tell(t));
            drop(busy);
        });
    }

    fn hear(&mut self, a: Ask) {
        match a {
            Ask::Watch(Watch::Notices(known)) => {
                self.start(Who::Notices, move |post| notices::Listener::open(post, known));
            }
            Ask::Watch(Watch::News(since)) => self.start(Who::Notices, move |_| notices::Newer(since)),
            Ask::Watch(Watch::Center { screen, cover }) => {
                self.start(Who::State, state::State::open);
                self.start(Who::Sound, sound::Sounds::open);
                self.start(Who::Media, move |post| media::Player::open(post, cover));
                self.start(Who::Radios, radios::Radios::open);
                self.start(Who::Screens, move |_| screens::Screen::open(screen));
            }
            a => {
                if let Some(post) = whose(&a).and_then(|w| self.posts.get(&w)) {
                    let _ = post.0.send(Word::Ask(a));
                }
            }
        }
    }

    /// Espera a que se acabe lo que se ha pedido.
    fn finish(self) {
        for post in self.posts.values() {
            let _ = post.0.send(Word::Bye);
        }
        drop(self.busy);
        let _ = self.done.recv_timeout(LAST);
    }
}

/// Trabajo del proceso auxiliar: una línea por cosa que se le pide y una por cosa que cuenta.
pub fn serve() {
    if std::env::var_os("TESSERA_STATE_DIR").is_some() && paths::state_dir().join(SCRIPT).exists() {
        return pretend();
    }
    let mut crew = Crew::new();
    side::listen(|a| crew.hear(a));
    crew.finish();
    side::leave();
}

// ------------------------------------------------------------ en las pruebas

/// Lo que cuenta en las pruebas en lugar de lo que diga Windows, y dónde apunta lo que se le pide.
const SCRIPT: &str = "centro.json";
const ASKED: &str = "centro-pedido.txt";

#[derive(Default, Deserialize)]
#[serde(default)]
struct Script {
    says: Vec<Tell>,
}

fn pretend() {
    std::thread::spawn(|| {
        let mut told = vec![];
        loop {
            // Mientras lo escriben puede estar a medias.
            if let Some(script) = paths::load::<Script>(SCRIPT) {
                script.says.iter().filter(|t| !told.contains(*t)).for_each(|t| _ = tell(t));
                told = script.says;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    });
    let to = std::fs::OpenOptions::new().create(true).append(true).open(paths::state_dir().join(ASKED));
    let Ok(mut to) = to else { return log::line("centro: no se puede apuntar lo que se pide") };
    side::listen(|a: Ask| _ = writeln!(to, "{}", serde_json::to_string(&a).unwrap_or_default()));
    side::leave();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tessera_core::center::{self as core, Who as Whose};
    use tessera_core::command::Media;
    use windows::Win32::Foundation::E_FAIL;

    /// Lo que hay y lo que se le ha hecho, para mirarlo desde la prueba.
    #[derive(Default)]
    struct Shelf {
        light: f32,
        /// Cuántas de las próximas veces se tarda en mirar, y cuánto.
        slow: (usize, Duration),
        /// Cuántas de las próximas veces falla algo, y si ha fallado en la última.
        fails: (usize, bool),
        looks: usize,
        did: Vec<Ask>,
    }

    /// Una parte de mentira: el brillo es el que haya en el estante, y no se deja poner a cero.
    struct Toy<const EVERY: u64>(Arc<Mutex<Shelf>>);

    impl<const EVERY: u64> Part for Toy<EVERY> {
        const EVERY: Option<Duration> = if EVERY == 0 { None } else { Some(Duration::from_millis(EVERY)) };

        fn look(&mut self, say: &mut dyn FnMut(Tell)) {
            let mut s = self.0.lock().unwrap();
            s.looks += 1;
            if s.slow.0 > 0 {
                s.slow.0 -= 1;
                std::thread::sleep(s.slow.1);
            }
            s.fails = (s.fails.0.saturating_sub(1), s.fails.0 > 0);
            say(Tell::Night(Some(true)));
            say(Tell::Light(Some(s.light)));
        }

        fn again(&self) -> Option<Duration> {
            self.0.lock().unwrap().fails.1.then_some(Duration::from_millis(40))
        }

        fn does(&mut self, a: &Ask) -> Result<()> {
            let mut s = self.0.lock().unwrap();
            s.did.push(a.clone());
            match a {
                Ask::Light(0.0) => Err(E_FAIL.into()),
                Ask::Light(to) => {
                    s.light = *to;
                    Ok(())
                }
                _ => Ok(()),
            }
        }
    }

    struct Bench {
        shelf: Arc<Mutex<Shelf>>,
        post: Post,
        said: Receiver<Tell>,
        thread: std::thread::JoinHandle<()>,
    }

    impl Bench {
        /// `first`, lo que ya se le ha pedido antes de que empiece.
        fn new<const EVERY: u64>(first: Vec<Word>) -> Self {
            Self::slow::<EVERY>(first, Default::default())
        }

        fn slow<const EVERY: u64>(first: Vec<Word>, slow: (usize, Duration)) -> Self {
            let shelf = Arc::new(Mutex::new(Shelf { light: 50.0, slow, ..Default::default() }));
            let ((send, words), (tell, said)) = (mpsc::channel(), mpsc::channel());
            first.into_iter().for_each(|w| send.send(w).unwrap());
            let toy = Toy::<EVERY>(shelf.clone());
            let thread = std::thread::spawn(move || work(toy, &words, |t| tell.send(t.clone()).unwrap()));
            Self { shelf, post: Post(send), said, thread }
        }

        /// Espera a que haya contado cómo estaba todo: el hilo puede tardar en arrancar.
        fn ready(self) -> Self {
            let first: Vec<_> = (0..2).map(|_| self.said.recv_timeout(Duration::from_secs(10)).unwrap()).collect();
            assert_eq!(first, [NIGHT, light(50.0)]);
            self
        }

        fn ask(&self, a: Ask) {
            self.post.0.send(Word::Ask(a)).unwrap();
        }

        /// Lo que diga en un rato.
        fn says(&self, ms: u64) -> Vec<Tell> {
            std::thread::sleep(Duration::from_millis(ms));
            self.said.try_iter().collect()
        }

        fn looks(&self) -> usize {
            self.shelf.lock().unwrap().looks
        }
    }

    const NIGHT: Tell = Tell::Night(Some(true));

    fn light(at: f32) -> Tell {
        Tell::Light(Some(at))
    }

    #[test]
    fn cuenta_como_esta_todo_y_despues_solo_lo_que_cambia() {
        let b = Bench::new::<0>(vec![]).ready();
        // Sin que nadie avise no vuelve a mirar.
        assert_eq!((b.says(200), b.looks()), (vec![], 1));
        b.shelf.lock().unwrap().light = 60.0;
        b.post.stir();
        assert_eq!(b.says(200), [light(60.0)]);
        // Lo que se dijo antes de eso ya no cuenta.
        b.shelf.lock().unwrap().light = 50.0;
        b.post.stir();
        assert_eq!(b.says(200), [light(50.0)]);
        b.post.stir();
        assert_eq!((b.says(200), b.looks()), (vec![], 4));
    }

    #[test]
    fn muchos_avisos_seguidos_son_uno() {
        let b = Bench::new::<0>(vec![]).ready();
        for _ in 0..6 {
            b.post.stir();
            std::thread::sleep(Duration::from_millis(3));
        }
        b.says(200);
        assert_eq!(b.looks(), 2);
        // Pero si no paran, no lo deja para el final.
        for _ in 0..30 {
            b.post.stir();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(b.looks() > 4, "{}", b.looks());
    }

    #[test]
    fn lo_que_no_avisa_se_mira_cada_tanto() {
        let b = Bench::new::<100>(vec![]).ready();
        std::thread::sleep(Duration::from_millis(1000));
        assert!((6..=11).contains(&b.looks()), "{}", b.looks());
    }

    #[test]
    fn lo_que_falla_se_vuelve_a_mirar_enseguida() {
        let b = Bench::new::<0>(vec![]).ready();
        b.shelf.lock().unwrap().fails.0 = 3;
        b.post.stir();
        std::thread::sleep(Duration::from_millis(600));
        assert_eq!(b.looks(), 5, "la primera, las tres que fallan y la buena");
        // Lo que tarde eso no cuenta para lo que se descansa.
        let b = Bench::new::<100>(vec![]).ready();
        (b.shelf.lock().unwrap().fails.0, b.shelf.lock().unwrap().slow) = (3, (4, Duration::from_millis(20)));
        std::thread::sleep(Duration::from_millis(1500));
        assert!(b.looks() > 6, "{}", b.looks());
    }

    #[test]
    fn lo_que_cuesta_mirar_se_mira_menos() {
        let b = Bench::new::<100>(vec![]).ready();
        b.shelf.lock().unwrap().slow = (usize::MAX, Duration::from_millis(10));
        std::thread::sleep(Duration::from_millis(1000));
        assert_eq!(b.looks(), 3, "a la segunda ya se sabe lo que cuesta");
        // Si algo avisa, al momento.
        let before = b.looks();
        b.post.stir();
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(b.looks(), before + 1);
    }

    /// La primera vez hay que cargar medio Windows, y cuando algo cambia hay más que mirar.
    #[test]
    fn que_una_vez_tarde_no_cuenta() {
        let slow = Duration::from_millis(40);
        let b = Bench::slow::<100>(vec![], (1, slow)).ready();
        let more = |why: &str| {
            let before = b.looks();
            std::thread::sleep(Duration::from_millis(1000));
            assert!(b.looks() - before > 3, "{why}: {}", b.looks() - before);
        };
        more("la primera");
        b.shelf.lock().unwrap().slow.0 = 1;
        more("una sin que nadie avise");
        b.shelf.lock().unwrap().slow.0 = 4;
        for _ in 0..4 {
            b.post.stir();
            std::thread::sleep(Duration::from_millis(80));
        }
        more("varias porque algo avisa");
    }

    #[test]
    fn hace_lo_que_se_le_pide_y_cuenta_como_queda() {
        let b = Bench::new::<0>(vec![]).ready();
        b.ask(Ask::Light(70.0));
        assert_eq!(b.says(300), [light(70.0)]);
        // Si no se puede, lo dice.
        b.ask(Ask::Light(0.0));
        assert_eq!(b.says(300), [Tell::Failed(Ask::Light(0.0))]);
        assert_eq!(b.shelf.lock().unwrap().did, [Ask::Light(70.0), Ask::Light(0.0)]);
    }

    /// Lo que llega mientras no se podía atender: de una barra, solo dónde se ha quedado.
    #[test]
    fn no_hace_lo_que_ya_no_hace_falta() {
        let level = |v| Ask::Level(Whose::Mic, v);
        let next = Ask::Media(Media::Next);
        let first = [level(1.0), Ask::Light(10.0), next.clone(), level(2.0), Ask::Light(20.0), next.clone()];
        // Primero se mira: hasta que no se sabe cómo está no se puede cambiar.
        let b = Bench::new::<0>(first.into_iter().map(Word::Ask).collect()).ready();
        assert_eq!(b.says(300), [light(20.0)]);
        assert_eq!(b.shelf.lock().unwrap().did, [next.clone(), level(2.0), Ask::Light(20.0), next]);
    }

    #[test]
    fn mientras_se_arrastra_no_mira() {
        let b = Bench::new::<100>(vec![]).ready();
        let before = b.looks();
        for i in 1..=40 {
            b.ask(Ask::Light(i as f32));
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(b.looks() - before <= 1, "{}", b.looks() - before);
        assert_eq!(b.says(200).last(), Some(&light(40.0)));
    }

    #[test]
    fn antes_de_irse_acaba_lo_pedido() {
        let b = Bench::new::<100>(vec![Word::Ask(Ask::Light(30.0)), Word::Bye, Word::Ask(Ask::Wifi(true))]);
        b.thread.join().unwrap();
        assert_eq!(b.shelf.lock().unwrap().did, [Ask::Light(30.0), Ask::Wifi(true)]);
        // Y se va aunque Windows se haya quedado con por dónde avisarle.
        b.post.stir();
    }

    #[test]
    fn cada_cosa_la_hace_su_hilo() {
        let level = Ask::Level(Whose::Mic, 1.0);
        let all = [
            (Ask::Energy(core::Energy::Best), Who::State),
            (Ask::Night(true), Who::State),
            (level, Who::Sound),
            (Ask::Hush(Whose::Mic, true), Who::Sound),
            (Ask::Output(String::new()), Who::Sound),
            (Ask::Input(String::new()), Who::Sound),
            (Ask::Media(Media::Next), Who::Media),
            (Ask::Wifi(true), Who::Radios),
            (Ask::Bluetooth(true), Who::Radios),
            (Ask::Airplane(true), Who::Radios),
            (Ask::Light(1.0), Who::Screens),
            (Ask::Project(core::Screens::Same), Who::Screens),
            (Ask::Dismiss(vec![]), Who::Notices),
        ];
        for (a, who) in all {
            assert!(whose(&a) == Some(who), "{a:?}");
        }
    }

    #[test]
    fn falla_si_falla_alguna_pero_las_hace_todas() {
        let mut done = 0;
        let mut run = |all: [bool; 3]| {
            let all = all.into_iter().inspect(|_| done += 1);
            every(all.map(|ok| if ok { Ok(()) } else { Err(E_FAIL.into()) })).is_ok()
        };
        assert!(run([true, true, true]) && !run([false, true, true]) && !run([true, false, true]));
        assert!(!run([true, true, false]));
        assert_eq!(done, 12);
    }
}
