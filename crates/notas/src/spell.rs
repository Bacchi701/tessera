//! Quien sabe cómo se escriben las palabras: los diccionarios de Windows, que están en este equipo. Los
//! usa un hilo que solo existe mientras hace falta, y con él se va lo que ocupan.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Duration;
use tessera_core::spell::{Flaw, Mark, agree, mix, pick};
use windows::Win32::Globalization::*;
use windows::Win32::System::Com::*;
use windows::core::{HSTRING, PWSTR, Result};

/// Lo que se conservan los diccionarios sin que se pregunte nada.
pub const REST: Duration = Duration::from_secs(30);

pub enum Task {
    /// Mirar qué hay mal escrito en cada trozo.
    Check(Vec<String>),
    /// Buscar con qué se podría cambiar una palabra.
    Suggest(String),
    /// Añadirla al diccionario de Windows.
    Learn(String),
}

#[derive(Debug, PartialEq)]
pub enum Done {
    /// Si no hay ningún diccionario de estas lenguas, nada.
    Checked(Option<Vec<(String, Vec<Mark>)>>),
    Suggested(String, Vec<String>),
}

/// Lo que falta por hacer, con las lenguas que se usaban al pedirlo, y si hay un hilo con ello.
#[derive(Default)]
struct Lane {
    tasks: VecDeque<(Vec<String>, Task)>,
    is_on: bool,
}

struct Desk {
    lane: Mutex<Lane>,
    more: Condvar,
    done: Mutex<Vec<Done>>,
    came: Condvar,
    wake: OnceLock<Box<dyn Fn() + Send + Sync>>,
    rest: Duration,
}

pub struct Speller {
    desk: Arc<Desk>,
    tongues: Vec<String>,
}

impl Speller {
    /// `rest` es lo que se conservan los diccionarios sin que se pregunte nada.
    pub fn new(tongues: Vec<String>, rest: Duration) -> Self {
        let (more, came) = Default::default();
        let desk = Desk { lane: Mutex::default(), more, done: Mutex::default(), came, wake: OnceLock::new(), rest };
        Self { desk: Arc::new(desk), tongues }
    }

    /// A quién se avisa cada vez que hay algo para [`Speller::done`].
    pub fn tell(&self, wake: impl Fn() + Send + Sync + 'static) {
        let _ = self.desk.wake.set(Box::new(wake));
    }

    /// Las lenguas que se usan desde ahora. Devuelve si son otras.
    pub fn speak(&mut self, tongues: Vec<String>) -> bool {
        let is_new = tongues != self.tongues;
        self.tongues = tongues;
        is_new
    }

    pub fn ask(&self, t: Task) {
        let mut lane = self.desk.lane.lock().unwrap();
        lane.tasks.push_back((self.tongues.clone(), t));
        self.desk.more.notify_one();
        if !std::mem::replace(&mut lane.is_on, true) {
            let desk = self.desk.clone();
            std::thread::spawn(move || desk.work());
        }
    }

    /// Lo que se ha contestado desde la última vez. Si no hay nada, espera un poco a que lo haya.
    pub fn done(&self, most: Duration) -> Vec<Done> {
        let done = self.desk.done.lock().unwrap();
        let mut done = self.desk.came.wait_timeout_while(done, most, |d| d.is_empty()).unwrap().0;
        std::mem::take(&mut *done)
    }
}

impl Desk {
    /// Lo siguiente. Si no llega nada en un rato, el hilo sobra.
    fn next(&self) -> Option<(Vec<String>, Task)> {
        let lane = self.lane.lock().unwrap();
        let mut lane = self.more.wait_timeout_while(lane, self.rest, |l| l.tasks.is_empty()).unwrap().0;
        let next = lane.tasks.pop_front();
        lane.is_on = next.is_some();
        next
    }

    fn work(&self) {
        let is_ready = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        let mut books = Books::default();
        while let Some((tongues, t)) = self.next() {
            if books.tongues.as_ref() != Some(&tongues) {
                books = Books::open(tongues);
            }
            let Some(d) = books.run(t) else { continue };
            self.done.lock().unwrap().push(d);
            self.came.notify_all();
            if let Some(wake) = self.wake.get() {
                wake();
            }
        }
        drop(books);
        if is_ready {
            unsafe { CoUninitialize() };
        }
    }
}

/// Los diccionarios de unas lenguas.
#[derive(Default)]
struct Books {
    tongues: Option<Vec<String>>,
    all: Vec<ISpellChecker>,
}

