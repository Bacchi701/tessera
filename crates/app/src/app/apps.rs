//! Programas de la barra: cuáles están anclados, cuáles abiertos y qué hace un
//! clic en cada uno.

use super::{App, T_APPS, WM_INDEX};
use crate::index::{self, Index};
use crate::surface::Pixels;
use crate::tray::{self, Entry::Item};
use crate::win::{self, id};
use crate::{helper, icons, log, paths, programs};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use tessera_core::live::AppInfo;
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const PINS: &str = "anclados.json";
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
    path: String,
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
                *p = self.index.apps[i].id.clone();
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
        let shown: Vec<isize> = win::top_level()
            .into_iter()
            .filter(|w| win::in_taskbar(*w, self.hidden.contains(&id(*w))))
            .map(id)
            .collect();
        self.owners.retain(|h, _| shown.contains(h));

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
        let mut list: Vec<Entry> = vec![];
        for p in self.pins.iter().flatten() {
            let key = p.to_lowercase();
            if (self.index.by_id(&key).is_some() || key.contains(PATH)) && !list.iter().any(|e| e.key == key) {
                list.push(entry(&self.index, key));
            }
        }
        let pinned = list.len();
        // Las demás conservan el orden en que aparecieron.
        for old in &self.apps {
            if !list.iter().any(|e| e.key == old.key) {
                list.push(entry(&self.index, old.key.clone()));
            }
        }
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
        let mut i = 0;
        list.retain(|e| {
            i += 1;
            i <= pinned || !e.windows.is_empty()
        });
        self.apps = list;
        self.load_images();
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
                self.renderer.add_image(a.image, &self.picture(a));
            }
        }
        // El icono de lo que se cerró hace falta hasta que termina de irse.
        let (apps, placed) = (&self.apps, &self.placed);
        let used = |i: u64| apps.iter().any(|a| a.image == i) || placed.iter().any(|p| p.live.shows(i));
        self.renderer.keep_images(used);
    }

    pub(super) fn app_infos(&self) -> Vec<AppInfo> {
        self.apps
            .iter()
            .map(|a| AppInfo { image: a.image, windows: a.windows.len(), active: a.windows.contains(&self.foreground) })
            .collect()
    }

    /// Clic en un programa, como en la barra de Windows.
    pub(super) fn click_app(&mut self, i: usize) {
        let Some(a) = self.apps.get(i) else { return };
        let Some(first) = a.windows.first().copied() else {
            let target = a.launch.clone();
            return self.report(programs::open(&target));
        };
        if !a.windows.contains(&self.foreground) {
            return self.activate(first);
        }
        if a.windows.len() == 1 {
            helper::show(first, SW_MINIMIZE);
            return;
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
            self.report(programs::open(&target));
        }
    }

    /// Trae una ventana al frente, esté minimizada o en otro escritorio.
    pub(super) fn activate(&mut self, h: isize) {
        let w = win::hwnd(h);
        if unsafe { IsIconic(w) }.as_bool() {
            helper::show(h, SW_RESTORE);
        }
        let switched = self.wm.on_focus(h);
        self.focus(Some(h));
        if switched {
            self.arrange(true);
        }
    }

    pub(super) fn app_menu(&mut self, i: usize) {
        let Some(a) = self.apps.get(i) else { return };
        let (key, name, open) = (a.key.clone(), a.name.clone(), a.windows.clone());
        let is_pinned = self.pins.iter().flatten().any(|p| p.eq_ignore_ascii_case(&key));
        let pin = if is_pinned { "Desanclar de la barra" } else { "Anclar a la barra" };
        let close = if open.len() > 1 { "Cerrar todas las ventanas" } else { "Cerrar la ventana" };
        let mut entries = vec![Item(1, name.as_str()), Item(2, pin)];
        if !open.is_empty() {
            entries.push(Item(3, close));
        }
        match tray::popup(self.main, &entries, None) {
            1 => self.new_window(i),
            2 => self.toggle_pin(&key),
            3 => {
                for h in open {
                    let _ = unsafe { PostMessageW(Some(win::hwnd(h)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
                }
            }
            _ => {}
        }
    }

    /// Ancla un programa en la barra o lo quita de ella.
    pub(super) fn toggle_pin(&mut self, key: &str) {
        let mut pins = self.pins.clone().unwrap_or_default();
        let before = pins.len();
        pins.retain(|p| !p.eq_ignore_ascii_case(key));
        if pins.len() == before {
            pins.push(key.into());
        }
        self.report(paths::save(PINS, &pins));
        self.pins = Some(pins);
        self.refresh_apps();
        self.paint();
    }
}
