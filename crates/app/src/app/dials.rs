//! El centro de control y los avisos, abiertos: lo que se sabe de cada cosa, lo que cuenta el proceso que
//! le pregunta a Windows y lo que se hace con lo que se pulsa. Qué hay en cada uno y cómo se ve está en
//! [`tessera_core::center`] y en [`tessera_core::notices`].

use super::menu::{one, tool};
use super::panel::{Open, View};
use super::{App, T_PANEL, WM_CENTER, memory, moved_to};
use crate::center::ORDER;
use crate::index::Index;
use crate::programs::{How, LISTED};
use crate::sample::{self, Sampler};
use crate::side::Side;
use crate::surface::{Pixels, Renderer};
use crate::win::{self, id};
use crate::{icons, log, paths, tweaks};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use tessera_core::center::{self, Ask, Center, Dial, Do, Known, Level, Own, Page, Tell, Tile, Watch, image_of};
use tessera_core::command::{Command, Panel};
use tessera_core::edit;
use tessera_core::geom::Dir;
use tessera_core::menu::Item;
use tessera_core::notices::Notices;
use tessera_core::panels::{Board, Kit};
use tessera_core::reach::Key;
use tessera_core::template::{Snapshot, Source};
use tessera_core::ui::{Op, Scene};
use windows::Win32::Foundation::*;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Lo que casi nunca cambia del equipo, para enseñarlo mientras Windows contesta.
const KNOWN: &str = "equipo.json";
/// El centro de avisos de Windows.
const NOTICES: &str = "ms-actioncenter:";

enum Kind {
    Center(Box<Center>),
    Notices(Box<Notices>),
}

pub(super) struct Dials {
    kind: Kind,
    /// Quien le pregunta a Windows.
    side: Option<Side<Tell>>,
    /// Ya se ha caído una vez.
    fell: bool,
    snap: Snapshot,
    sampler: Sampler,
    /// El menú que había al bajar el botón del ratón. Eso lo cierra, y el mismo clic no lo vuelve a abrir.
    shut: Option<Dial>,
}

impl Dials {
    fn new(kind: Kind, sampler: Sampler) -> Self {
        Self { kind, side: None, fell: false, snap: Snapshot::default(), sampler, shut: None }
    }

    fn board(&self) -> &dyn Board {
        match &self.kind {
            Kind::Center(c) => &**c,
            Kind::Notices(n) => &**n,
        }
    }

    fn board_mut(&mut self) -> &mut dyn Board {
        match &mut self.kind {
            Kind::Center(c) => &mut **c,
            Kind::Notices(n) => &mut **n,
        }
    }

    pub(super) fn is(&self, which: Panel) -> bool {
        matches!((&self.kind, which), (Kind::Center(_), Panel::Controls) | (Kind::Notices(_), Panel::Notices))
    }

    /// Hay que seguir cuadro a cuadro: algo se mueve, o falta algún icono.
    pub(super) fn moves(&self) -> bool {
        let lacks = matches!(&self.kind, Kind::Center(c) if c.lacks().is_some());
        lacks || self.board().stirs() || self.board().rolls()
    }

    pub(super) fn rolls(&self) -> bool {
        self.board().rolls()
    }

    pub(super) fn draw(&mut self, k: &Kit) -> ((f32, f32), Scene) {
        self.board_mut().draw(k)
    }

    pub(super) fn menu(&self, d: Dial, now: f64) -> Vec<Item<Do>> {
        self.board().menu(d, now)
    }

