//! Un proceso de Tessera que trabaja aparte mientras hace falta: carga lo que Windows le pida y al
//! terminar no queda nada. Se habla con él por su entrada y su salida, una línea por cosa, y no por la
//! línea de órdenes, que cualquier programa puede leer.

use serde::{Serialize, de::DeserializeOwned};
use std::io::{BufRead, BufReader, Error, ErrorKind, Result, Write};

use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard};
use windows::Win32::System::Threading::{CREATE_NO_WINDOW, GetCurrentProcess, TerminateProcess};

/// El otro proceso, que dice cosas de tipo `A`. Al soltarlo, termina.
pub struct Side<A>(Arc<Mutex<Talk<A>>>);

struct Talk<A> {
    child: Option<Child>,
    /// Lo que se le dijo mientras arrancaba.
    early: Vec<u8>,
    heard: Vec<A>,
    over: bool,
}

fn lock<T>(t: &Mutex<T>) -> MutexGuard<'_, T> {
    t.lock().unwrap_or_else(|e| e.into_inner())
}

fn line(what: &impl Serialize) -> Result<Vec<u8>> {
    let mut line = serde_json::to_vec(what)?;
    line.push(b'\n');
    Ok(line)
}

impl<A: DeserializeOwned + Send + 'static> Side<A> {
    /// Lo arranca sin esperar a que esté listo. `wake` se llama desde otro hilo cada vez que dice algo, y
    /// una vez más si termina sin que se le pida.
    pub fn open(exe: PathBuf, order: &'static str, wake: impl Fn() + Send + 'static) -> Self {
        Self::open_with(exe, order, wake, next_line)
    }
}

impl<A: Send + 'static> Side<A> {
    /// Lo mismo con uno que no contesta por líneas. `next` lee lo siguiente que diga o, si ya no dice más, nada.
    pub fn open_with(
        exe: PathBuf,
        order: &'static str,
        wake: impl Fn() + Send + 'static,
        next: impl FnMut(&mut BufReader<ChildStdout>) -> Result<Option<A>> + Send + 'static,
    ) -> Self {
        let talk = Arc::new(Mutex::new(Talk { child: None, early: vec![], heard: vec![], over: false }));
        let mine = talk.clone();
        let run = move || {
            follow(&mine, exe, order, &wake, next);
            if !std::mem::replace(&mut lock(&mine).over, true) {
                wake();
            }
        };
        if std::thread::Builder::new().stack_size(128 * 1024).spawn(run).is_err() {
            lock(&talk).over = true;
        }
        Self(talk)
    }
}

impl<A> Side<A> {
    pub fn say(&self, what: &impl Serialize) -> Result<()> {
        let line = line(what)?;
        let mut t = lock(&self.0);
        let gone = || Error::from(ErrorKind::BrokenPipe);
        if t.over {
            return Err(gone());
        }
        match &mut t.child {
            Some(c) => c.stdin.as_mut().ok_or_else(gone)?.write_all(&line),
            None => {
                t.early.extend(line);
                Ok(())
            }
        }
    }

    /// Lo que ha dicho y no se había recogido.
    pub fn heard(&self) -> Vec<A> {
        std::mem::take(&mut lock(&self.0).heard)
    }

    /// No arrancó, o se ha caído.
    pub fn over(&self) -> bool {
        lock(&self.0).over
    }

    pub fn pid(&self) -> Option<u32> {
        lock(&self.0).child.as_ref().map(Child::id)
    }

    /// Ya no se le escucha, pero antes de terminar acaba lo que se le haya pedido.
    pub fn finish(self) {
        let mut t = lock(&self.0);
        t.over = true;
        // Al cerrarse su entrada sabe que no se le va a pedir nada más.
        t.child = None;
    }
}

impl<A> Drop for Side<A> {
    fn drop(&mut self) {
        let mut t = lock(&self.0);
        if !std::mem::replace(&mut t.over, true) {
            t.early.clear();
        }
        if let Some(c) = &mut t.child {
            let _ = c.kill();
        }
    }
}

