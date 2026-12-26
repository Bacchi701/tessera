//! Modelo de escritorios al estilo de i3: nueve escritorios globales que se
//! reparten entre los monitores conectados.

use crate::command::{Command, WORKSPACES};
use crate::geom::{Dir, Rect, neighbor};
use crate::layout::{Layout, MAX_RATIO, MIN_RATIO, Min, arrange};
use serde::Serialize;
use std::collections::HashMap;

pub type WinId = isize;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tuning {
    pub gap_inner: i32,
    pub gap_outer: i32,
    pub layout: Layout,
    pub main_ratio: f32,
    pub tiling: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Workspace {
    pub index: u8,
    pub layout: Layout,
    pub tiled: Vec<WinId>,
    pub floating: Vec<WinId>,
    pub focused: Option<WinId>,
    #[serde(skip)]
    ratios: Vec<f32>,
    #[serde(skip)]
    home: Option<isize>,
}

impl Workspace {
    fn contains(&self, id: WinId) -> bool {
        self.tiled.contains(&id) || self.floating.contains(&id)
    }
    pub fn is_empty(&self) -> bool {
        self.tiled.is_empty() && self.floating.is_empty()
    }
    pub fn all(&self) -> impl Iterator<Item = WinId> + '_ {
        self.tiled.iter().chain(&self.floating).copied()
    }
    fn remove(&mut self, id: WinId) {
        let pos = self.tiled.iter().position(|w| *w == id);
        self.tiled.retain(|w| *w != id);
        self.floating.retain(|w| *w != id);
        if self.focused == Some(id) {
            // El foco pasa a la vecina, no al principio de la lista.
            self.focused = pos
                .and_then(|p| self.tiled.get(p.min(self.tiled.len().saturating_sub(1))).copied())
                .or_else(|| self.floating.last().copied())
                .or_else(|| self.tiled.last().copied());
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Monitor {
    pub id: isize,
    /// Área disponible, ya descontadas la barra y la barra de tareas.
    pub area: Rect,
    pub active: u8,
    /// Factor de escala para los márgenes (1.0 = 96 ppp).
    pub scale: f32,
}

#[derive(Debug, Default, PartialEq)]
pub struct Plan {
    pub place: Vec<(WinId, Rect)>,
    pub show: Vec<WinId>,
    pub hide: Vec<WinId>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outcome {
    /// Hay que recalcular posiciones.
    pub relayout: bool,
    /// Ventana a la que hay que dar el foco.
    pub focus: Option<WinId>,
}

#[derive(Debug, Serialize)]
pub struct Wm {
    #[serde(skip)]
    pub tuning: Tuning,
    pub monitors: Vec<Monitor>,
    pub workspaces: Vec<Workspace>,
    pub focused_monitor: usize,
    #[serde(skip)]
    limits: HashMap<WinId, Limit>,
}

/// Lo que una ventana admite de tamaño.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Limit {
    pub min: Min,
    /// No se puede redimensionar: se centra en su hueco.
    pub fixed: bool,
}

/// Por debajo de esto una ventana no sirve de nada, aunque el programa lo admita.
const USABLE: Min = (200, 120);

impl Wm {
    pub fn new(tuning: Tuning) -> Self {
        let workspaces = (1..=WORKSPACES)
            .map(|index| Workspace {
                index,
                layout: tuning.layout,
                tiled: vec![],
                floating: vec![],
                focused: None,
                ratios: vec![],
                home: None,
            })
            .collect();
        Self { tuning, monitors: vec![], workspaces, focused_monitor: 0, limits: HashMap::new() }
    }

    /// Aplica una configuración nueva sin perder el orden de las ventanas.
    pub fn retune(&mut self, tuning: Tuning) {
        if tuning.layout != self.tuning.layout {
            self.workspaces.iter_mut().for_each(|w| w.layout = tuning.layout);
        }
        self.tuning = tuning;
    }

    pub fn ws(&self, index: u8) -> &Workspace {
        &self.workspaces[(index - 1) as usize]
    }
    fn ws_mut(&mut self, index: u8) -> &mut Workspace {
        &mut self.workspaces[(index - 1) as usize]
    }

    pub fn active(&self) -> u8 {
        self.monitors.get(self.focused_monitor).map_or(1, |m| m.active)
    }
    pub fn focused(&self) -> Option<WinId> {
        self.ws(self.active()).focused
    }
    pub fn workspace_of(&self, id: WinId) -> Option<u8> {
        self.workspaces.iter().find(|w| w.contains(id)).map(|w| w.index)
    }
    pub fn is_managed(&self, id: WinId) -> bool {
        self.workspace_of(id).is_some()
    }
    pub fn is_floating(&self, id: WinId) -> bool {
        self.workspaces.iter().any(|w| w.floating.contains(&id))
    }
    pub fn monitor_showing(&self, ws: u8) -> Option<usize> {
        self.monitors.iter().position(|m| m.active == ws)
    }
    pub fn windows(&self) -> Vec<WinId> {
        self.workspaces.iter().flat_map(Workspace::all).collect()
    }

    /// Actualiza los monitores. Al desconectar uno, sus escritorios quedan
    /// accesibles desde los demás; al volver, recupera los suyos.
    pub fn set_monitors(&mut self, found: &[(isize, Rect, f32)]) {
        let focused_id = self.monitors.get(self.focused_monitor).map(|m| m.id);
        let old = std::mem::take(&mut self.monitors);
        let mut used: Vec<u8> = old.iter().filter(|m| found.iter().any(|f| f.0 == m.id)).map(|m| m.active).collect();
        for &(id, area, scale) in found {
            let active = match old.iter().find(|m| m.id == id) {
                Some(m) => m.active,
                None => {
                    let free = |w: &&Workspace| !used.contains(&w.index);
                    let pick = self
                        .workspaces
                        .iter()
                        .filter(free)
                        .find(|w| w.home == Some(id))
                        .or_else(|| self.workspaces.iter().find(free))
                        .map_or(1, |w| w.index);
                    used.push(pick);
                    pick
                }
            };
            self.ws_mut(active).home = Some(id);
            self.monitors.push(Monitor { id, area, active, scale });
        }
        self.focused_monitor = focused_id.and_then(|id| self.monitors.iter().position(|m| m.id == id)).unwrap_or(0);
    }

    pub fn add(&mut self, id: WinId, monitor: Option<isize>, float: bool, workspace: Option<u8>) {
        if self.is_managed(id) {
            return;
        }
        let target = workspace.filter(|w| (1..=WORKSPACES).contains(w)).unwrap_or_else(|| {
            monitor.and_then(|m| self.monitors.iter().find(|x| x.id == m)).map_or(self.active(), |m| m.active)
        });
        let ws = self.ws_mut(target);
        if float {
            ws.floating.push(id);
        } else {
            let at = ws.focused.and_then(|f| ws.tiled.iter().position(|w| *w == f)).map_or(ws.tiled.len(), |i| i + 1);
            ws.tiled.insert(at, id);
        }
        ws.focused = Some(id);
    }

    pub fn limit(&self, id: WinId) -> Limit {
        self.limits.get(&id).copied().unwrap_or_default()
    }

    /// Anota lo que admite una ventana. Devuelve si cambió algo.
    pub fn set_limit(&mut self, id: WinId, limit: Limit) -> bool {
        self.limits.insert(id, limit) != Some(limit)
    }

    pub fn remove(&mut self, id: WinId) -> bool {
        self.limits.remove(&id);
        match self.workspace_of(id) {
            Some(w) => {
                self.ws_mut(w).remove(id);
                true
            }
            None => false,
        }
    }

    /// El usuario (o Windows) enfocó una ventana. Devuelve `true` si hubo que
    /// cambiar de escritorio para mostrarla.
    pub fn on_focus(&mut self, id: WinId) -> bool {
        let Some(w) = self.workspace_of(id) else { return false };
        self.ws_mut(w).focused = Some(id);
        match self.monitor_showing(w) {
            Some(m) => {
                self.focused_monitor = m;
                false
            }
            None => {
                self.show(w);
                true
            }
        }
    }

    fn show(&mut self, index: u8) {
        if let Some(m) = self.monitor_showing(index) {
            self.focused_monitor = m;
            return;
        }
        let ws = self.ws(index);
        // Un escritorio con ventanas vuelve a su monitor; uno vacío se abre donde
        // está el usuario.
        let home = ws.home.filter(|_| !ws.is_empty()).and_then(|h| self.monitors.iter().position(|m| m.id == h));
        let m = home.unwrap_or(self.focused_monitor);
        let Some(mon) = self.monitors.get_mut(m) else { return };
        mon.active = index;
        let id = mon.id;
        self.focused_monitor = m;
        self.ws_mut(index).home = Some(id);
    }

    /// Lleva una ventana a otro escritorio, sin cambiar el que se ve.
    pub fn send(&mut self, id: WinId, to: u8) {
        let Some(from) = self.workspace_of(id) else { return };
        if from == to {
            return;
        }
        let float = self.is_floating(id);
        self.ws_mut(from).remove(id);
        self.add(id, None, float, Some(to));
    }

    /// Saca una ventana del mosaico o la devuelve a él.
    pub fn float(&mut self, id: WinId, on: bool) {
        if let Some(w) = self.workspace_of(id).filter(|_| self.is_floating(id) != on) {
            self.ws_mut(w).remove(id);
            self.add(id, None, on, Some(w));
        }
    }

    pub fn set_layout(&mut self, ws: u8, layout: Layout) {
        self.ws_mut(ws).layout = layout;
    }

    /// Huecos del reparto, uno por ventana en mosaico.
    fn cells(&self, m: &Monitor) -> Vec<(WinId, Rect)> {
        let ws = self.ws(m.active);
        let px = |v: i32| (v as f32 * m.scale).round() as i32;
        let area = m.area.inset(px(self.tuning.gap_outer));
        let least = |w: &WinId| {
            let l = self.limit(*w);
            if l.fixed { l.min } else { (l.min.0.max(px(USABLE.0)), l.min.1.max(px(USABLE.1))) }
        };
        let mins: Vec<Min> = ws.tiled.iter().map(least).collect();
        let rects = arrange(ws.layout, area, &mins, &ws.ratios, self.tuning.main_ratio, px(self.tuning.gap_inner));
        ws.tiled.iter().copied().zip(rects).collect()
    }

    /// Sitio exacto de cada ventana dentro de su hueco.
    fn tiles(&self, m: &Monitor) -> Vec<(WinId, Rect)> {
        let mut out = self.cells(m);
        for (id, r) in &mut out {
            let l = self.limit(*id);
            if l.fixed {
                let (w, h) = (l.min.0.min(r.w), l.min.1.min(r.h));
                *r = Rect::new(r.x + (r.w - w) / 2, r.y + (r.h - h) / 2, w, h);
            }
        }
        out
    }

    pub fn plan(&self) -> Plan {
        let mut plan = Plan::default();
        if self.monitors.is_empty() {
            return plan;
        }
        for ws in &self.workspaces {
            let list = if self.monitor_showing(ws.index).is_some() { &mut plan.show } else { &mut plan.hide };
            list.extend(ws.all());
        }
        if self.tuning.tiling {
            plan.place = self.monitors.iter().flat_map(|m| self.tiles(m)).collect();
        }
        plan
    }

    /// Posición que le toca a una ventana en mosaico visible.
    pub fn tile_of(&self, id: WinId) -> Option<Rect> {
        self.monitors.iter().flat_map(|m| self.tiles(m)).find(|t| t.0 == id).map(|t| t.1)
    }

    pub fn tile_at(&self, x: i32, y: i32) -> Option<WinId> {
        self.monitors.iter().flat_map(|m| self.tiles(m)).find(|t| t.1.contains(x, y)).map(|t| t.0)
    }

    /// Intercambia dos ventanas en mosaico, aunque estén en monitores distintos.
    pub fn swap(&mut self, a: WinId, b: WinId) {
        for w in self.workspaces.iter_mut().flat_map(|ws| ws.tiled.iter_mut().chain(ws.focused.iter_mut())) {
            if *w == a {
                *w = b;
            } else if *w == b {
                *w = a;
            }
        }
    }

    /// El usuario cambió el tamaño con el ratón: ajusta el corte correspondiente
    /// al borde que movió.
    pub fn resized(&mut self, id: WinId, new: Rect) {
        let Some(m) = self.monitors.iter().find(|m| self.ws(m.active).tiled.contains(&id)).copied() else { return };
        let mut tiles = self.cells(&m);
        let Some(old) = tiles.iter().find(|t| t.0 == id).map(|t| t.1) else { return };
        // Las que comparten hueco cuentan como una.
        tiles.dedup_by_key(|t| t.1);
        let n = tiles.len();
        let Some(i) = tiles.iter().position(|t| t.1 == old).filter(|_| n > 1) else { return };
        let layout = self.ws(m.active).layout;
        let end = tiles.iter().map(|t| (t.1.right(), t.1.bottom())).fold((0, 0), |a, b| (a.0.max(b.0), a.1.max(b.1)));
        let gap = (self.tuning.gap_inner as f32 * m.scale).round() as i32;
        // En dwindle el corte j reparte lo que va desde la ventana j hasta el
        // final del área; es vertical si la siguiente queda a su derecha.
        let vertical = |j: usize| tiles[j + 1].1.x > tiles[j].1.x;
        let mut changes: Vec<(usize, f32)> = vec![];
        let mut set = |j: usize, edge: i32, start: i32, stop: i32| {
            changes.push((j, (edge - start) as f32 / (stop - start - gap).max(1) as f32));
        };
        match layout {
            Layout::Dwindle => {
                if i < n - 1 {
                    if vertical(i) && new.right() != old.right() {
                        set(i, new.right(), old.x, end.0);
                    } else if !vertical(i) && new.bottom() != old.bottom() {
                        set(i, new.bottom(), old.y, end.1);
                    }
                }
                if new.x != old.x
                    && let Some(j) = (0..i).rev().find(|j| vertical(*j))
                {
                    set(j, new.x - gap, tiles[j].1.x, end.0);
                }
                if new.y != old.y
                    && let Some(j) = (0..i).rev().find(|j| !vertical(*j))
                {
                    set(j, new.y - gap, tiles[j].1.y, end.1);
                }
            }
            Layout::Master if i == 0 && new.right() != old.right() => set(0, new.right(), old.x, end.0),
            Layout::Master if i > 0 && new.x != old.x => set(0, new.x - gap, tiles[0].1.x, end.0),
            _ => {}
        }
        let main = self.tuning.main_ratio;
        let ws = self.ws_mut(m.active);
        for (j, r) in changes {
            while ws.ratios.len() <= j {
                ws.ratios.push(if ws.ratios.is_empty() { main } else { 0.5 });
            }
            ws.ratios[j] = r.clamp(MIN_RATIO, MAX_RATIO);
        }
    }

    fn directional(&self, dir: Dir) -> Option<WinId> {
        let cur = self.focused()?;
        let all: Vec<_> = self.monitors.iter().flat_map(|m| self.tiles(m)).collect();
        let from = all.iter().find(|(w, _)| *w == cur)?.1;
        let others: Vec<_> = all.iter().filter(|(w, _)| *w != cur).copied().collect();
        let rects: Vec<Rect> = others.iter().map(|o| o.1).collect();
        neighbor(from, dir, &rects).map(|i| others[i].0)
    }

    fn step_monitor(&self, by: i32) -> Option<usize> {
        let n = self.monitors.len() as i32;
        (n > 1).then(|| (self.focused_monitor as i32 + by).rem_euclid(n) as usize)
    }

    /// Ejecuta un comando de gestión. Los demás comandos no cambian el modelo.
    pub fn run(&mut self, cmd: &Command) -> Outcome {
        let cur = self.focused();
        let active = self.active();
        let relayout = Outcome { relayout: true, focus: None };
        match *cmd {
            Command::Focus(dir) => {
                let ws = self.ws(active);
                if ws.layout == Layout::Monocle && ws.tiled.len() > 1 {
                    return self.run(&Command::FocusStep(if matches!(dir, Dir::Left | Dir::Up) { -1 } else { 1 }));
                }
                match self.directional(dir) {
                    Some(id) => {
                        self.on_focus(id);
                        Outcome { relayout: false, focus: Some(id) }
                    }
                    None => Outcome::default(),
                }
            }
            Command::FocusStep(by) => {
                let list: Vec<_> = self.ws(active).all().collect();
                if list.is_empty() {
                    return Outcome::default();
                }
                let i = cur.and_then(|c| list.iter().position(|w| *w == c)).unwrap_or(0) as i32;
                let id = list[(i + by).rem_euclid(list.len() as i32) as usize];
                self.ws_mut(active).focused = Some(id);
                Outcome { relayout: false, focus: Some(id) }
            }
            Command::FocusMonitor(by) => match self.step_monitor(by) {
                Some(m) => {
                    self.focused_monitor = m;
                    Outcome { relayout: false, focus: self.focused() }
                }
                None => Outcome::default(),
            },
            Command::Move(dir) => {
                let (Some(cur), Some(other)) = (cur, self.directional(dir)) else { return Outcome::default() };
                let target = self.workspace_of(other).unwrap_or(active);
                if target == active {
                    let t = &mut self.ws_mut(active).tiled;
                    if let (Some(a), Some(b)) = (t.iter().position(|w| *w == cur), t.iter().position(|w| *w == other)) {
                        t.swap(a, b);
                    }
                } else {
                    self.send(cur, target);
                    self.on_focus(cur);
                }
                Outcome { relayout: true, focus: Some(cur) }
            }
            Command::Workspace(n) => {
                if n == active {
                    return Outcome { relayout: false, focus: cur };
                }
                self.show(n);
                Outcome { relayout: true, focus: self.focused() }
            }
            Command::Send(n) => {
                let Some(cur) = cur else { return Outcome::default() };
                self.send(cur, n);
                Outcome { relayout: true, focus: self.focused() }
            }
            Command::SendMonitor(by) => {
                let (Some(cur), Some(m)) = (cur, self.step_monitor(by)) else { return Outcome::default() };
                self.send(cur, self.monitors[m].active);
                self.on_focus(cur);
                Outcome { relayout: true, focus: Some(cur) }
            }
            Command::SetLayout(l) => {
                self.ws_mut(active).layout = l;
                relayout
            }
            Command::NextLayout => {
                let ws = self.ws_mut(active);
                ws.layout = ws.layout.next();
                relayout
            }
            Command::ToggleMonocle => {
                let normal = if self.tuning.layout == Layout::Monocle { Layout::Dwindle } else { self.tuning.layout };
                let ws = self.ws_mut(active);
                ws.layout = if ws.layout == Layout::Monocle { normal } else { Layout::Monocle };
                relayout
            }
            Command::ToggleFloat => {
                let Some(cur) = cur else { return Outcome::default() };
                self.float(cur, !self.is_floating(cur));
                relayout
            }
            Command::Resize(delta) => {
                let main = self.tuning.main_ratio;
                let ws = self.ws_mut(active);
                let Some(i) = cur.and_then(|c| ws.tiled.iter().position(|w| *w == c)) else {
                    return Outcome::default();
                };
                let n = ws.tiled.len();
                if n < 2 {
                    return Outcome::default();
                }
                let (cut, first) = match ws.layout {
                    // La última ventana comparte corte con la anterior y crece
                    // al reducirla.
                    Layout::Dwindle => (i.min(n - 2), i < n - 1),
                    Layout::Master => (0, i == 0),
                    _ => return Outcome::default(),
                };
                while ws.ratios.len() <= cut {
                    ws.ratios.push(if ws.ratios.is_empty() { main } else { 0.5 });
                }
                let d = if first { delta } else { -delta };
                ws.ratios[cut] = (ws.ratios[cut] + d).clamp(MIN_RATIO, MAX_RATIO);
                relayout
            }
            Command::Balance => {
                self.ws_mut(active).ratios.clear();
                relayout
            }
            Command::SwapMain => {
                let ws = self.ws_mut(active);
                let Some(i) = cur.and_then(|c| ws.tiled.iter().position(|w| *w == c)) else {
                    return Outcome::default();
                };
                ws.tiled.swap(0, i);
                relayout
            }
            Command::Retile => relayout,
            _ => Outcome::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wm(monitors: usize) -> Wm {
        let mut wm =
            Wm::new(Tuning { gap_inner: 8, gap_outer: 8, layout: Layout::Dwindle, main_ratio: 0.5, tiling: true });
        let ms: Vec<_> =
            (0..monitors).map(|i| (i as isize + 100, Rect::new(i as i32 * 1920, 0, 1920, 1080), 1.0)).collect();
        wm.set_monitors(&ms);
        wm
    }

    #[test]
    fn foco_y_movimiento() {
        let mut w = wm(1);
        for id in 1..=3 {
            w.add(id, None, false, None);
        }
        assert_eq!(w.focused(), Some(3));
        assert_eq!(w.run(&Command::Focus(Dir::Left)).focus, Some(1));
        assert_eq!(w.run(&Command::Focus(Dir::Left)).focus, None);
        w.run(&Command::Move(Dir::Right));
        assert_eq!(w.focused(), Some(1));
        assert_ne!(w.ws(1).tiled[0], 1);
    }

    #[test]
    fn cambiar_de_escritorio_oculta_y_muestra() {
        let mut w = wm(1);
        w.add(1, None, false, None);
        w.add(2, None, true, None);
        w.run(&Command::Workspace(4));
        let p = w.plan();
        assert_eq!((p.show.len(), p.hide), (0, vec![1, 2]));
        assert!(w.on_focus(1), "enfocar una ventana oculta trae su escritorio");
        assert_eq!(w.active(), 1);
        assert_eq!(w.plan().show, vec![1, 2]);
        let same = w.run(&Command::Workspace(1));
        assert_eq!(same, Outcome { relayout: false, focus: Some(1) }, "ir a donde ya se está no quita el teclado");
    }

    #[test]
    fn tambien_se_ordena_una_ventana_que_no_es_la_activa() {
        let mut w = wm(1);
        for id in 1..=3 {
            w.add(id, None, false, None);
        }
        w.send(1, 5);
        assert_eq!((w.workspace_of(1), w.focused(), w.active()), (Some(5), Some(3), 1));
        w.float(2, true);
        assert!(w.is_floating(2) && w.ws(1).tiled == [3]);
        w.float(2, true);
        w.float(2, false);
        assert!(!w.is_floating(2) && w.ws(1).tiled.len() == 2);
        w.set_layout(5, Layout::Grid);
        assert_eq!((w.ws(5).layout, w.ws(1).layout), (Layout::Grid, Layout::Dwindle));
    }

    #[test]
    fn desconectar_un_monitor_no_pierde_ventanas() {
        let mut w = wm(2);
        w.add(7, Some(101), false, None);
        let lost = w.workspace_of(7).unwrap();
        w.set_monitors(&[(100, Rect::new(0, 0, 1920, 1080), 1.0)]);
        assert_eq!(w.plan().hide, vec![7]);
        w.run(&Command::Workspace(lost));
        assert_eq!(w.plan().show, vec![7]);
    }

    #[test]
    fn mover_entre_monitores() {
        let mut w = wm(2);
        w.add(1, Some(100), false, None);
        w.add(2, Some(101), false, None);
        w.on_focus(1);
        w.run(&Command::SendMonitor(1));
        assert_eq!(w.focused_monitor, 1);
        assert_eq!(w.ws(2).tiled.len(), 2);
    }

    #[test]
    fn redimensionar_la_ultima_ventana_la_hace_crecer() {
        let mut w = wm(1);
        w.add(1, None, false, None);
        w.add(2, None, false, None);
        let before = w.plan().place[1].1.w;
        w.run(&Command::Resize(0.1));
        assert!(w.plan().place[1].1.w > before);
        w.run(&Command::Balance);
        assert_eq!(w.plan().place[1].1.w, before);
    }

    #[test]
    fn arrastrar_un_borde_deja_la_ventana_como_se_solto() {
        for layout in [Layout::Dwindle, Layout::Master] {
            let mut w = wm(1);
            for id in 1..=3 {
                w.add(id, None, false, None);
            }
            w.run(&Command::SetLayout(layout));
            let mut r = w.tile_of(1).unwrap();
            r.w += 200;
            w.resized(1, r);
            assert!((w.tile_of(1).unwrap().w - r.w).abs() <= 1, "{layout:?}");
            let mut r = w.tile_of(3).unwrap();
            r.x -= 90;
            r.w += 90;
            w.resized(3, r);
            assert!((w.tile_of(3).unwrap().x - r.x).abs() <= 1, "{layout:?}");
        }
        let mut w = wm(1);
        for id in 1..=3 {
            w.add(id, None, false, None);
        }
        let mut r = w.tile_of(2).unwrap();
        r.h += 60;
        w.resized(2, r);
        assert!((w.tile_of(2).unwrap().h - r.h).abs() <= 1);
    }

    #[test]
    fn respeta_el_tamano_minimo_y_centra_las_fijas() {
        let mut w = wm(1);
        w.add(1, None, false, None);
        w.add(2, None, false, None);
        assert!(w.set_limit(2, Limit { min: (1010, 600), fixed: false }));
        assert!(!w.set_limit(2, Limit { min: (1010, 600), fixed: false }));
        assert_eq!(w.tile_of(2).unwrap().w, 1010);
        w.set_limit(2, Limit { min: (400, 300), fixed: true });
        let (cell, tile) = (w.cells(&w.monitors[0])[1].1, w.tile_of(2).unwrap());
        assert_eq!((tile.w, tile.h, tile.center()), (400, 300, cell.center()));
        w.run(&Command::Send(3));
        assert!(w.limit(2).fixed, "cambiar de escritorio no lo olvida");
        w.remove(2);
        assert_eq!(w.limit(2), Limit::default());
    }

    #[test]
    fn una_ventana_fija_no_deja_a_la_vecina_en_una_tira() {
        let mut w =
            Wm::new(Tuning { gap_inner: 8, gap_outer: 8, layout: Layout::Dwindle, main_ratio: 0.5, tiling: true });
        w.set_monitors(&[(1, Rect::new(0, 0, 1024, 712), 1.0)]);
        (1..=4).for_each(|id| w.add(id, None, false, None));
        w.set_limit(4, Limit { min: (477, 430), fixed: true });
        for (id, r) in w.plan().place {
            assert!(r.w >= USABLE.0 && r.h >= USABLE.1, "{id}: {r:?}");
        }
    }

    #[test]
    fn soltar_sobre_otra_ventana_las_intercambia() {
        let mut w = wm(2);
        w.add(1, Some(100), false, None);
        w.add(2, Some(101), false, None);
        assert_eq!(w.tile_at(2500, 500), Some(2));
        w.swap(1, 2);
        assert_eq!((w.workspace_of(1), w.workspace_of(2)), (Some(2), Some(1)));
        assert_eq!(w.ws(1).focused, Some(2));
    }

    /// Secuencias aleatorias: cada ventana está siempre en un solo sitio y el
    /// foco apunta a algo que existe.
    #[test]
    fn invariantes_con_ordenes_aleatorias() {
        let mut seed = 0x9E37_79B9u32;
        let mut rnd = |n: u32| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed % n
        };
        let mut w = wm(3);
        let mut alive: Vec<WinId> = vec![];
        for step in 0..20_000 {
            let dir = [Dir::Left, Dir::Right, Dir::Up, Dir::Down][rnd(4) as usize];
            match rnd(16) {
                0 | 1 if alive.len() < 25 => {
                    let id = step as isize + 1;
                    w.add(id, Some(100 + rnd(4) as isize), rnd(4) == 0, (rnd(5) == 0).then(|| rnd(12) as u8));
                    alive.push(id);
                }
                2 if !alive.is_empty() => {
                    let id = alive.swap_remove(rnd(alive.len() as u32) as usize);
                    assert!(w.remove(id));
                }
                3 => {
                    let n = rnd(4) as i32;
                    let ms: Vec<_> =
                        (0..n).map(|i| (100 + i as isize, Rect::new(i * 800, 0, 800, 600), 1.25)).collect();
                    w.set_monitors(&ms);
                }
                4 => drop(w.run(&Command::Focus(dir))),
                5 => drop(w.run(&Command::Move(dir))),
                6 => drop(w.run(&Command::Workspace(1 + rnd(9) as u8))),
                7 => drop(w.run(&Command::Send(1 + rnd(9) as u8))),
                8 => drop(w.run(&Command::NextLayout)),
                9 => drop(w.run(&Command::ToggleFloat)),
                10 => drop(w.run(&Command::Resize(0.2))),
                11 => drop(w.run(&Command::SendMonitor(1))),
                12 => drop(w.run(&Command::FocusStep(-1))),
                13 => drop(w.run(&Command::SwapMain)),
                14 if !alive.is_empty() => drop(w.on_focus(alive[rnd(alive.len() as u32) as usize])),
                _ => drop(w.run(&Command::ToggleMonocle)),
            }
            let mut have = w.windows();
            have.sort();
            let mut want = alive.clone();
            want.sort();
            assert_eq!(have, want);
            for ws in &w.workspaces {
                assert!(ws.focused.is_none_or(|f| ws.contains(f)));
                assert_eq!(ws.focused.is_none(), ws.is_empty());
            }
            let p = w.plan();
            if !w.monitors.is_empty() {
                assert_eq!(p.show.len() + p.hide.len(), alive.len());
                let mut shown: Vec<_> = w.monitors.iter().map(|m| m.active).collect();
                shown.sort();
                shown.dedup();
                assert_eq!(shown.len(), w.monitors.len(), "dos monitores con el mismo escritorio");
            }
        }
    }
}