    /// Algo que ha contado el otro proceso. Devuelve qué es ahora `on`, que puede haber cambiado de sitio.
    fn hear(&mut self, t: Tell, on: Option<Dial>, i: &Index, r: &Renderer, now: f64) -> Option<Dial> {
        match (&mut self.kind, t) {
            (Kind::Center(c), Tell::Cover(cover)) => {
                c.cover = cover.and_then(|c| Some(Pixels { side: c.side, data: c.dots()? })).map(|p| {
                    let mut h = DefaultHasher::new();
                    p.data.hash(&mut h);
                    r.add_image(h.finish(), p);
                    h.finish()
                });
                r.keep_images(|image| c.cover == Some(image) || c.images.contains_key(&image));
                on
            }
            (Kind::Center(c), Tell::Sound(sound)) => {
                let was = c.known.sound.clone();
                c.hear(Tell::Sound(sound), now);
                on.and_then(|d| center::follow(d, &was, &c.known.sound))
            }
            (Kind::Notices(n), Tell::Notices(Some(all))) => {
                let mut pictures = None;
                for a in &all {
                    let image = image_of(&a.aumid);
                    if n.images.contains(&image) {
                        continue;
                    }
                    let pictures = pictures.get_or_insert_with(|| i.pictures());
                    let own = pictures.as_mut().and_then(|p| p.get(i.by_id(&a.aumid)?));
                    if let Some(p) = own {
                        r.add_image(image, p);
                        n.images.insert(image);
                    }
                }
                n.hear(Tell::Notices(Some(all)), now);
                on
            }
            (Kind::Center(c), t) => {
                c.hear(t, now);
                on
            }
            (Kind::Notices(n), t) => {
                n.hear(t, now);
                on
            }
        }
    }

    /// Pone el icono de un programa que suena, si falta alguno. Van de uno en uno para no parar el dibujo,
    /// y los que hay que sacar de su programa, que tardan más, esperan a que nada se mueva.
    fn fetch(&mut self, index: &Index, r: &Renderer, side: u32) -> bool {
        let Kind::Center(c) = &mut self.kind else { return false };
        let Some(path) = c.lacks().map(String::from) else { return false };
        let at = match path.strip_prefix(LISTED) {
            Some(id) => index.by_id(id),
            None => index.owner("", &path),
        };
        let known = at.and_then(|i| index.icon(i));
        if known.is_none() && c.stirs() {
            return false;
        }
        let picture = known.or_else(|| icons::of_file(&path, side));
        c.images.insert(image_of(&path), picture.is_some());
        if let Some(p) = picture {
            r.add_image(image_of(&path), p);
        }
        true
    }

    /// Lo que enseña, para `tesserac`. Lo que dice, que es de quien lo usa, solo en las pruebas.
    pub(super) fn describe(&self, s: &Scene) -> Value {
        let text = |o: &Op| if let Op::Text { text, .. } = o { Some(text.clone()) } else { None };
        let texts = std::env::var_os("TESSERA_STATE_DIR").map(|_| s.ops.iter().filter_map(text).collect::<Vec<_>>());
        let side = self.side.as_ref().and_then(Side::pid);
        let on = |d: Option<Dial>| d.map(|d| format!("{d:?}"));
        match &self.kind {
            Kind::Center(c) => json!({
                "page": if c.page() == Page::Main { "main" } else { "sound" },
                "cpu": c.own.cpu,
                "volume": c.own.volume.map(sample::shown),
                "on": on(c.hand.on),
                "side": side,
                "texts": texts,
            }),
            Kind::Notices(n) => json!({"page": "notices", "on": on(n.hand.on), "side": side, "texts": texts}),
        }
    }
}

/// Lo que hace una tecla en un panel. `again` si se repite por mantenerla pulsada: moverse sí, pero lo que
/// hace algo se hace una vez.
fn key(vk: VIRTUAL_KEY, shift: bool, again: bool) -> Option<Key> {
    Some(match vk {
        VK_LEFT => Key::Go(Dir::Left),
        VK_RIGHT => Key::Go(Dir::Right),
        VK_UP => Key::Go(Dir::Up),
        VK_DOWN => Key::Go(Dir::Down),
        VK_TAB if shift => Key::Previous,
        VK_TAB => Key::Next,
        VK_HOME => Key::Home,
        VK_END => Key::End,
        VK_PRIOR => Key::PageUp,
        VK_NEXT => Key::PageDown,
        _ if again => return None,
        VK_RETURN | VK_SPACE => Key::Act,
        VK_APPS => Key::More,
        VK_F10 if shift => Key::More,
        VK_ESCAPE => Key::Escape,
        VK_BACK => Key::Back,
        VK_DELETE => Key::Delete,
        _ => return None,
    })
}

impl App {
    pub(super) fn dials(&mut self) -> Option<&mut Dials> {
        self.panel.as_mut().and_then(Open::dials).map(|(d, ..)| d)
    }

