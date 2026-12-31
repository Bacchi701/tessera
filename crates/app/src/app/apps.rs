//! Programas de la barra: cuáles están anclados, cuáles abiertos y qué hace un
//! clic en cada uno.

use super::{App, T_APPS, WM_INDEX};
use crate::index::{self, Index};
use crate::programs::How;
use crate::surface::Pixels;
use crate::win::{self, id};
use crate::{helper, icons, log, paths, programs};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::time::{Duration, Instant};
use tessera_core::live::AppInfo;
use tessera_core::rank;
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub(super) const PINS: &str = "anclados.json";
/// Lo que tiene que pasar sin avisar para que el siguiente aviso sea otro distinto.
const QUIET: Duration = Duration::from_secs(3);
/// Lo que distingue una ruta de un identificador.
const PATH: &str = r":\";

pub(super) struct Entry {
    /// Identificador de Windows o ruta del ejecutable, en minúsculas.
    pub key: String,
    pub name: String,
    pub image: u64,
    /// De la más reciente a la más antigua.
    pub windows: Vec<isize>,
    /// Con qué se abre; vacío si solo se conoce por sus ventanas.
    pub launch: String,
}

/// Lo que se averiguó de una ventana la primera vez que se vio.
pub(super) struct Owner {
    pid: u32,
    key: String,
    pub path: String,
}

pub(super) fn image_id(key: &str) -> u64 {
    let mut h = DefaultHasher::new();
    key.hash(&mut h);
    h.finish()
}

impl App {
    /// Tamaño al que se guardan los iconos.
    pub(super) fn icon_side(&self) -> u32 {
        let scale = self.screens.iter().map(|s| s.scale).fold(1.0, f32::max);
        if scale > 1.3 { 96 } else { 48 }
    }

    pub(super) fn load_index(&mut self) {
        let old = std::mem::replace(&mut self.index, Index::load().unwrap_or_default());
        if self.pins.is_none() {
            self.pins = paths::load(PINS);
        }
        if self.pins.is_none() && !self.index.apps.is_empty() {
            self.pins = Some(self.index.pins.clone());
        }
        // Lo que se ancló por su ruta pasa a ser el programa de la lista al que pertenece.
        for p in self.pins.iter_mut().flatten().filter(|p| p.contains(PATH)) {
            if let Some(i) = self.index.owner("", p) {
                let (old, id) = (p.to_lowercase(), &self.index.apps[i].id);
                *p = id.clone();
                // En la barra no cambia de sitio.
                self.apps.iter_mut().filter(|a| a.key == old).for_each(|a| a.key = id.to_lowercase());
            }
        }
        if self.index.apps.len() != old.apps.len() {
            // Con la lista completa se pueden reconocer mejor las ventanas.
            self.owners.clear();
        }
        self.refresh_apps();
    }

    /// Vuelve a leer los programas instalados si ha cambiado algo.
    pub(super) fn update_index(&mut self) {
        if self.indexing {
            return;
        }
        let (side, main) = (self.icon_side(), id(self.main));
        let done = move |new: bool| {
            let to = Some(win::hwnd(main));
            let _ = unsafe { PostMessageW(to, WM_INDEX, WPARAM(new as usize), LPARAM(0)) };
        };
        match index::refresh(side, !self.index.fits(side), done) {
            Ok(()) => self.indexing = true,
            Err(e) => log::line(&format!("lista de programas: {e}")),
        }
    }

    pub(super) fn index_ready(&mut self, new: bool) {
        self.indexing = false;
        if !new {
            return;
        }
        self.load_index();
        let used: Vec<u64> = self.apps.iter().map(|a| a.image).collect();
        // Los iconos pueden haber cambiado con una actualización.
        self.renderer.keep_images(|i| !used.contains(&i));
        self.load_images();
        self.paint();
        self.fill_home(true);
    }

    /// Interesa a la barra: hay que revisar la lista dentro de un momento.
    pub(super) fn app_window_changed(&mut self, h: isize) {
        if self.settings.apps && (self.owners.contains_key(&h) || win::in_taskbar(win::hwnd(h), false)) {
            self.timer(T_APPS, 60);
        }
    }