/// Arranca el proceso y recoge lo que diga hasta que termine.
fn follow<A>(
    talk: &Mutex<Talk<A>>,
    exe: PathBuf,
    order: &str,
    wake: &impl Fn(),
    mut next: impl FnMut(&mut BufReader<ChildStdout>) -> Result<Option<A>>,
) {
    let mut c = Command::new(exe);
    c.arg(order).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    let Ok(mut child) = c.creation_flags(CREATE_NO_WINDOW.0).spawn() else { return };
    let Some(output) = child.stdout.take() else { return };
    {
        let mut t = lock(talk);
        let early = std::mem::take(&mut t.early);
        if t.over && early.is_empty() {
            let _ = child.kill();
            return;
        }
        if let Some(to) = &mut child.stdin {
            let _ = to.write_all(&early);
        }
        t.child = (!t.over).then_some(child);
    }
    // Aunque ya no se le escuche se lee hasta el final, para que no se quede esperando a que se haga.
    let mut output = BufReader::new(output);
    while let Ok(Some(a)) = next(&mut output) {
        let mut t = lock(talk);
        if !t.over {
            t.heard.push(a);
            drop(t);
            wake();
        }
    }
}

/// Lo siguiente que diga uno que contesta por líneas. Las que no se entiendan se saltan.
fn next_line<A: DeserializeOwned>(from: &mut BufReader<ChildStdout>) -> Result<Option<A>> {
    let mut line = vec![];
    while from.read_until(b'\n', &mut line)? > 0 {
        if let Ok(a) = serde_json::from_slice(&line) {
            return Ok(Some(a));
        }
        line.clear();
    }
    Ok(None)
}

// ------------------------------------------------------------- del otro lado

/// Lo que se le pide, una cosa cada vez. Vuelve cuando ya no se le va a pedir nada más.
pub fn listen<Q: DeserializeOwned>(each: impl FnMut(Q)) {
    let lines = std::io::stdin().lock().lines();
    lines.map_while(Result::ok).filter_map(|l| serde_json::from_str(&l).ok()).for_each(each);
}

pub fn tell(what: &impl Serialize) -> Result<()> {
    let line = line(what)?;
    let mut out = std::io::stdout().lock();
    out.write_all(&line)?;
    out.flush()
}

