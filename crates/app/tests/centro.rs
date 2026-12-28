//! El proceso que mira y cambia lo que enseñan los dos paneles, con Windows de verdad: la energía, la red, un
//! programa que suena y los avisos. Las máquinas de pruebas no tienen sonido, radios ni una pantalla con
//! brillo: de eso se comprueba que lo dice y que no se queda esperando.
#![cfg(windows)]

mod comun;

use comun::*;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{Receiver, channel};
use std::thread::JoinHandle;
use tessera_app::side::Side;
use tessera_app::{center, region, win};
use tessera_core::center::*;
use tessera_core::command::Media;
use tessera_core::notices::Notice;
use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::TypedEventHandler;
use windows::Media::*;
use windows::Storage::StorageFile;
use windows::Storage::Streams::RandomAccessStreamReference;
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
use windows::Win32::Foundation::{ERROR_SUCCESS, HWND, WIN32_ERROR};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::System::Registry::*;
use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{GUID, HSTRING, Ref, Result, factory, s, w};

/// Lo último que ha contado de cada cosa.
#[derive(Debug, Default)]
struct Knows {
    net: Option<Net>,
    radios: Option<Radios>,
    energy: Option<Option<Energy>>,
    night: Option<Option<bool>>,
    light: Option<Option<f32>>,
    sound: Option<Sound>,
    playing: Option<Option<Playing>>,
    cover: Option<Option<Cover>>,
    notices: Option<Option<Vec<Notice>>>,
    failed: Vec<Ask>,
}

impl Knows {
    fn hear(&mut self, t: Tell) {
        match t {
            Tell::Net(n) => self.net = Some(n),
            Tell::Radios(r) => self.radios = Some(r),
            Tell::Energy(e) => self.energy = Some(e),
            Tell::Night(n) => self.night = Some(n),
            Tell::Light(l) => self.light = Some(l),
            Tell::Sound(s) => self.sound = Some(s),
            Tell::Playing(p) => self.playing = Some(p),
            Tell::Cover(c) => self.cover = Some(c),
            Tell::Notices(n) => self.notices = Some(n),
            Tell::Failed(a) => self.failed.push(a),
        }
    }

    fn song(&self) -> Option<&Playing> {
        self.playing.as_ref()?.as_ref()
    }

    fn all(&self) -> &[Notice] {
        self.notices.as_ref().and_then(Option::as_deref).unwrap_or_default()
    }
}

struct Talk(Side<Tell>, Knows);

impl Talk {
    fn open(watch: Watch) -> Self {
        let side = Side::open(exe("tessera.exe"), center::ORDER, || {});
        side.say(&Ask::Watch(watch)).unwrap();
        Self(side, Knows::default())
    }

    fn ask(&self, a: Ask) {
        self.0.say(&a).unwrap();
    }

    fn until(&mut self, what: &str, f: impl Fn(&Knows) -> bool) {
        until(what, || {
            self.0.heard().into_iter().for_each(|t| self.1.hear(t));
            let done = f(&self.1);
            assert!(done || !self.0.over(), "se ha caído esperando: {what}\n{:?}", self.1);
            done
        });
    }

    /// Pide algo que no se puede hacer, y lo dice.
    fn refuses(&mut self, a: Ask) {
        self.ask(a.clone());
        self.until(&format!("no se puede: {a:?}"), |k| k.failed.contains(&a));
    }

    fn pid(&self) -> u32 {
        self.0.pid().unwrap()
    }

    /// Lo que gasta sin que pase nada.
    fn rest(&self, what: &str) {
        let (pid, before) = (self.pid(), cpu_ms(self.pid()));
        wait(10_000);
        let cpu = (cpu_ms(pid) - before) / 100.0;
        println!("{what}: {cpu:.2} % de un núcleo y {:.1} MB", memory(pid));
    }

    /// Se cierra el panel: acaba lo que tenga pendiente y se va.
    fn finish(self) {
        let pid = self.pid();
        self.0.finish();
        until_ms(3500, "se va", || !alive(pid));
    }
}

// ------------------------------------------------------------------- la energía

