//! Programas de la barra: cuáles están anclados, cuáles abiertos y qué hace un
//! clic en cada uno.

use super::{App, T_APPS, WM_INDEX};
use crate::index::{self, Index};
use crate::win::{self, id};
use crate::{helper, icons, log, paths, programs, tray};
use std::hash::{DefaultHasher, Hash, Hasher};
use tessera_core::ui::AppInfo;
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const PINS: &str = "anclados.json";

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
            let saved = std::fs::read(paths::state_dir().join(PINS)).ok();
            self.pins = saved.and_then(|b| serde_json::from_slice(&b).ok());
        }
        if self.pins.is_none() && !self.index.apps.is_empty() {
            self.pins = Some(self.index.pins.clone());
        }
        if self.index.apps.len() != old.apps.len() {
            // Con la lista completa se pueden reconocer mejor las ventanas.
            self.owners.clear();
        }
        self.refresh_apps();
    }

    pub(super) fn update_index(&mut self) {
        let side = self.icon_side();
        if self.indexing || !self.index.stale(side) {
            return;
        }
        let main = id(self.main);
        let done = move || {
            let _ = unsafe { PostMessageW(Some(win::hwnd(main)), WM_INDEX, WPARAM(0), LPARAM(0)) };
        };
        match index::refresh(side, done) {
            Ok(()) => self.indexing = true,
            Err(e) => log::line(&format!("lista de programas: {e}")),
        }
    }

    pub(super) fn index_ready(&mut self) {
        self.indexing = false;
        self.load_index();
        let used: Vec<u64> = self.apps.iter().map(|a| a.image).collect();
        // Los iconos pueden haber cambiado con una actualización.
        self.renderer.keep_images(|i| !used.contains(&i));
        self.load_images();
        self.paint();
        self.refresh_panel();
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
            let found = self.index.by_id(&aumid).or_else(|| self.index.by_target(&path));
            let key = match found {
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
            let known = index.by_id(&key).map(|i| &index.apps[i]);
            Entry {
                name: known.map_or_else(String::new, |a| a.name.clone()),
                launch: known.map_or_else(String::new, |a| format!(r"shell:AppsFolder\{}", a.id)),
                image: image_id(&key),
                windows: vec![],
                key,
            }
        };
        let mut list: Vec<Entry> = vec![];
        for p in self.pins.iter().flatten() {
            let key = p.to_lowercase();
            if (self.index.by_id(&key).is_some() || key.contains(':')) && !list.iter().any(|e| e.key == key) {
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

    fn load_images(&mut self) {
        let side = self.icon_side();
        for a in &self.apps {
            if self.renderer.has_image(a.image) {
                continue;
            }
            let known = self.index.by_id(&a.key).and_then(|i| self.index.icon(i));
            let path = a.windows.first().and_then(|h| self.owners.get(h)).map_or("", |o| o.path.as_str());
            let made = known.unwrap_or_else(|| icons::or_blank(a.windows.first().copied().unwrap_or(0), path, side));
            self.renderer.add_image(a.image, &made);
        }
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
        let mut items = vec![(1, name.as_str()), (2, pin)];
        if !open.is_empty() {
            items.push((3, close));
        }
        match tray::popup(self.main, &items) {
            1 => self.new_window(i),
            2 => {
                let mut pins = self.pins.clone().unwrap_or_default();
                if is_pinned {
                    pins.retain(|p| !p.eq_ignore_ascii_case(&key));
                } else {
                    pins.push(key);
                }
                let saved = serde_json::to_vec(&pins)
                    .map_err(std::io::Error::from)
                    .and_then(|b| paths::write_atomic(&paths::state_dir().join(PINS), &b));
                self.report(saved.map_err(|e| format!("no se pudo guardar lo anclado: {e}")));
                self.pins = Some(pins);
                self.refresh_apps();
                self.paint();
            }
            3 => {
                for h in open {
                    let _ = unsafe { PostMessageW(Some(win::hwnd(h)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
                }
            }
            _ => {}
        }
    }
}