    fn owner(&mut self, h: isize) -> Option<&Owner> {
        let w = win::hwnd(h);
        let pid = win::pid(w);
        if self.owners.get(&h).is_none_or(|o| o.pid != pid) {
            let path = win::exe_path(w);
            let aumid = win::app_id(w);
            // Las aplicaciones de la Tienda viven dentro de una ventana ajena, y al
            // principio todavía no se sabe de cuál se trata.
            if aumid.is_empty() && path.to_lowercase().ends_with(r"\applicationframehost.exe") {
                return None;
            }
            let key = match self.index.owner(&aumid, &path) {
                Some(i) => self.index.apps[i].id.clone(),
                None if aumid.is_empty() => path.clone(),
                None => aumid,
            };
            self.owners.insert(h, Owner { pid, key: key.to_lowercase(), path });
        }
        self.owners.get(&h)
    }

    pub(super) fn refresh_apps(&mut self) {
        if !self.settings.apps {
            self.apps.clear();
            return;
        }
        let shown: Vec<isize> =
            win::top_level().into_iter().filter(|w| win::in_taskbar(*w, self.is_away(id(*w)))).map(id).collect();
        self.owners.retain(|h, _| shown.contains(h));
        self.calls.retain(|h, _| shown.contains(h));

        let entry = |index: &Index, key: String| {
            // Lo que no está en la lista se abre por su ruta, si es eso lo que se sabe.
            let (name, launch) = match index.by_id(&key).map(|i| &index.apps[i]) {
                Some(a) => (a.name.clone(), programs::address(&a.id)),
                None if key.contains(PATH) => {
                    let stem = Path::new(&key).file_stem().unwrap_or_default();
                    (stem.to_string_lossy().to_string(), key.clone())
                }
                None => Default::default(),
            };
            Entry { name, launch, image: image_id(&key), windows: vec![], key }
        };
        let mut pinned: Vec<String> = vec![];
        for key in self.pins.iter().flatten().map(|p| p.to_lowercase()) {
            if (self.index.by_id(&key).is_some() || key.contains(PATH)) && !pinned.contains(&key) {
                pinned.push(key);
            }
        }
        // Los demás siguen donde estaban, que puede ser entre los anclados, y los nuevos van al final.
        let old: Vec<String> = self.apps.iter().map(|a| a.key.clone()).collect();
        let keys = rank::merge(&old, pinned.clone(), |a, b| a == b);
        let mut list: Vec<Entry> = keys.into_iter().map(|key| entry(&self.index, key)).collect();
        for h in shown {
            let Some(o) = self.owner(h) else { continue };
            let (key, path) = (o.key.clone(), o.path.clone());
            let at = list.iter().position(|e| e.key == key).unwrap_or_else(|| {
                list.push(entry(&self.index, key));
                list.len() - 1
            });
            let e = &mut list[at];
            e.windows.push(h);
            if e.launch.is_empty() {
                e.launch = path;
            }
            if e.name.is_empty() {
                e.name = win::title(win::hwnd(h));
            }
        }
        list.retain(|e| !e.windows.is_empty() || pinned.contains(&e.key));
        self.apps = list;
        self.check_carry();
        self.load_images();
        self.show_preview();
    }

    /// Icono de un programa: el de la lista de instalados o el de su ventana.
    pub(super) fn picture(&self, a: &Entry) -> Pixels {
        let known = self.index.by_id(&a.key).and_then(|i| self.index.icon(i));
        let window = a.windows.first().copied();
        let path = window.and_then(|h| self.owners.get(&h)).map_or("", |o| o.path.as_str());
        known.unwrap_or_else(|| icons::or_blank(window.unwrap_or(0), path, self.icon_side()))
    }

    fn load_images(&mut self) {
        for a in &self.apps {
            if !self.renderer.has_image(a.image) {
                self.renderer.add_image(a.image, self.picture(a));
            }
        }
        // El icono de lo que se cerró hace falta hasta que termina de irse.
        let (apps, placed) = (&self.apps, &self.placed);
        let used = |i: u64| apps.iter().any(|a| a.image == i) || placed.iter().any(|p| p.live.shows(i));
        self.renderer.keep_images(used);
    }

