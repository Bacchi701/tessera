//! Lo que se ve en una barra mientras cambia: programas que aparecen y se van,
//! y la marca del escritorio deslizándose. El modelo cambia de golpe; esto lo
//! sigue a la velocidad de la vista.

use crate::anim::{Track, steps};
use crate::rank::merge;
use crate::ui::{AppCell, Data, WsCell};

/// Un programa de la barra según el modelo.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AppInfo {
    /// También lo identifica: hay una imagen por programa.
    pub image: u64,
    pub windows: usize,
    pub active: bool,
    /// Veces que ha pedido atención desde que se le hizo caso.
    pub calls: u32,
}

/// Botes que da un icono al pedir atención: altura, en puntos, y duración, en segundos.
/// Cada uno dura lo que le toca por su altura, como algo que cae de verdad.
const HOPS: [(f32, f32); 3] = [(7.0, 0.36), (4.0, 0.27), (1.5, 0.17)];

/// Altura a la que va el icono `t` segundos después de pedir atención, en medios puntos.
/// Nada si ya se posó.
fn hop(mut t: f32) -> Option<f32> {
    for (height, long) in HOPS {
        if t < long {
            let x = (t / long).max(0.0);
            return Some((8.0 * height * x * (1.0 - x)).round() / 2.0);
        }
        t -= long;
    }
    None
}

/// Un escritorio según el modelo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WsInfo {
    pub index: u8,
    pub active: bool,
}

#[derive(Clone, Copy)]
struct AppTrack {
    image: u64,
    index: Option<usize>,
    shown: Track,
    open: Track,
    active: Track,
    call: Track,
    calls: u32,
    /// Cuándo empezó a dar botes.
    hop: Option<f64>,
    /// Lo que le falta para llegar a su casilla, en casillas.
    slide: Track,
    /// Se lleva con el ratón, o se acaba de soltar.
    held: Track,
    /// Por qué casilla iba la última vez que se dibujó.
    place: f32,
}

impl AppTrack {
    fn moves(&self, now: f64) -> bool {
        [self.shown, self.open, self.active, self.call, self.slide, self.held].iter().any(|t| t.moves(now))
            || self.hop.is_some_and(|since| hop((now - since) as f32).is_some())
    }
}

#[derive(Clone, Copy)]
struct WsTrack {
    index: u8,
    leaving: bool,
    shown: Track,
}

#[derive(Default)]
pub struct Live {
    apps: Vec<AppTrack>,
    spaces: Vec<WsTrack>,
    at: Option<Track>,
    dot: Track,
    /// El que se lleva con el ratón y por qué casilla va.
    carried: Option<(u64, f32)>,
    /// La primera vez se dibuja todo en su sitio, sin animar nada.
    started: bool,
    busy: bool,
}

/// 1 si se cumple.
fn on(yes: bool) -> f32 {
    f32::from(u8::from(yes))
}

/// En qué casilla empieza el hueco de cada uno. Las de los que aparecen o se van no están enteras.
fn slots(apps: &[AppTrack], now: f64) -> impl Iterator<Item = f32> {
    apps.iter().scan(0.0, move |next, a| {
        let at = *next;
        *next += a.shown.at(now).clamp(0.0, 1.0);
        Some(at)
    })
}

