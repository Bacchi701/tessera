//! Qué se ve mientras las ventanas cambian de sitio.

use super::menu::Menu;
use super::{App, T_STAGE, T_VERIFY, WM_ANSWER};
use crate::animator::{Batch, Msg, STATS};
use crate::log;
use crate::stage::{Actor, Curtain, Stage};
use crate::surface::Surface;
use crate::win::{self, id};
use std::collections::HashMap;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};
use tessera_core::anim::Easing;
use tessera_core::geom::Rect;
use tessera_core::wm::{Limit, Monitor};
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Con más ventanas a la vista no se aprecia el movimiento de cada una.
const MAX_ACTORS: usize = 32;
/// Lo que se sigue enseñando en su sitio la ventana de un programa que está cargando.
const HOLD: Duration = Duration::from_millis(1500);
/// Lo que tarda en dibujarse con su tamaño nuevo una vez que atiende, en milisegundos.
const REDRAW_MS: u32 = 100;
/// Cuánto se espera la respuesta de un programa, en milisegundos.
const PATIENCE_MS: u32 = 60_000;

/// Lo que se le preguntó a un programa.
pub(super) struct Question {
    since: Instant,
    pub answered: bool,
}

impl App {
    /// Prepara la transición hacia `goals` y devuelve lo que tiene que verse antes de colocar
    /// las ventanas, o `None` si no se puede y hay que moverlas de otra forma. Sin tiempo solo
    /// pone al día la vista general.
    pub(super) fn transition(
        &mut self,
        goals: &[(isize, Rect)],
        show: &[isize],
        hide: &[isize],
        ms: u32,
        easing: Easing,
    ) -> Option<Vec<Curtain>> {
        if self.no_stage {
            return None;
        }
        let goals: HashMap<isize, Rect> = goals.iter().copied().collect();
        let order = win::top_level();
        let view = self.overview_on();
        let mut monitors = self.wm.monitors.clone();
        // La vista general, primero: lo que pase en otra pantalla no puede dejarla a medias.
        monitors.sort_by_key(|m| view != Some(m.id));
        let (mut played, mut curtains) = (false, vec![]);
        for m in monitors.iter().filter(|m| ms > 0 || view == Some(m.id)) {
            let actors = if view == Some(m.id) {
                self.spread_out(m, &order, &goals, show, hide)
            } else {
                self.actors(m, &order, &goals, show, hide)?
            };
            let still = actors.iter().all(|a| a.from == a.to && !a.enters);
            let playing = self.stages.get(&m.id).filter(|s| s.playing());
            match playing {
                Some(s) if s.leads_to(&actors) => {
                    played = true;
                    continue;
                }
                None if still && view != Some(m.id) => continue,
                _ => {}
            }
            let under = self.lift(m.id);
            let stage = match self.stages.entry(m.id) {
                std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                std::collections::hash_map::Entry::Vacant(e) => match Stage::new() {
                    Ok(s) => e.insert(s),
                    Err(err) => {
                        log::line(&format!("sin transiciones completas: {}", err.message()));
                        self.no_stage = true;
                        return None;
                    }
                },
            };
            match stage.play(m.area, &actors, ms as f32 / 1000.0, easing, under) {
                Ok(curtain) => {
                    played = true;
                    curtains.push(curtain);
                    self.returned(m.id);
                }
                Err(e) => {
                    log::line(&format!("transición: {}", e.message()));
                    return None;
                }
            }
        }
        if played {
            STATS.animations.fetch_add(1, Relaxed);
            self.patient = true;
            self.timer(T_STAGE, ms);
        }
        if view.is_some() {
            self.show_through();
        }
        played.then_some(curtains)
    }