impl Books {
    fn open(tongues: Vec<String>) -> Self {
        let all = || -> Result<Vec<ISpellChecker>> {
            let f: ISpellCheckerFactory =
                unsafe { CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER) }?;
            let there = texts(&unsafe { f.SupportedLanguages() }?);
            let open = |t: &String| unsafe { f.CreateSpellChecker(&HSTRING::from(t)) }.ok();
            Ok(pick(&tongues, &there).iter().filter_map(open).collect())
        };
        Self { all: all().unwrap_or_default(), tongues: Some(tongues) }
    }

    fn run(&self, t: Task) -> Option<Done> {
        match t {
            Task::Check(all) => {
                let own = |t: String| (self.check(&t), t);
                let all = all.into_iter().map(own).map(|(marks, t)| (t, marks));
                Some(Done::Checked((!self.all.is_empty()).then(|| all.collect())))
            }
            Task::Suggest(word) => {
                let own = HSTRING::from(&word);
                let ideas = |c: &ISpellChecker| unsafe { c.Suggest(&own) }.map_or(vec![], |e| texts(&e));
                let ideas = mix(&word, self.all.iter().map(ideas).collect());
                Some(Done::Suggested(word, ideas))
            }
            // Con que esté bien en una lengua, basta.
            Task::Learn(word) => {
                if let Some(c) = self.all.first() {
                    let _ = unsafe { c.Add(&HSTRING::from(word)) };
                }
                None
            }
        }
    }

    fn check(&self, text: &str) -> Vec<Mark> {
        let own = HSTRING::from(text);
        let mut said = vec![];
        for c in &self.all {
            let flaws = unsafe { c.Check(&own) }.map_or(vec![], |e| flaws(&e));
            // Si en una está todo bien, no hace falta mirar en las demás.
            if flaws.is_empty() {
                return vec![];
            }
            said.push(flaws);
        }
        agree(text, &said)
    }
}

fn flaws(e: &IEnumSpellingError) -> Vec<Flaw> {
    let next = || unsafe {
        let mut one = None;
        e.Next(&mut one).ok().ok()?;
        let one = one?;
        let twice = one.CorrectiveAction().ok()? == CORRECTIVE_ACTION_DELETE;
        Some(Flaw { at: one.StartIndex().ok()?, long: one.Length().ok()?, twice })
    };
    std::iter::from_fn(next).collect()
}