    // ------------------------------------------------------------ abrir y cerrar

    pub(super) fn new_dials(&mut self, which: Panel) -> Dials {
        let s = &self.settings;
        if which == Panel::Notices {
            return Dials::new(Kind::Notices(Box::new(Notices::new(s.spanish, sample::now()))), Sampler::default());
        }
        let mut c = Center::new(s.spanish, s.controls.tiles.clone());
        c.known = self.known.get_or_insert_with(|| paths::load(KNOWN).unwrap_or_default()).clone();
        c.known.light = c.known.light.filter(|_| s.controls.brightness);
        Dials::new(Kind::Center(Box::new(c)), Sampler::opening(&self.past))
    }

    /// El panel ya está abierto: se empieza a preguntar. Mientras contesta, los avisos son los que había.
    pub(super) fn start_dials(&mut self) {
        let now = self.now();
        if let Some((d, _, r)) = self.panel.as_mut().and_then(Open::dials)
            && d.is(Panel::Notices)
        {
            if let Some(all) = self.notices.take() {
                d.hear(Tell::Notices(Some(all)), None, &self.index, r, now);
            }
            self.see_news();
        }
        self.open_side();
        self.refresh_volume();
        self.refresh_own();
        self.tick_dials();
    }

    fn open_side(&mut self) {
        let (main, brightness) = (id(self.main), self.settings.controls.brightness);
        let Some((d, surface, _)) = self.panel.as_mut().and_then(Open::dials) else { return };
        let Ok(me) = std::env::current_exe() else { return };
        let what = match &d.kind {
            Kind::Center(_) => Watch::Center {
                screen: brightness.then(|| win::output_of(surface.monitor)).flatten(),
                cover: (center::COVER.0 * surface.scale).round() as u32,
            },
            Kind::Notices(n) => Watch::Notices(n.kept().unwrap_or_default()),
        };
        let side = Side::open(me, ORDER, move || {
            let _ = unsafe { PostMessageW(Some(win::hwnd(main)), WM_CENTER, WPARAM(0), LPARAM(0)) };
        });
        let _ = side.say(&Ask::Watch(what));
        d.side = Some(side);
    }

    /// Ya no se ve: el otro proceso acaba lo que se le haya pedido y termina. Lo que casi nunca cambia del
    /// equipo se guarda, si es otro.
    pub(super) fn leave_dials(&mut self) {
        let Some(View::Dials(d)) = self.panel.as_mut().map(|p| &mut p.view) else { return };
        d.side.take().into_iter().for_each(Side::finish);
        let known = match &d.kind {
            Kind::Center(c) => c.known.kept(),
            Kind::Notices(n) => {
                self.notices = n.kept();
                return self.see_news();
            }
        };
        let written = |k: &Known| serde_json::to_string(k).ok();
        if self.known.as_ref().and_then(written) != written(&known)
            && let Err(e) = paths::save(KNOWN, &known)
        {
            log::line(&e);
        }
        self.known = Some(known);
    }

    // --------------------------------------------------------------- lo que se sabe

    /// Lo que sabe Tessera por su cuenta, que puede haber cambiado.
    pub(super) fn refresh_own(&mut self) {
        let Some((d, ..)) = self.panel.as_mut().and_then(Open::dials) else { return };
        let s = &self.settings;
        match &mut d.kind {
            Kind::Center(c) => {
                let layout = self.wm.ws(self.wm.active()).layout;
                let tiling = s.tuning.tiling.then_some((!self.activity.paused).then_some(layout));
                let taskbar = s.taskbar.hide.then_some(self.peeking);
                (c.spanish, c.tiles) = (s.spanish, s.controls.tiles.clone());
                c.own = Own { dark: tweaks::is_dark(), tiling, taskbar, ..c.own };
            }
            Kind::Notices(n) => {
                n.spanish = s.spanish;
                n.tick(sample::now());
            }
        }
        self.refresh_panel();
    }

    pub(super) fn show_volume(&mut self, volume: Option<Level>) {
        if let Some(Kind::Center(c)) = self.dials().map(|d| &mut d.kind)
            && c.own.volume != volume
        {
            c.own.volume = volume;
            self.refresh_panel();
        }
    }