const BALANCED: &str = "381b4222-f694-41f0-9685-ff5bb260df2e";
const FAST: &str = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";

fn powercfg(args: &[&str]) -> String {
    let out = Command::new("powercfg").args(args).output().unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// El plan de antes, para dejarlo como estaba.
struct Plan(String);

impl Plan {
    fn keep() -> Self {
        let said = powercfg(&["/getactivescheme"]);
        let is = |w: &&str| w.len() == 36 && w.matches('-').count() == 4;
        Self(said.split_whitespace().find(is).expect(&said).into())
    }
}

impl Drop for Plan {
    fn drop(&mut self) {
        powercfg(&["/setactive", &self.0]);
    }
}

/// El modo con el que de verdad trabaja Windows.
fn mode() -> GUID {
    type Get = unsafe extern "system" fn(*mut GUID) -> WIN32_ERROR;
    let mut mode = GUID::zeroed();
    let get = unsafe { win::optional::<Get>(w!("powrprof.dll"), s!("PowerGetEffectiveOverlayScheme")) }.unwrap();
    assert_eq!(unsafe { get(&mut mode) }, ERROR_SUCCESS);
    mode
}

// ------------------------------------------------------------- un programa que suena

/// Una imagen el triple de ancha que de alta: roja, verde y azul.
fn picture(dir: &Path) -> PathBuf {
    let (side, mut dots) = (30u32, vec![]);
    for _ in 0..side {
        for color in [[0u8, 0, 255, 0], [0, 255, 0, 0], [255, 0, 0, 0]] {
            (0..side).for_each(|_| dots.extend(color));
        }
    }
    let mut file = b"BM".to_vec();
    [54 + dots.len() as u32, 0, 54, 40, side * 3, side].iter().for_each(|n| file.extend(n.to_le_bytes()));
    [1u16, 32].iter().for_each(|n| file.extend(n.to_le_bytes()));
    [0u32; 6].iter().for_each(|n| file.extend(n.to_le_bytes()));
    file.extend(dots);
    let path = dir.join("caratula.bmp");
    std::fs::write(&path, file).unwrap();
    path
}

/// Lo que enseña a Windows cualquier reproductor. Al soltarlo deja de sonar.
struct Player {
    window: isize,
    pressed: Receiver<SystemMediaTransportControlsButton>,
    thread: Option<JoinHandle<()>>,
}

const SONG: u32 = WM_APP + 1;

impl Player {
    fn start(cover: PathBuf) -> Self {
        let ((send, pressed), (tell, window)) = (channel(), channel());
        let thread = std::thread::spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let name = w!("Reproductor de prueba");
            let made =
                CreateWindowExW(Default::default(), w!("STATIC"), name, WS_POPUP, 0, 0, 9, 9, None, None, None, None);
            let h = made.unwrap();
            let shows = Self::shows(h, move |b| send.send(b).unwrap()).unwrap();
            Self::song(&shows, "Una canción con eñe", Some(&cover)).unwrap();
            tell.send(win::id(h)).unwrap();
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                match m.message {
                    SONG => Self::song(&shows, "Otra", None).unwrap(),
                    WM_CLOSE => break,
                    _ => _ = DispatchMessageW(&m),
                }
            }
            shows.SetIsEnabled(false).unwrap();
            let _ = DestroyWindow(h);
        });
        Self { window: window.recv().unwrap(), pressed, thread: Some(thread) }
    }

    fn shows(
        h: HWND,
        pressed: impl Fn(SystemMediaTransportControlsButton) + Send + Sync + 'static,
    ) -> Result<SystemMediaTransportControls> {
        let from = factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
        let c: SystemMediaTransportControls = unsafe { from.GetForWindow(h)? };
        c.SetIsEnabled(true)?;
        c.SetIsPlayEnabled(true)?;
        c.SetIsPauseEnabled(true)?;
        c.SetIsNextEnabled(true)?;
        c.SetPlaybackStatus(MediaPlaybackStatus::Playing)?;
        let own = c.clone();
        c.ButtonPressed(&TypedEventHandler::new(
            move |_, e: Ref<SystemMediaTransportControlsButtonPressedEventArgs>| {
                let b = e.ok()?.Button()?;
                match b {
                    SystemMediaTransportControlsButton::Pause => own.SetPlaybackStatus(MediaPlaybackStatus::Paused)?,
                    SystemMediaTransportControlsButton::Play => own.SetPlaybackStatus(MediaPlaybackStatus::Playing)?,
                    _ => {}
                }
                pressed(b);
                Ok(())
            },
        ))?;
        Ok(c)
    }

    fn song(c: &SystemMediaTransportControls, title: &str, cover: Option<&Path>) -> Result<()> {
        let d = c.DisplayUpdater()?;
        d.ClearAll()?;
        d.SetType(MediaPlaybackType::Music)?;
        d.MusicProperties()?.SetTitle(&HSTRING::from(title))?;
        d.MusicProperties()?.SetArtist(&HSTRING::from("Alguien"))?;
        if let Some(cover) = cover {
            let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(cover))?.join()?;
            d.SetThumbnail(&RandomAccessStreamReference::CreateFromFile(&file)?)?;
        }
        d.Update()
    }

    fn post(&self, message: u32) {
        unsafe { PostMessageW(Some(win::hwnd(self.window)), message, Default::default(), Default::default()) }.unwrap();
    }

    fn hears(&self, b: SystemMediaTransportControlsButton) {
        assert_eq!(self.pressed.recv_timeout(std::time::Duration::from_secs(5)), Ok(b));
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.post(WM_CLOSE);
        self.thread.take().unwrap().join().unwrap();
    }
}