    /// Todo lo que se ve en un monitor, de atrás adelante. `None` si algo a la
    /// vista no admite el escenario.
    fn actors(
        &self,
        m: &Monitor,
        order: &[HWND],
        goals: &HashMap<isize, Rect>,
        show: &[isize],
        hide: &[isize],
    ) -> Option<Vec<Actor>> {
        let area = m.area;
        let stage = self.stages.get(&m.id).filter(|s| s.playing());
        // De vuelta de la vista general, y la que se eligió en ella.
        let (back, chosen) = self.coming_back(m.id);
        let here = |r: &Rect| is_here(&area, r);
        let step = self.side(m, hide);

        let mut out = Vec::new();
        for w in order.iter().rev() {
            let h = id(*w);
            if self.is_above(m.id, *w) {
                continue;
            }
            let entering = self.is_entering(m, h, show);
            if !entering && !unsafe { IsWindowVisible(*w).as_bool() && !IsIconic(*w).as_bool() } {
                continue;
            }
            let Some(real) = win::visible_rect(*w).filter(|r| r.w > 1 && r.h > 1) else { continue };
            let seen = stage.and_then(|s| s.seen_at(h));
            let goal = goals.get(&h).copied();
            if entering {
                let to = goal.unwrap_or(real);
                out.push(Actor::new(h, seen.unwrap_or(shift(to, step)), to));
                continue;
            }
            if let Some(to) = goal.filter(here) {
                let enters = self.fresh.contains(&h) && seen.is_none();
                let small = (to.w.min(to.h) as f32 * 0.04) as i32;
                let from = if enters { to.inset(small) } else { seen.unwrap_or(real) };
                out.push(Actor { enters, ..Actor::new(h, from, to) });
                continue;
            }
            let (_, ex) = win::style(*w);
            // Las capas transparentes de otros programas cubren toda la pantalla
            // sin mostrar nada; y las propias del escenario no cuentan.
            if ex.contains(WS_EX_TRANSPARENT) || win::is_cloaked(*w) || win::is_shell(*w) || !overlaps(&real, &area) {
                continue;
            }
            // Una ventana maximizada o a pantalla completa lo tapa todo, salvo que venga de
            // la vista general, donde se veía encogida.
            if unsafe { IsZoomed(*w) }.as_bool() && !hide.contains(&h) && seen.is_none() {
                return None;
            }
            let to = if hide.contains(&h) { shift(real, -step) } else { real };
            // Lo que no salía en la vista vuelve poco a poco.
            out.push(Actor { enters: back && seen.is_none(), ..Actor::new(h, seen.unwrap_or(real), to) });
        }
        if out.len() > MAX_ACTORS && !back {
            return None;
        }
        // Windows tarda un poco en ponerla delante.
        if let Some(i) = chosen.and_then(|h| out.iter().position(|a| a.window == h)) {
            let a = out.remove(i);
            out.push(a);
        }
        Some(out)
    }

    /// Vuelve a su escritorio con este cambio, o ya se le mandó volver y aún no ha salido.
    pub(super) fn is_entering(&self, m: &Monitor, h: isize, show: &[isize]) -> bool {
        let coming = || self.is_turning(h) && !unsafe { IsWindowVisible(win::hwnd(h)) }.as_bool();
        self.wm.workspace_of(h) == Some(m.active) && (show.contains(&h) || coming())
    }

    /// Hacia dónde queda, en píxeles, lo que entra: los escritorios están en fila, y el
    /// siguiente viene por la derecha.
    pub(super) fn side(&self, m: &Monitor, hide: &[isize]) -> i32 {
        let gone = hide.iter().filter(|h| win::visible_rect(win::hwnd(**h)).is_some_and(|r| is_here(&m.area, &r)));
        let previous = gone.filter_map(|h| self.wm.workspace_of(*h)).next();
        if previous.is_none_or(|p| p < m.active) { m.area.w } else { -m.area.w }
    }

    /// Las superficies propias que van por encima de las ventanas en una pantalla, de abajo
    /// arriba.
    fn above(&self, monitor: isize) -> impl Iterator<Item = &Surface> {
        let bars = self.placed.iter().filter(|p| p.over_windows(&self.settings)).map(|p| &p.surface);
        let panels = self.overview.iter().map(|o| &o.surface).chain(self.preview.iter().map(|p| &p.surface));
        let panels =
            panels.chain(self.panel.iter().map(|p| &p.surface)).chain(self.menu.iter().flat_map(Menu::surfaces));
        bars.chain(panels).filter(move |s| s.monitor == monitor && s.visible)
    }

    fn is_above(&self, monitor: isize, h: HWND) -> bool {
        self.above(monitor).any(|s| s.hwnd == h)
    }

    /// Sube lo propio por encima de cualquier ventana de las que están siempre visibles, y
    /// devuelve lo que queda más abajo: el escenario va justo detrás.
    fn lift(&self, monitor: isize) -> Option<HWND> {
        self.above(monitor).for_each(|s| s.stack(HWND_TOPMOST));
        self.above(monitor).next().map(Surface::lowest)
    }

    /// Fin del recorrido: primero se oculta lo que se iba y después se retira el
    /// escenario, para que no se vea un instante.
    pub(super) fn end_transition(&mut self) {
        self.stop_timer(T_STAGE);
        let left = self.stages.values().map(|s| s.remaining().as_millis() as u32).max().unwrap_or(0);
        if left > 0 {
            self.timer(T_STAGE, left);
            return;
        }
        if !self.leaving.is_empty() {
            let hide = std::mem::take(&mut self.leaving);
            if let Some(tx) = &self.animator {
                let _ = tx.send(Msg::Place(Batch { hide, ..Default::default() }));
            }
            self.timer(T_STAGE, 40);
            return;
        }
        // Un programa que todavía está cargando no ha ido a su sitio; mientras tanto se
        // le sigue viendo en él y no donde se abrió, encima de los demás.
        let waits = self.asked.values().filter(|q| !q.answered).map(|q| HOLD.saturating_sub(q.since.elapsed()));
        let wait = waits.max().unwrap_or_default().as_millis() as u32;
        if wait > 0 && self.patient && self.stages.values().any(Stage::playing) {
            self.timer(T_STAGE, wait);
            return;
        }
        // En la vista general se quedan las que están en ella.
        let shown = self.overview.as_ref().filter(|o| !o.closing()).map(|o| (o.surface.monitor, o.shown()));
        for (monitor, stage) in &mut self.stages {
            match &shown {
                Some((m, windows)) if m == monitor => stage.keep(windows),
                _ => stage.clear(),
            }
        }
    }