    pub(super) fn app_infos(&self) -> Vec<AppInfo> {
        let one = |a: &Entry| AppInfo {
            image: a.image,
            windows: a.windows.len(),
            active: a.windows.contains(&self.foreground),
            calls: self.calls_of(a),
        };
        self.apps.iter().map(one).collect()
    }

    /// Veces que han pedido atención sus ventanas sin que se les haga caso.
    pub(super) fn calls_of(&self, a: &Entry) -> u32 {
        a.windows.iter().filter_map(|h| self.calls.get(h)).map(|c| c.1).sum()
    }

    /// Una ventana pide atención, como cuando llega un mensaje. La barra de Windows la hace
    /// parpadear; aquí su icono da unos botes y queda marcado hasta que se va a ella.
    pub(super) fn on_call(&mut self, h: isize) {
        if h == self.foreground || !self.apps.iter().any(|a| a.windows.contains(&h)) {
            return;
        }
        let now = Instant::now();
        let (last, times) = self.calls.entry(h).or_insert((now, 0));
        // Mientras parpadea, Windows lo repite un par de veces por segundo.
        let new = *times == 0 || now - *last > QUIET;
        *last = now;
        if new {
            *times += 1;
            if self.fullscreen.is_none() {
                self.screens.iter().map(|s| s.id).collect::<Vec<_>>().into_iter().for_each(|m| self.reveal(m));
            }
            self.paint();
        }
    }

    /// Clic en un programa, como en la barra de Windows.
    pub(super) fn click_app(&mut self, i: usize) {
        let Some(a) = self.apps.get(i) else { return };
        let Some(first) = a.windows.first().copied() else {
            let target = a.launch.clone();
            return self.report(self.open(How::Normal, &target));
        };
        // Desde la vista general se va a él, aunque sea el que se estaba usando.
        if !a.windows.contains(&self.foreground) || self.overview.is_some() {
            return self.activate(first);
        }
        if a.windows.len() == 1 {
            return self.show_window(first, SW_MINIMIZE);
        }
        // Varias ventanas: se va pasando por todas en un orden que no cambia.
        let mut all = a.windows.clone();
        all.sort();
        let at = all.iter().position(|h| *h == self.foreground).unwrap_or(0);
        self.activate(all[(at + 1) % all.len()]);
    }

    pub(super) fn new_window(&mut self, i: usize) {
        if let Some(a) = self.apps.get(i) {
            let target = a.launch.clone();
            self.report(if a.windows.is_empty() {
                self.open(How::Normal, &target)
            } else {
                self.open_another(&target)
            });
        }
    }

    /// Muestra, esconde o minimiza una ventana, también si es de administrador.
    pub(super) fn show_window(&mut self, h: isize, how: SHOW_WINDOW_CMD) {
        if !helper::show(h, how) {
            self.elevated.insert(h);
            self.ask_helper();
        }
    }

    /// Trae una ventana al frente, esté minimizada o en otro escritorio.
    pub(super) fn activate(&mut self, h: isize) {
        self.leave_overview(Some(h));
        let w = win::hwnd(h);
        if unsafe { IsIconic(w) }.as_bool() {
            self.show_window(h, SW_RESTORE);
        }
        let switched = self.wm.on_focus(h);
        self.focus(Some(h));
        if switched {
            self.arrange(true);
        }
        self.land();
    }

    /// Ancla un programa en la barra o lo quita de ella.
    pub(super) fn toggle_pin(&mut self, key: &str) {
        let mut pins = self.pins.clone().unwrap_or_default();
        let before = pins.len();
        pins.retain(|p| !p.eq_ignore_ascii_case(key));
        if pins.len() == before {
            pins.push(key.into());
        }
        self.pins = Some(pins);
        self.order_pins();
        self.report(paths::save(PINS, self.pins.as_ref().unwrap_or(&vec![])));
        self.refresh_apps();
        self.paint();
    }
}