// -------------------------------------------------------------------- los avisos

/// Un valor del registro que se cambia mientras dura la prueba.
struct Changed(HSTRING, HSTRING, Option<Vec<u16>>);

impl Changed {
    fn text(key: &str, name: &str, to: &str) -> Self {
        let (key, name) = (HSTRING::from(key), HSTRING::from(name));
        let (mut old, mut n) = ([0u16; 64], 128u32);
        let read = unsafe {
            let to = Some(old.as_mut_ptr().cast());
            RegGetValueW(HKEY_CURRENT_USER, &key, &name, RRF_RT_REG_SZ, None, to, Some(&mut n))
        };
        let old = (read == ERROR_SUCCESS).then(|| old[..n as usize / 2].to_vec());
        let made = Self(key, name, old);
        made.put(&win::wide(to));
        made
    }

    fn put(&self, to: &[u16]) {
        let (from, n) = (Some(to.as_ptr().cast()), size_of_val(to) as u32);
        let r = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &self.0, &self.1, REG_SZ.0, from, n) };
        assert_eq!(r, ERROR_SUCCESS);
    }
}

impl Drop for Changed {
    fn drop(&mut self) {
        match &self.2 {
            Some(old) => self.put(old),
            None => _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &self.0) },
        }
    }
}

const ALLOWED: &str =
    r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\userNotificationListener";
const MAIL: &str = "Tessera.Prueba.Correo";
const CHAT: &str = "Tessera.Prueba.Chat";

fn notify(app: &str, inside: &str) {
    let xml = XmlDocument::new().unwrap();
    let whole = format!("<toast><visual><binding template='ToastGeneric'>{inside}</binding></visual></toast>");
    xml.LoadXml(&HSTRING::from(whole)).unwrap();
    let toast = ToastNotification::CreateToastNotification(&xml).unwrap();
    let to = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(app)).unwrap();
    to.Show(&toast).unwrap();
}

/// Lo que haya escrito Tessera en su carpeta, en cualquiera de las dos formas de guardar un texto.
fn written(dir: &Path, text: &str) -> Option<PathBuf> {
    let wide: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let has = |all: &[u8], what: &[u8]| all.windows(what.len()).any(|w| w == what);
    let files = std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().path()).filter(|p| p.is_file());
    files.into_iter().find(|p| std::fs::read(p).is_ok_and(|all| has(&all, text.as_bytes()) || has(&all, &wide)))
}