    /// Lo que cambia sin que nadie avise: lo que ocupa el equipo y la hora.
    pub(super) fn tick_dials(&mut self) {
        let Some(d) = self.dials() else { return self.stop_timer(T_PANEL) };
        let next = match &mut d.kind {
            Kind::Center(c) => {
                d.sampler.read(&BTreeSet::from([Source::Cpu, Source::RamUsed, Source::Battery]), &mut d.snap);
                let (s, cpu) = (&d.snap, d.sampler.cpu.shown());
                let ram = s.ram_used as f32 * 100.0 / s.ram_total.max(1) as f32;
                c.own = Own { cpu, ram, battery: s.battery, own_mb: memory().0, ..c.own };
                d.sampler.cpu.wait(unsafe { GetTickCount64() }).max(10) as u32
            }
            Kind::Notices(n) => {
                n.tick(sample::now());
                sample::until_next(false)
            }
        };
        self.timer(T_PANEL, next);
        if !self.sampler.audio.tells() {
            self.refresh_volume();
        }
        self.refresh_panel();
    }

    /// El otro proceso ha contado algo, o se ha caído.
    pub(super) fn hear_dials(&mut self) {
        let (now, menu) = (self.now(), self.menu_dial());
        let Some((d, _, renderer)) = self.panel.as_mut().and_then(Open::dials) else { return };
        let Some(side) = &d.side else { return };
        let (heard, over) = (side.heard(), side.over());
        let mut on = menu;
        for t in heard {
            on = d.hear(t, on, &self.index, renderer, now);
        }
        let on = on.filter(|on| d.board().there(*on, now));
        if menu.is_some() {
            self.follow_menu(on);
        }
        if over {
            self.revive();
        }
        self.refresh_panel();
    }

    /// El otro proceso se ha caído. Se arranca otra vez, y si vuelve a pasar se sigue sin él. Sin él no hay
    /// avisos: los enseña Windows.
    fn revive(&mut self) {
        let Some(d) = self.dials() else { return };
        if !std::mem::replace(&mut d.fell, true) {
            return self.open_side();
        }
        d.side = None;
        let empty = d.is(Panel::Notices);
        log::line("centro: el proceso que le pregunta a Windows se ha caído dos veces");
        if empty {
            self.panel_command(&Command::Open(NOTICES.into()));
        }
    }

    // --------------------------------------------------------------- lo que se hace

    /// Un cuadro.
    pub(super) fn step_dials(&mut self) {
        let now = self.now();
        let Some((d, surface, renderer)) = self.panel.as_mut().and_then(Open::dials) else { return };
        let stirs = d.board().stirs();
        let does = d.board_mut().step(now);
        // Para mover la lista no hace falta volver a dibujarla.
        if let Some((by, more)) = d.board_mut().roll(now, surface.scale) {
            surface.scroll(by, more, now);
        }
        let fetched = d.fetch(&self.index, renderer, (center::ICON * surface.scale).round() as u32);
        if stirs || fetched {
            self.refresh_panel();
        }
        does.into_iter().for_each(|d| self.do_dial(d, false));
    }