impl Live {
    /// Toma nota de cómo está todo ahora. Con cero segundos cambia de golpe.
    pub fn follow(&mut self, apps: &[AppInfo], spaces: &[WsInfo], now: f64, seconds: f32) {
        let seconds = if std::mem::replace(&mut self.started, true) { seconds } else { 0.0 };
        // Encender y apagar la marca es más breve que hacer sitio.
        let quick = seconds * 0.7;

        let fresh = apps.iter().enumerate().map(|(i, a)| {
            let known = self.apps.iter().find(|o| o.image == a.image).copied();
            let new = AppTrack {
                image: a.image,
                index: None,
                shown: Track::new(0.0),
                open: Track::new(0.0),
                active: Track::new(0.0),
                call: Track::new(0.0),
                calls: 0,
                hop: None,
                slide: Track::new(0.0),
                held: Track::new(0.0),
                place: 0.0,
            };
            let mut t = known.unwrap_or(new);
            t.index = Some(i);
            t.shown.go(1.0, now, seconds);
            t.open.go(on(a.windows > 0), now, quick);
            t.active.go(on(a.active && a.windows > 0), now, quick);
            t.call.go(on(a.calls > 0), now, quick);
            if a.calls > t.calls && seconds > 0.0 {
                t.hop = Some(now);
            }
            t.calls = a.calls;
            t
        });
        let mut list = merge(&self.apps, fresh.collect(), |a, b| a.image == b.image);
        for t in list.iter_mut().filter(|t| !apps.iter().any(|a| a.image == t.image)) {
            t.index = None;
            t.shown.go(0.0, now, seconds);
            t.open.go(0.0, now, quick);
        }
        // Quien ha cambiado de casilla sale de donde estaba.
        let old: Vec<(u64, f32)> = self.apps.iter().map(|a| a.image).zip(slots(&self.apps, now)).collect();
        let new: Vec<f32> = slots(&list, now).collect();
        for (t, new) in list.iter_mut().zip(new) {
            let before = old.iter().find(|o| o.0 == t.image).map_or(new, |o| o.1);
            if (before - new).abs() > 1e-3 {
                t.slide.jump(before - new, now, seconds);
            }
        }
        self.apps = list;
        if self.carried.is_some_and(|(image, _)| !apps.iter().any(|a| a.image == image)) {
            self.release(now, seconds);
        }

        let fresh = spaces.iter().map(|s| {
            let known = self.spaces.iter().find(|o| o.index == s.index).copied();
            let mut t = known.unwrap_or(WsTrack { index: s.index, leaving: false, shown: Track::new(0.0) });
            t.leaving = false;
            t.shown.go(1.0, now, seconds);
            t
        });
        let mut list = merge(&self.spaces, fresh.collect(), |a, b| a.index == b.index);
        for s in list.iter_mut().filter(|s| !spaces.iter().any(|n| n.index == s.index)) {
            s.leaving = true;
            s.shown.go(0.0, now, seconds);
        }
        list.sort_by_key(|s| s.index);
        self.spaces = list;

        let active = spaces.iter().find(|s| s.active).map(|s| s.index as f32);
        match (&mut self.at, active) {
            (Some(t), Some(to)) => t.go(to, now, seconds),
            (at, to) => *at = to.map(Track::new),
        }
        self.busy = self.moves(now);
    }

    /// Hay avisos sin ver, o ya no.
    pub fn dot(&mut self, any: bool, now: f64, seconds: f32) {
        self.dot.go(on(any), now, seconds);
        self.busy = self.moves(now);
    }

    /// Un programa sigue a la vista, aunque se esté yendo.
    pub fn shows(&self, image: u64) -> bool {
        self.apps.iter().any(|a| a.image == image)
    }

    /// Se lleva un programa con el ratón, y va por esa casilla.
    pub fn carry(&mut self, image: u64, at: f32, now: f64, seconds: f32) {
        self.carried = Some((image, at));
        self.apps.iter_mut().filter(|a| a.image == image).for_each(|a| a.held.go(1.0, now, seconds));
        self.busy = true;
    }

    /// Se suelta el que se llevaba, y va a su casilla.
    pub fn release(&mut self, now: f64, seconds: f32) {
        let Some((image, at)) = self.carried.take() else { return };
        let slots: Vec<f32> = slots(&self.apps, now).collect();
        if let Some((a, slot)) = self.apps.iter_mut().zip(slots).find(|(a, _)| a.image == image) {
            a.slide = Track::new(0.0);
            a.slide.jump(at - slot, now, seconds);
            a.held.go(0.0, now, seconds);
        }
        self.busy = true;
    }

    /// Por qué casilla iba un programa la última vez que se dibujó.
    pub fn place(&self, image: u64) -> Option<f32> {
        self.apps.iter().find(|a| a.image == image).map(|a| a.place)
    }

    /// Queda algún cuadro por dibujar.
    pub fn busy(&self) -> bool {
        self.busy
    }

    fn moves(&self, now: f64) -> bool {
        self.apps.iter().any(|a| a.moves(now))
            || self.spaces.iter().any(|s| s.shown.moves(now))
            || self.at.is_some_and(|t| t.moves(now))
            || self.dot.moves(now)
    }