#[test]
fn centro() {
    let t = Tessera::start("");
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let song = |k: &Knows, title: &str, on: bool| k.song().is_some_and(|p| p.title == title && p.on == on);

    // ------------------------------------------------------------- el centro de control
    let plan = Plan::keep();
    powercfg(&["/setactive", BALANCED]);
    let screen = Some(r"\\.\DISPLAY1".into());
    let mut c = Talk::open(Watch::Center { screen, cover: 48 });
    c.until("todo", |k| {
        let short = k.net.is_some() && k.radios.is_some() && k.energy.is_some() && k.night.is_some();
        short && k.light.is_some() && k.sound.is_some() && k.playing.is_some() && k.cover.is_some()
    });
    println!("{:#?}", c.1);
    let net = c.1.net.clone().unwrap();
    assert!(net.link == Link::Wire && net.internet && !net.name.is_empty(), "{net:?}");
    assert_eq!((&c.1.playing, &c.1.cover), (&Some(None), &Some(None)));
    c.rest("el centro de control quieto");

    // La energía, de verdad.
    assert!(c.1.energy.unwrap().is_some());
    for (to, guid) in [
        (Energy::Best, 0xded574b5_45a0_4f42_8737_46345c09c238u128),
        (Energy::Saver, 0x961cc777_2547_4f9d_8174_7d86181b8a7a),
        (Energy::Balanced, 0),
    ] {
        c.ask(Ask::Energy(to));
        c.until("otro modo de energía", |k| k.energy == Some(Some(to)));
        until("Windows le hace caso", || mode() == GUID::from_u128(guid));
    }
    // Con otro plan Windows no hace caso, y no se ofrece.
    powercfg(&["/setactive", FAST]);
    c.until("sin modo de energía", |k| k.energy == Some(None));
    powercfg(&["/setactive", BALANCED]);
    c.until("otra vez", |k| k.energy == Some(Some(Energy::Balanced)));
    drop(plan);

    // Lo que esta máquina no tiene.
    assert_eq!(c.1.radios, Some(Radios::default()));
    for a in [Ask::Wifi(true), Ask::Bluetooth(false), Ask::Airplane(true), Ask::Airplane(false)] {
        c.refuses(a);
    }
    if c.1.light == Some(None) {
        c.refuses(Ask::Light(50.0));
    }
    if c.1.sound.as_ref().unwrap().outputs.is_empty() {
        c.refuses(Ask::Level(Who::Mic, 50.0));
        c.refuses(Ask::Hush(Who::Voice("nadie".into()), true));
        c.refuses(Ask::Output("ninguna".into()));
    }
    if c.1.night == Some(None) {
        c.refuses(Ask::Night(true));
    }

    // Un programa que suena.
    c.refuses(Ask::Media(Media::PlayPause));
    let player = Player::start(picture(&t.dir));
    c.until("suena", |k| song(k, "Una canción con eñe", true) && matches!(k.cover, Some(Some(_))));
    let p = c.1.song().unwrap();
    println!("{p:?}");
    assert_eq!((p.artist.as_str(), p.next, p.previous), ("Alguien", true, false));
    assert!(p.name.starts_with("Centro") && !p.name.ends_with(".exe"), "{}", p.name);
    let cover = c.1.cover.clone().unwrap().unwrap();
    let dots = cover.dots().unwrap();
    let at = |x: usize, y: usize| <[u8; 4]>::try_from(&dots[(y * 48 + x) * 4..][..4]).unwrap();
    assert_eq!(cover.side, 48);
    for (x, y) in [(24, 24), (0, 24), (47, 24), (24, 0), (24, 47)] {
        assert_eq!(at(x, y), [0, 255, 0, 255], "el centro de la imagen, y nada de los lados: {x}, {y}");
    }
    assert_eq!(at(0, 0), [0; 4], "las esquinas, redondas");
    c.ask(Ask::Media(Media::PlayPause));
    player.hears(SystemMediaTransportControlsButton::Pause);
    c.until("en pausa", |k| song(k, "Una canción con eñe", false));
    c.ask(Ask::Media(Media::PlayPause));
    player.hears(SystemMediaTransportControlsButton::Play);
    c.until("sigue", |k| song(k, "Una canción con eñe", true));
    c.ask(Ask::Media(Media::Next));
    player.hears(SystemMediaTransportControlsButton::Next);
    player.post(SONG);
    c.until("la siguiente, sin carátula", |k| song(k, "Otra", true) && k.cover == Some(None));
    c.rest("el centro de control con algo que suena");
    drop(player);
    c.until("se calla", |k| k.playing == Some(None));
    c.finish();

    // -------------------------------------------------------------------- los avisos
    let mut n = Talk::open(Watch::Notices);
    n.until("sin permiso", |k| k.notices == Some(None));
    let allowed = Changed::text(ALLOWED, "Value", "Allow");
    n.until("con permiso", |k| matches!(k.notices, Some(Some(_))));
    let named = Changed::text(&format!(r"Software\Classes\AppUserModelId\{MAIL}"), "DisplayName", "Correo de prueba");
    let before = region::moment();
    notify(MAIL, "<text>Un título con eñe</text><text>Primera</text><text>Segunda</text>");
    let long = "largo ".repeat(200);
    notify("MSEdge", &format!("<text>De otro</text><text>{long}</text><text placement='attribution'>quién</text>"));
    let find = |k: &Knows, title: &str| k.all().iter().find(|n| n.title == title).cloned();
    n.until("los dos", |k| find(k, "Un título con eñe").is_some() && find(k, "De otro").is_some());
    let (mail, edge) = (find(&n.1, "Un título con eñe").unwrap(), find(&n.1, "De otro").unwrap());
    println!("{before}: {mail:?}\n{edge:?}");
    assert_eq!((mail.app.as_str(), mail.aumid.as_str(), mail.opens), ("Correo de prueba", MAIL, false));
    assert_eq!(mail.body, "Primera\nSegunda");
    assert_eq!((edge.aumid.as_str(), edge.opens, edge.body.chars().count()), ("MSEdge", true, 400));
    // A la hora de aquí.
    let now = tessera_core::notices::stamp(&sample());
    assert!((now - 60..=now).contains(&mail.at), "{} y son las {now}", mail.at);
    capture("aviso");

    // Quitar uno, y al cerrar el panel acabar de quitar los demás.
    n.ask(Ask::Dismiss(vec![mail.id]));
    n.until("quitado", |k| find(k, "Un título con eñe").is_none() && find(k, "De otro").is_some());
    n.ask(Ask::Dismiss(vec![mail.id]));
    wait(500);
    n.until("ya no estaba", |_| true);
    println!("quitar uno que ya no está: {:?}", n.1.failed);
    // Windows guarda como mucho veinte de cada programa.
    let other = Changed::text(&format!(r"Software\Classes\AppUserModelId\{CHAT}"), "DisplayName", "Chat de prueba");
    for i in 0..40 {
        let from = if i % 2 == 0 { MAIL } else { CHAT };
        notify(from, &format!("<text>Aviso {i}</text><text>Con su texto, de lo más corriente</text>"));
    }
    let many = |k: &Knows| k.all().iter().filter(|n| n.title.starts_with("Aviso")).count();
    n.until("muchos", |k| many(k) == 40);
    n.rest("los avisos, con 41");
    n.ask(Ask::Dismiss(n.1.all().iter().map(|n| n.id).collect()));
    n.finish();
    let mut n = Talk::open(Watch::Notices);
    n.until("ninguno", |k| k.notices == Some(Some(vec![])));
    n.rest("los avisos, sin ninguno");
    drop(allowed);
    n.until("sin permiso otra vez", |k| k.notices == Some(None));
    n.finish();
    drop((named, other));

    // Nada de lo que decían se ha quedado en ningún sitio.
    for text in ["Un título con eñe", "Una canción con eñe", "Primera", "Con su texto", "Alguien"] {
        assert_eq!(written(&t.dir, text), None, "{text}");
    }
}

fn sample() -> tessera_core::template::Time {
    tessera_app::sample::now()
}