/// Termina ya, sin esperar a lo que Windows tenga a medias.
pub fn leave() {
    let _ = unsafe { TerminateProcess(GetCurrentProcess(), 0) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::{Duration, Instant};

    const OTHER: &str = "side::tests::del_otro_lado";

    /// El otro proceso de estas pruebas: este mismo programa, al que se le pide solo esta.
    #[test]
    fn del_otro_lado() {
        if std::env::args().nth(1).as_deref() != Some(OTHER) {
            return;
        }
        listen(|(what, n): (String, u32)| match what.as_str() {
            "die" => leave(),
            "wait" => std::thread::sleep(Duration::from_millis(n.into())),
            "raw" => {
                let mut out = std::io::stdout().lock();
                out.write_all(&[&[1][..], &n.to_le_bytes(), &vec![7; n as usize]].concat()).unwrap();
                out.flush().unwrap();
            }
            "many" => (0..n).for_each(|i| _ = tell(&("x".repeat(1000), i))),
            "write" => std::fs::write(std::env::temp_dir().join(format!("tessera-side-{n}")), "listo").unwrap(),
            _ => tell(&(what, n + 1)).unwrap(),
        });
    }

    fn until(what: &str, mut f: impl FnMut() -> bool) {
        let start = Instant::now();
        while !f() {
            assert!(start.elapsed() < Duration::from_secs(20), "{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    type Said = (String, u32);

    fn open() -> (Side<Said>, Arc<AtomicU32>) {
        let woken = Arc::new(AtomicU32::new(0));
        let mine = woken.clone();
        let wake = move || _ = mine.fetch_add(1, Ordering::SeqCst);
        (Side::open(std::env::current_exe().unwrap(), OTHER, wake), woken)
    }

    fn hear(s: &Side<Said>, n: usize) -> Vec<Said> {
        let mut all = vec![];
        until("contesta a todo", || {
            all.extend(s.heard());
            all.len() >= n
        });
        all
    }

    #[test]
    fn contesta_a_todo_y_en_orden() {
        let (s, woken) = open();
        let say = |what: &str, n: u32| s.say(&(what, n)).unwrap();
        // También a lo que se le dice mientras arranca.
        (0..3).for_each(|i| say("ñandú «1»\n", i));
        let want = |r: std::ops::Range<u32>| r.map(|i| ("ñandú «1»\n".to_string(), i + 1)).collect::<Vec<_>>();
        assert_eq!(hear(&s, 3), want(0..3));
        (3..6).for_each(|i| say("ñandú «1»\n", i));
        assert_eq!(hear(&s, 3), want(3..6));
        assert_eq!((s.heard(), s.over()), (vec![], false));
        until("avisa de cada cosa", || woken.load(Ordering::SeqCst) == 6);
        let pid = s.pid().unwrap();
        drop(s);
        until("al soltarlo termina", || !alive(pid));
        assert_eq!(woken.load(Ordering::SeqCst), 6, "no avisa de lo que se le ha pedido");
    }

    #[test]
    fn puede_no_contestar_por_lineas() {
        // Este mismo programa escribe también lo suyo: lo que se le pide va detrás de un uno.
        let next = |from: &mut BufReader<ChildStdout>| {
            let mut long = [0; 4];
            if from.skip_until(1)? == 0 {
                return Ok(None);
            }
            from.read_exact(&mut long)?;
            let mut all = vec![0; u32::from_le_bytes(long) as usize];
            from.read_exact(&mut all)?;
            Ok(Some(all))
        };
        let s = Side::<Vec<u8>>::open_with(std::env::current_exe().unwrap(), OTHER, || {}, next);
        let all = [0, 5, 300_000, 1];
        all.iter().for_each(|n| s.say(&("raw", n)).unwrap());
        let mut got = vec![];
        until("contesta a todo", || {
            got.extend(s.heard());
            got.len() == all.len()
        });
        assert!(got.iter().zip(all).all(|(a, n)| a.len() == n && a.iter().all(|b| *b == 7)));
        s.say(&("die", 0)).unwrap();
        until("se sabe que ha terminado", || s.over());
    }

    #[test]
    fn si_se_cae_se_sabe() {
        let (s, woken) = open();
        s.say(&("uno", 1)).unwrap();
        s.say(&("die", 0)).unwrap();
        until("se sabe", || s.over());
        until("avisa", || woken.load(Ordering::SeqCst) == 2);
        assert_eq!(s.heard(), [("uno".to_string(), 2)], "lo que dijo antes vale");
        assert!(s.say(&("dos", 2)).is_err());
        let woken = Arc::new(AtomicU32::new(0));
        let mine = woken.clone();
        let s = Side::<Said>::open("no-existe.exe".into(), "", move || _ = mine.fetch_add(1, Ordering::SeqCst));
        until("avisa aunque no arranque", || woken.load(Ordering::SeqCst) == 1);
        assert!(s.over() && s.pid().is_none() && s.say(&("tres", 3)).is_err());
    }

    #[test]
    fn lo_ultimo_que_se_le_pide_se_hace_aunque_ya_no_se_le_escuche() {
        for (n, ready) in [(std::process::id() * 10, false), (std::process::id() * 10 + 1, true)] {
            let done = std::env::temp_dir().join(format!("tessera-side-{n}"));
            let (s, woken) = open();
            if ready {
                s.say(&("uno", 1)).unwrap();
                hear(&s, 1);
            }
            let before = woken.load(Ordering::SeqCst);
            s.say(&("wait", 200)).unwrap();
            // Más de lo que cabe sin que nadie lo lea.
            s.say(&("many", 300)).unwrap();
            s.say(&("write", n)).unwrap();
            let pid = s.pid();
            s.finish();
            assert!(!done.exists());
            until("lo hace", || done.exists());
            pid.into_iter().for_each(|pid| until("y termina", || !alive(pid)));
            assert_eq!(woken.load(Ordering::SeqCst), before);
            let _ = std::fs::remove_file(done);
        }
        // Sin nada que acabar, no se queda.
        let (s, _) = open();
        s.finish();
    }

    fn alive(pid: u32) -> bool {
        use windows::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
        use windows::Win32::System::Threading::*;
        unsafe {
            let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
            let mut code = 0;
            let _ = GetExitCodeProcess(p, &mut code);
            let _ = CloseHandle(p);
            code == STILL_ACTIVE.0 as u32
        }
    }
}