    /// Deja en `d` lo que se ve en este instante y olvida lo que ya se fue.
    pub fn frame(&mut self, now: f64, d: &mut Data) {
        let seen = |t: &Track| t.at(now).clamp(0.0, 1.0);
        self.apps.retain(|a| a.index.is_some() || a.shown.moves(now));
        self.spaces.retain(|s| !s.leaving || s.shown.moves(now));
        d.apps.clear();
        let slots: Vec<f32> = slots(&self.apps, now).collect();
        d.apps.extend(self.apps.iter_mut().zip(slots).map(|(a, slot)| {
            let carried = self.carried.filter(|c| c.0 == a.image).map(|c| c.1 - slot);
            let slide = carried.unwrap_or_else(|| a.slide.at(now));
            a.place = slot + slide;
            AppCell {
                image: a.image,
                index: a.index,
                shown: seen(&a.shown),
                open: steps(a.open.at(now)),
                active: steps(a.active.at(now)),
                call: steps(a.call.at(now)),
                lift: a.hop.and_then(|since| hop((now - since) as f32)).unwrap_or(0.0),
                slide,
                held: steps(a.held.at(now)),
            }
        }));
        d.workspaces.clear();
        d.workspaces.extend(self.spaces.iter().map(|s| WsCell {
            index: s.index,
            shown: seen(&s.shown),
            leaving: s.leaving,
        }));
        d.at = self.at.map(|t| t.at(now));
        d.dot = seen(&self.dot);
        self.busy = self.moves(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(image: u64, windows: usize) -> AppInfo {
        AppInfo { image, windows, ..Default::default() }
    }
    fn spaces(all: &[u8], active: u8) -> Vec<WsInfo> {
        all.iter().map(|i| WsInfo { index: *i, active: *i == active }).collect()
    }
    fn look(l: &mut Live, now: f64) -> Data {
        let mut d = Data::default();
        l.frame(now, &mut d);
        d
    }

    #[test]
    fn al_empezar_esta_todo_en_su_sitio() {
        let mut l = Live::default();
        l.follow(&[app(1, 1), app(2, 0)], &spaces(&[1, 2], 2), 5.0, 0.2);
        assert!(!l.moves(5.0));
        let d = look(&mut l, 5.0);
        assert!(d.apps.iter().all(|a| a.shown == 1.0) && d.at == Some(2.0));
        assert_eq!((d.apps[0].open, d.apps[1].open), (1.0, 0.0));
    }

    #[test]
    fn un_programa_aparece_y_se_va() {
        let mut l = Live::default();
        let ws = spaces(&[1], 1);
        l.follow(&[app(1, 1), app(3, 1)], &ws, 0.0, 0.2);
        // Se abre uno en medio.
        l.follow(&[app(1, 1), app(2, 1), app(3, 1)], &ws, 1.0, 0.2);
        let d = look(&mut l, 1.05);
        assert_eq!(d.apps.iter().map(|a| a.image).collect::<Vec<_>>(), [1, 2, 3]);
        assert!(d.apps[1].shown > 0.0 && d.apps[1].shown < 1.0 && l.moves(1.05));
        assert_eq!(look(&mut l, 1.3).apps[1].shown, 1.0);
        assert!(!l.moves(1.3), "en reposo no pide más cuadros");
        // Se cierra: sigue en su hueco, sin poder pulsarse, hasta que acaba.
        l.follow(&[app(1, 1), app(3, 1)], &ws, 2.0, 0.2);
        let d = look(&mut l, 2.05);
        assert_eq!(
            d.apps.iter().map(|a| (a.image, a.index)).collect::<Vec<_>>(),
            [(1, Some(0)), (2, None), (3, Some(1))]
        );
        assert!(d.apps[1].shown < 1.0 && d.apps[1].shown > 0.0);
        assert_eq!(look(&mut l, 2.3).apps.len(), 2);
        assert!(!l.moves(2.3));
        // Vuelve a abrirse a medio irse: sigue desde donde estaba.
        l.follow(&[app(1, 1)], &ws, 3.0, 0.2);
        let half = look(&mut l, 3.04).apps[1].shown;
        l.follow(&[app(1, 1), app(3, 1)], &ws, 3.04, 0.2);
        let again = look(&mut l, 3.04).apps[1];
        assert!((again.shown - half).abs() < 1e-5 && again.index == Some(1));
    }

    #[test]
    fn un_programa_que_pide_atencion_da_unos_botes_y_queda_marcado() {
        let mut l = Live::default();
        let call = |calls| [app(1, 1), AppInfo { calls, ..app(2, 1) }];
        l.follow(&call(0), &[], 0.0, 0.2);
        l.follow(&call(1), &[], 1.0, 0.2);
        let heights: Vec<f32> = (0..85).map(|i| look(&mut l, 1.0 + i as f64 / 100.0).apps[1].lift).collect();
        assert_eq!(heights.iter().copied().fold(0.0, f32::max), 7.0);
        let lands = |w: &&[f32]| w[0] > 0.0 && w[1] == 0.0;
        assert_eq!(heights.windows(2).filter(lands).count(), 3, "{heights:?}");
        let d = look(&mut l, 1.9);
        assert_eq!((d.apps[1].lift, d.apps[1].call, d.apps[0].call), (0.0, 1.0, 0.0));
        assert!(!l.moves(1.9), "marcado y quieto");
        // Otro aviso, más botes; al hacerle caso se apaga sin ninguno.
        l.follow(&call(2), &[], 3.0, 0.2);
        assert!(look(&mut l, 3.18).apps[1].lift > 0.0);
        l.follow(&call(0), &[], 5.0, 0.2);
        let d = look(&mut l, 5.05);
        assert!(d.apps[1].lift == 0.0 && d.apps[1].call < 1.0);
        assert_eq!(look(&mut l, 5.3).apps[1].call, 0.0);
        // Sin animaciones solo queda la marca.
        l.follow(&call(1), &[], 6.0, 0.0);
        assert!(!l.moves(6.0));
        assert_eq!(look(&mut l, 6.1).apps[1].call, 1.0);
    }

    /// Dónde se ve cada uno, en casillas desde la primera.
    fn places(d: &Data) -> Vec<(u64, f32)> {
        let mut before = 0.0;
        let one = |a: &AppCell| {
            let at = before + a.slide;
            before += a.shown;
            (a.image, (at * 1000.0).round() / 1000.0)
        };
        d.apps.iter().map(one).collect()
    }

    #[test]
    fn al_cambiar_de_orden_cada_uno_se_desliza_a_su_sitio() {
        let mut l = Live::default();
        let order = |all: &[u64]| all.iter().map(|i| app(*i, 1)).collect::<Vec<_>>();
        l.follow(&order(&[1, 2, 3]), &[], 0.0, 0.2);
        l.follow(&order(&[3, 1, 2]), &[], 1.0, 0.2);
        assert_eq!(places(&look(&mut l, 1.0)), [(3, 2.0), (1, 0.0), (2, 1.0)], "salen de donde estaban");
        assert!(l.busy());
        let half = look(&mut l, 1.05);
        assert!(half.apps[0].slide > 0.0 && half.apps[0].slide < 2.0 && half.apps[1].slide < 0.0, "{:?}", half.apps);
        // Si cambian de idea a medio camino, siguen desde donde van.
        l.follow(&order(&[1, 2, 3]), &[], 1.05, 0.2);
        let mut again = places(&look(&mut l, 1.05));
        again.sort_by_key(|a| (a.0 + 1) % 4);
        assert_eq!(again, places(&half));
        assert_eq!(places(&look(&mut l, 1.3)), [(1, 0.0), (2, 1.0), (3, 2.0)]);
        assert!(!l.busy(), "en reposo no pide más cuadros");
        // Sin animaciones, de golpe.
        l.follow(&order(&[2, 1, 3]), &[], 2.0, 0.0);
        assert_eq!(places(&look(&mut l, 2.0)), [(2, 0.0), (1, 1.0), (3, 2.0)]);
        assert!(!l.busy());
    }

    #[test]
    fn que_entre_o_salga_uno_no_desliza_a_nadie() {
        let mut l = Live::default();
        l.follow(&[app(1, 1), app(3, 1)], &[], 0.0, 0.2);
        l.follow(&[app(1, 1), app(2, 1), app(3, 1)], &[], 1.0, 0.2);
        assert!(look(&mut l, 1.05).apps.iter().all(|a| a.slide == 0.0));
        l.follow(&[app(3, 1)], &[], 1.05, 0.2);
        assert!(look(&mut l, 1.1).apps.iter().all(|a| a.slide == 0.0));
    }

    #[test]
    fn el_que_se_lleva_sigue_al_raton_y_al_soltarlo_va_a_su_sitio() {
        let mut l = Live::default();
        let order = |all: &[u64]| all.iter().map(|i| app(*i, 1)).collect::<Vec<_>>();
        l.follow(&order(&[1, 2, 3]), &[], 0.0, 0.2);
        look(&mut l, 0.0);
        assert_eq!((l.place(3), l.place(9)), (Some(2.0), None));
        l.carry(3, 1.6, 1.0, 0.2);
        assert!(l.busy(), "hay que dibujarlo");
        assert_eq!(l.place(3), Some(2.0), "donde se dibujó la última vez");
        let d = look(&mut l, 1.0);
        assert_eq!((places(&d)[2], l.place(3)), ((3, 1.6), Some(1.6)));
        // Se levanta un poco. Después, con el ratón quieto, no pide más cuadros.
        assert_eq!(look(&mut l, 1.3).apps.iter().map(|a| a.held).collect::<Vec<_>>(), [0.0, 0.0, 1.0]);
        assert!(!l.busy());
        // Los demás le hacen sitio y él sigue donde está el ratón.
        l.carry(3, 1.2, 2.0, 0.2);
        l.follow(&order(&[1, 3, 2]), &[], 2.0, 0.2);
        let d = look(&mut l, 2.05);
        assert_eq!(places(&d)[1], (3, 1.2));
        assert!(d.apps[2].slide < 0.0, "{:?}", d.apps);
        // Al soltarlo sale de ahí y acaba en su casilla.
        l.release(2.4, 0.2);
        assert_eq!(places(&look(&mut l, 2.4))[1], (3, 1.2));
        let d = look(&mut l, 2.45);
        assert!(d.apps[1].slide > 0.0 && d.apps[1].slide < 0.2 && l.busy(), "{:?}", d.apps);
        let d = look(&mut l, 2.7);
        assert_eq!((places(&d)[1], d.apps[1].held), ((3, 1.0), 0.0));
        assert!(!l.busy());
        l.release(3.0, 0.2);
        assert!(!l.busy(), "no llevaba ninguno");
        // Si se cierra mientras se lleva, se va como cualquier otro.
        l.carry(3, 0.5, 4.0, 0.2);
        l.follow(&order(&[1, 2]), &[], 4.0, 0.2);
        assert_eq!(look(&mut l, 4.3).apps.len(), 2);
        assert!(!l.busy());
    }

    #[test]
    fn el_punto_de_los_avisos_crece_y_se_encoge() {
        let mut l = Live::default();
        l.follow(&[], &[], 0.0, 0.2);
        l.dot(false, 0.0, 0.2);
        assert!(look(&mut l, 0.0).dot == 0.0 && !l.busy());
        l.dot(true, 1.0, 0.2);
        assert!(l.busy());
        let half = look(&mut l, 1.05).dot;
        assert!(half > 0.0 && half < 1.0 && l.busy(), "{half}");
        assert!(look(&mut l, 1.3).dot == 1.0 && !l.busy());
        l.dot(true, 1.3, 0.2);
        assert!(!l.busy(), "ya estaba");
        l.dot(false, 2.0, 0.0);
        assert!(look(&mut l, 2.0).dot == 0.0 && !l.busy());
    }

    #[test]
    fn el_primero_y_el_ultimo_tambien_se_van_desde_su_sitio() {
        let mut l = Live::default();
        l.follow(&[app(1, 1), app(2, 1), app(3, 1), app(4, 1)], &[], 0.0, 0.2);
        l.follow(&[app(3, 1)], &[], 1.0, 0.2);
        let d = look(&mut l, 1.01);
        assert_eq!(d.apps.iter().map(|a| a.image).collect::<Vec<_>>(), [1, 2, 3, 4]);
    }

    #[test]
    fn el_escritorio_se_desliza_y_los_vacios_desaparecen() {
        let mut l = Live::default();
        l.follow(&[], &spaces(&[1, 2], 1), 0.0, 0.2);
        l.follow(&[], &spaces(&[2, 4], 4), 1.0, 0.2);
        let d = look(&mut l, 1.05);
        let at = d.at.unwrap();
        assert!(at > 1.0 && at < 4.0, "{at}");
        assert_eq!(
            d.workspaces.iter().map(|w| (w.index, w.leaving)).collect::<Vec<_>>(),
            [(1, true), (2, false), (4, false)]
        );
        let d = look(&mut l, 1.3);
        assert_eq!((d.workspaces.len(), d.at), (2, Some(4.0)));
        assert!(!l.moves(1.3));
        // Sin animaciones, de golpe.
        l.follow(&[], &spaces(&[1], 1), 2.0, 0.0);
        assert!(!l.moves(2.0));
        assert_eq!(look(&mut l, 2.0).workspaces.len(), 1);
    }
}