    /// El usuario pasó a otra cosa: lo que haga tiene que verse, así que no se espera más.
    pub(super) fn hurry(&mut self) {
        if std::mem::take(&mut self.patient) {
            self.timer(T_STAGE, 1);
        }
    }

    /// Pregunta a un programa cuánto admite encoger su ventana. Ocupado, puede tardar en
    /// contestar, así que espera otro hilo. Que conteste indica también que ya atiende.
    pub(super) fn ask(&mut self, h: isize) {
        if self.asked.get(&h).is_some_and(|q| !q.answered) {
            return;
        }
        self.asked.insert(h, Question { since: Instant::now(), answered: false });
        let main = id(self.main);
        let wait = move || {
            let min = win::min_size(win::hwnd(h), PATIENCE_MS).map_or(-1, |(w, h)| (w | h << 16) as isize);
            let _ = unsafe { PostMessageW(Some(win::hwnd(main)), WM_ANSWER, WPARAM(h as usize), LPARAM(min)) };
        };
        if std::thread::Builder::new().stack_size(64 * 1024).spawn(wait).is_err() {
            self.asked.remove(&h);
        }
    }

    /// El programa contestó, o se dejó de esperar por él.
    pub(super) fn answered(&mut self, h: isize, min: Option<(i32, i32)>) {
        let Some(q) = self.asked.get_mut(&h) else { return };
        let Some(min) = min else {
            self.asked.remove(&h);
            return;
        };
        q.answered = true;
        let limit = self.wm.limit(h);
        if !limit.fixed {
            // Lo que se vio que no admite vale más que lo que declara.
            let min = win::without_shadow(win::hwnd(h), min);
            let min = (min.0.max(limit.min.0), min.1.max(limit.min.1));
            let before = self.wm.plan().place;
            if self.wm.set_limit(h, Limit { min, ..limit }) && self.wm.plan().place != before {
                self.arrange(true);
            }
        }
        let left = |t: Instant| t.saturating_duration_since(Instant::now()).as_millis() as u32;
        self.timer(T_VERIFY, left(self.settle).max(60));
        if let Some(s) = self.stages.values().filter(|s| s.playing()).max_by_key(|s| s.remaining()) {
            self.timer(T_STAGE, (s.remaining().as_millis() as u32).max(REDRAW_MS));
        }
    }

    /// Comprueba que cada ventana quedó donde debía. Algunas declaran un tamaño
    /// mínimo y aplican otro; si insisten, se aprende y se reparte de nuevo. Las que no
    /// se han movido porque su programa está ocupado no insisten: se espera por ellas.
    pub(super) fn verify(&mut self) {
        if self.dragging.is_some() || !self.activity.tiling() || self.fullscreen.is_some() {
            return;
        }
        let (mut again, mut learned) = (false, false);
        for (h, want) in self.wm.plan().place {
            let w = win::hwnd(h);
            let away = unsafe { IsZoomed(w).as_bool() || IsIconic(w).as_bool() || !IsWindowVisible(w).as_bool() };
            let Some(have) = win::visible_rect(w).filter(|_| !away) else { continue };
            let off = |a: i32, b: i32| (a - b).abs() > 2;
            if !(off(have.x, want.x) || off(have.y, want.y) || off(have.w, want.w) || off(have.h, want.h)) {
                self.stubborn.remove(&h);
                continue;
            }
            let tries = self.stubborn.entry(h).or_default();
            if *tries >= 4 {
                continue;
            }
            if self.asked.get(&h).is_none_or(|q| !q.answered) {
                self.ask(h);
                continue;
            }
            *tries += 1;
            again = true;
            let limit = self.wm.limit(h);
            let differ = |r: (i32, i32)| off(have.w, r.0) || off(have.h, r.1);
            // Si ni siquiera se ha movido es que aún no le ha llegado el turno.
            let moved = !off(have.x, want.x) && !off(have.y, want.y);
            if limit.fixed && differ(limit.min) && differ((want.w, want.h)) {
                learned |= self.wm.set_limit(h, Limit { min: (have.w, have.h), ..limit });
            } else if *tries >= 2 && moved && (have.w > want.w + 2 || have.h > want.h + 2) {
                let min = |have: i32, want: i32, known: i32| if have > want + 2 { have } else { known };
                let min = (min(have.w, want.w, limit.min.0), min(have.h, want.h, limit.min.1));
                learned |= self.wm.set_limit(h, Limit { min, ..limit });
            }
        }
        if again {
            self.shadows.clear();
            self.arrange(learned);
        }
    }
}

pub(super) fn shift(r: Rect, by: i32) -> Rect {
    Rect::new(r.x + by, r.y, r.w, r.h)
}

/// Una ventana está en la pantalla en la que cae su centro.
pub(super) fn is_here(area: &Rect, r: &Rect) -> bool {
    let (x, y) = r.center();
    area.contains(x, y)
}

fn overlaps(a: &Rect, b: &Rect) -> bool {
    a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
}