    pub(super) fn on_dials(&mut self, msg: u32, wp: usize, lp: isize) {
        let (now, moves) = (self.now(), self.pace() > 0.0);
        let (menu, quiet) = (self.menu_dial(), self.menu_on().is_none());
        let Some((d, surface, _)) = self.panel.as_mut().and_then(Open::dials) else { return };
        let scale = surface.scale;
        let point = |x: i32, y: i32| (x as f32 / scale, y as f32 / scale);
        let (x, y) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
        let keyboard = matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN);
        let does = match msg {
            WM_LBUTTONDOWN => {
                d.shut = menu;
                d.board_mut().down(&surface.scene, point(x, y), now, moves);
                surface.press(true, now);
                let _ = unsafe { SetCapture(surface.hwnd) };
                vec![]
            }
            WM_LBUTTONUP => {
                let mut does = d.board_mut().up(&surface.scene, point(x, y), now);
                let shut = d.shut.take().map(Do::Menu);
                does.retain(|a| Some(a) != shut.as_ref());
                surface.press(false, now);
                let _ = unsafe { ReleaseCapture() };
                does
            }
            WM_CAPTURECHANGED => {
                d.board_mut().lost(now);
                vec![]
            }
            WM_MOUSEMOVE => {
                d.board_mut().drag(&surface.scene, point(x, y), now);
                // Lo que se arrastra se dibuja una vez por cuadro.
                if !d.board_mut().moved(moved_to(wp)) {
                    return;
                }
                vec![]
            }
            // Con un menú encima, lo que hay debajo se queda como está.
            WM_MOUSEWHEEL if quiet => {
                let (at, turns) = (surface.rect, (wp >> 16) as i16 as f32 / WHEEL_DELTA as f32);
                let at = point(x - at.x, y - at.y);
                d.board_mut().wheel(turns, win::wheel_lines(), &surface.scene, at, now, moves)
            }
            // Las que llegan así llevan Alt, menos F10.
            WM_SYSKEYDOWN if wp as u16 != VK_F10.0 => return,
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
                let Some(k) = key(VIRTUAL_KEY(wp as u16), shift, lp & 1 << 30 != 0) else { return };
                d.board_mut().key(k, now, moves)
            }
            _ => return,
        };
        does.into_iter().for_each(|d| self.do_dial(d, keyboard));
        self.refresh_panel();
    }

    /// Hace algo elegido en un panel o en uno de sus menús.
    pub(super) fn do_dial(&mut self, d: Do, keyboard: bool) {
        let now = self.now();
        match d {
            Do::Ask(a) => {
                let Some(d) = self.dials() else { return };
                if d.side.as_ref().is_none_or(|s| s.say(&a).is_err()) {
                    d.board_mut().hear(Tell::Failed(a), now);
                }
            }
            Do::Run(c) => self.panel_command(&c),
            Do::Tool(name) => {
                self.close_panel(false);
                self.report(self.open(How::Normal, &tool(name)));
            }
            Do::Menu(d) => self.dial_menu(d, keyboard),
            Do::Tiles(all) => self.configure(|text| edit::set(text, one("controls", "tiles"), &Tile::written(&all))),
            Do::Note(n) => {
                let does = self.dials().map(|d| d.board_mut().click(Dial::Note(n), now));
                does.into_iter().flatten().for_each(|d| self.do_dial(d, keyboard));
            }
            Do::Volume(to) => {
                self.sampler.audio.set(to / 100.0);
                self.refresh_volume();
            }
            Do::Close => self.close_panel(true),
        }
        self.refresh_panel();
    }

    /// Algo elegido en un menú: se enseña como si ya estuviera hecho.
    pub(super) fn choose_dial(&mut self, d: Do) {
        let now = self.now();
        if let Some(open) = self.dials() {
            open.board_mut().choose(&d, now);
        }
        self.do_dial(d, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cada_tecla_hace_lo_suyo() {
        for (vk, shift, does) in [
            (VK_LEFT, false, Some(Key::Go(Dir::Left))),
            (VK_RIGHT, false, Some(Key::Go(Dir::Right))),
            (VK_UP, false, Some(Key::Go(Dir::Up))),
            (VK_DOWN, false, Some(Key::Go(Dir::Down))),
            (VK_TAB, false, Some(Key::Next)),
            (VK_TAB, true, Some(Key::Previous)),
            (VK_HOME, false, Some(Key::Home)),
            (VK_END, false, Some(Key::End)),
            (VK_PRIOR, false, Some(Key::PageUp)),
            (VK_NEXT, false, Some(Key::PageDown)),
        ] {
            // Mantenerlas pulsadas las repite.
            assert_eq!((key(vk, shift, false), key(vk, shift, true)), (does, does), "{vk:?}");
        }
        for (vk, shift, does) in [
            (VK_RETURN, false, Some(Key::Act)),
            (VK_SPACE, false, Some(Key::Act)),
            (VK_APPS, false, Some(Key::More)),
            (VK_F10, true, Some(Key::More)),
            (VK_F10, false, None),
            (VK_ESCAPE, false, Some(Key::Escape)),
            (VK_BACK, false, Some(Key::Back)),
            (VK_DELETE, false, Some(Key::Delete)),
            (VK_A, false, None),
        ] {
            assert_eq!((key(vk, shift, false), key(vk, shift, true)), (does, None), "{vk:?}");
        }
    }
}