fn texts(e: &IEnumString) -> Vec<String> {
    let next = || unsafe {
        let mut one = [PWSTR::null()];
        // Al acabar no dice que haya fallado, y no da nada.
        let _ = e.Next(&mut one, None);
        let text = (!one[0].is_null()).then(|| one[0].to_string().unwrap_or_default());
        CoTaskMemFree(Some(one[0].0.cast()));
        text
    };
    std::iter::from_fn(next).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    const LONG: Duration = Duration::from_secs(20);

    fn speller(tongues: &[&str], rest: Duration) -> Speller {
        Speller::new(tongues.iter().map(|t| t.to_string()).collect(), rest)
    }

    /// Lo que contesta a una cosa.
    fn one(s: &Speller, t: Task) -> Done {
        s.ask(t);
        let start = Instant::now();
        let mut all = s.done(LONG);
        println!("contesta en {:?}", start.elapsed());
        assert_eq!(all.len(), 1);
        all.remove(0)
    }

    /// Las palabras que marca en un texto, y si es por repetidas.
    fn wrong(s: &Speller, text: &str) -> Vec<(String, bool)> {
        let Done::Checked(Some(all)) = one(s, Task::Check(vec![text.into()])) else { panic!("no hay diccionario") };
        assert_eq!(all[0].0, text);
        all[0].1.iter().map(|m| (text[m.at.clone()].to_string(), m.twice)).collect()
    }

    fn ideas(s: &Speller, word: &str) -> Vec<String> {
        let Done::Suggested(own, all) = one(s, Task::Suggest(word.into())) else { panic!() };
        println!("{word}: {all:?}");
        assert_eq!(own, word);
        all
    }

    #[test]
    fn dice_lo_que_esta_mal_escrito() {
        let s = speller(&["en-US"], REST);
        let got = wrong(&s, "This is a sentense with 😀 a mispeled word and the the repeated one, plus 12abc.");
        assert_eq!(got, [("sentense", false), ("mispeled", false), ("the", true)].map(|(w, t)| (w.to_string(), t)));
        // Varios trozos a la vez, y en su orden.
        let all = ["All good here.", "Not herre.", "\t", "a\0sentense"];
        let Done::Checked(Some(got)) = one(&s, Task::Check(all.map(String::from).to_vec())) else { panic!() };
        assert_eq!(
            got.iter().map(|g| (g.0.as_str(), g.1.len())).collect::<Vec<_>>(),
            [(all[0], 0), (all[1], 1), (all[2], 0), (all[3], 0)]
        );
        for t in ["the The", "no no no", "ha ha", "teh", "sentense sentense", "Sentense", "can't", "l'home"] {
            println!("{t}: {:?}", wrong(&s, t));
        }
    }

    #[test]
    fn da_sugerencias() {
        let s = speller(&["en-US"], REST);
        let all = ideas(&s, "sentense");
        assert!(all.contains(&"sentence".to_string()) && all.len() <= 5);
        let all = ideas(&s, "Sentense");
        assert!(all.contains(&"Sentence".to_string()));
        assert!(all.iter().all(|i| i.starts_with(char::is_uppercase)));
        for w in ["teh", "house", "xqzwv", "alot", "becuase"] {
            ideas(&s, w);
        }
    }

    #[test]
    fn con_dos_lenguas_vale_lo_que_este_bien_en_una() {
        let marked = |tongues: &[&str]| wrong(&speller(tongues, REST), "Colour, color and mispeled.").len();
        assert_eq!([marked(&["en-US"]), marked(&["en-US", "en-CA"]), marked(&["en-CA", "en-US"])], [2, 1, 1]);
        // De la que no está se usa otra de la familia.
        assert_eq!(marked(&["en-ZW"]), marked(&["en-CA"]));
    }

    #[test]
    fn sin_diccionario_lo_dice() {
        let s = speller(&["tlh-KX"], REST);
        assert_eq!(one(&s, Task::Check(vec!["nuqneH".into()])), Done::Checked(None));
        assert_eq!(ideas(&s, "nuqneH"), [""; 0]);
        s.ask(Task::Learn("nuqneH".into()));
        assert_eq!(one(&s, Task::Check(vec![])), Done::Checked(None));
    }

    #[test]
    fn se_va_cuando_no_se_le_pregunta_nada() {
        let mut s = speller(&["en-US"], Duration::from_millis(100));
        assert_eq!(wrong(&s, "herre").len(), 1);
        let start = Instant::now();
        while Arc::strong_count(&s.desk) > 1 {
            assert!(start.elapsed() < LONG);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(start.elapsed() >= Duration::from_millis(60), "{:?}", start.elapsed());
        // Y vuelve, también con otras lenguas.
        assert!(!s.speak(vec!["en-US".into()]) && s.speak(vec!["tlh-KX".into()]));
        assert_eq!(one(&s, Task::Check(vec!["herre".into()])), Done::Checked(None));
        assert!(s.speak(vec!["en-US".into()]));
        assert_eq!(wrong(&s, "herre").len(), 1);
    }

    #[test]
    fn se_pide_mucho_a_la_vez_y_no_se_pierde_nada() {
        let s = speller(&["en-US"], Duration::ZERO);
        let (said, says) = std::sync::mpsc::channel();
        s.tell(move || said.send(()).unwrap());
        for i in 0..100 {
            s.ask(Task::Check(vec![format!("herre {i}")]));
            if i % 7 == 0 {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        let mut got = vec![];
        for _ in 0..100 {
            says.recv_timeout(LONG).unwrap();
            for d in s.done(Duration::ZERO) {
                let Done::Checked(Some(all)) = d else { panic!() };
                got.extend(all.into_iter().map(|a| a.0));
            }
        }
        assert_eq!(got, (0..100).map(|i| format!("herre {i}")).collect::<Vec<_>>());
    }

    #[test]
    fn lo_que_se_añade_al_diccionario_ya_esta_bien() {
        let word = format!("tesser{}", char::from(b'a' + (std::process::id() % 26) as u8)) + "xqwords";
        let s = speller(&["en-US"], REST);
        assert_eq!(wrong(&s, &word).len(), 1);
        s.ask(Task::Learn(word.clone()));
        // Windows lo apunta aparte, y tarda un momento en hacer caso.
        let start = Instant::now();
        let mut left = 1;
        while left > 0 && start.elapsed() < LONG {
            std::thread::sleep(Duration::from_millis(10));
            left = wrong(&s, &word).len();
        }
        println!("hace caso en {:?}", start.elapsed());
        // Como estaba.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.unwrap();
        let books = Books::open(vec!["en-US".into()]);
        let c: ISpellChecker2 = windows::core::Interface::cast(&books.all[0]).unwrap();
        unsafe { c.Remove(&HSTRING::from(&word)) }.unwrap();
        assert_eq!(left, 0);
    }
}
