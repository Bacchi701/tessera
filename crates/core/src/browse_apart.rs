//! Las pestañas que se van a otra ventana y las que llegan de otra. Cada ventana es un programa aparte: de una a
//! otra pasa un [`Luggage`].

use crate::browse::{Ask, Browse, Here, Kit};
use crate::browse_prefs::Prefs;
use crate::browse_view::{CAP, GAP, HEAD, Parts};
use crate::geom::Spot;
use crate::pad::Pad;
use crate::tab::{Luggage, Tab};
use crate::text::{Eol, Text};
use crate::ui::RectF;

/// Lo que hay que alejarse de la tira para sacar de ella la que se lleva, en puntos.
const FAR: f32 = 18.0;
/// El número que tiene en la tira una de otra ventana mientras pasa por encima. Las de esta empiezan en el 1.
pub(crate) const GUEST: u64 = 0;

/// Ya no se la lleva a otro puesto: está lejos de la tira, o fuera de la ventana.
pub(crate) fn is_far(at: (f32, f32), p: &Parts, kit: &Kit) -> bool {
    let near = RectF::new(-FAR, p.strip.y - FAR, kit.room.0 + 2.0 * FAR, p.strip.h + 2.0 * FAR);
    !near.contains(at.0, at.1)
}

/// Dónde tiene que salir la ventana nueva de una que se suelta en ese sitio de la pantalla. `hold` es a cuánto de la
/// esquina de la pestaña se tenía cogida, y `size` lo que mide la ventana, en puntos.
pub fn spot(at: (i32, i32), hold: (f32, f32), size: (f32, f32)) -> Spot {
    // En ella será la única, y así la primera.
    Spot { at, hold: (GAP + hold.0, (HEAD - CAP) / 2.0 + hold.1), size }
}

impl Browse {
    /// Una ventana para una que llega de otra, si vale.
    pub fn carried(prefs: Prefs, here: Here, all: Luggage, now: f64) -> Option<Self> {
        let mut b = Self::empty(prefs, here, now);
        let t = Tab::unload(b.number(), all, now)?;
        b.seek = Pad::new(Text::new(t.sought().into()), Eol::Lf);
        b.tabs.push(t);
        b.load(false);
        Some(b)
    }

    /// Se saca de la tira la que se lleva con el ratón, que mientras tanto vuelve al puesto que tenía. `high` es a
    /// cuánto de su borde de arriba se cogió.
    pub(crate) fn tear(&mut self, high: f32, was: usize, kit: &Kit) {
        let held = self.strip.grabbed();
        self.let_go(kit);
        if let Some((id, wide)) = held
            && let Some(i) = self.place_of(id)
        {
            self.leaving = Some(id);
            let all = Box::new(self.tabs[i].luggage());
            self.asks.push(Ask::Tear { all, hold: (wide, high), alone: self.tabs.len() == 1 });
            self.bring_tab(i, was);
        }
    }

    /// Se manda a una ventana nueva.
    pub(crate) fn pull(&mut self, id: u64) {
        if let Some(i) = self.place_of(id) {
            self.leaving = Some(id);
            self.asks.push(Ask::Pull(Box::new(self.tabs[i].luggage())));
        }
    }

    /// Pasa una por la ventana, de esta o de otra, o deja de pasar. Devuelve si se la quedaría.
    pub fn pass(&mut self, at: Option<(f32, f32)>, kit: &Kit) -> bool {
        let left = self.fit(kit).strip.x;
        self.passing = at.filter(|at| (0.0..HEAD).contains(&at.1)).map(|at| at.0 - left);
        self.passing.is_some()
    }

    /// Se suelta ahí. Devuelve si se la queda.
    pub fn adopt(&mut self, all: Luggage, at: (f32, f32), kit: &Kit) -> bool {
        self.pass(Some(at), kit);
        let Some((id, to)) = self.passer() else { return false };
        self.passing = None;
        if let Some(from) = self.place_of(id) {
            // Es la suya.
            self.leaving = None;
            self.bring_tab(from, to);
            return true;
        }
        let own = self.number();
        let Some(t) = Tab::unload(own, all, kit.now) else { return false };
        self.let_go(kit);
        self.leave(kit);
        self.strip.name(id, own);
        self.insert(to, t, kit);
        true
    }

    /// La que pasa por encima, si pasa alguna: su número en la tira y el puesto en el que quedaría, sin contarla a ella.
    pub(crate) fn passer(&self) -> Option<(u64, usize)> {
        let x = self.passing?;
        let own = self.leaving.filter(|id| self.place_of(*id).is_some());
        let (id, others) = (own.unwrap_or(GUEST), self.tabs.len() - usize::from(own.is_some()));
        Some((id, self.strip.gap(x, id).min(others)))
    }

    /// Se sabe qué ha sido de la que se iba: ya está en otra ventana, o se queda.
    pub fn torn(&mut self, is_gone: bool, kit: &Kit) {
        if let Some(id) = self.leaving.take().filter(|_| is_gone) {
            self.remove(|_, t| t.id == id, kit);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browse::tests::{Desk, all, here};
    use crate::browse::{Focus, said};
    use crate::browse_hand::Grip;
    use crate::browse_menu::{Act, Field};
    use crate::browse_view::MIN;
    use crate::browse_view::tests::boxes;
    use crate::panels::tests::paints;

    /// Lo que hay en los discos.
    const TREE: [(&str, &str); 4] = [(r"C:\uno", "a b"), (r"C:\dos", "c/ d e"), (r"C:\dos\c", "z"), (r"C:\tres", "f")];

    fn window(places: &[&str]) -> Desk {
        Desk::with(Prefs::default(), &TREE, places)
    }

    /// Con tres pestañas, que miden 96 cada una. Se ve la primera.
    fn three() -> Desk {
        window(&[r"C:\uno", r"C:\dos", r"C:\tres"])
    }

    /// Coge una, a 40 puntos de su principio y a 10 de su borde de arriba.
    fn grab(d: &mut Desk, i: usize) {
        let r = d.find(&Act::Tab(d.id(i))).unwrap();
        assert_eq!(d.down((r.x + 40.0, r.y + 10.0), false, false), None);
    }

    /// Las que se ha pedido sacar, con por dónde se tenían cogidas y si son las únicas.
    fn asked(d: &mut Desk) -> Vec<(Luggage, (f32, f32), bool)> {
        let one = |a| if let Ask::Tear { all, hold, alone } = a { Some((*all, hold, alone)) } else { None };
        d.asks().into_iter().filter_map(one).collect()
    }

    /// Saca una.
    fn tear(d: &mut Desk, i: usize) -> Luggage {
        grab(d, i);
        d.to((500.0, 300.0));
        asked(d).pop().unwrap().0
    }

    /// Suelta una. Devuelve si se la queda.
    fn drop_on(d: &mut Desk, all: &Luggage, at: (f32, f32)) -> bool {
        let is_kept = d.b.adopt(all.clone(), at, &d.kit());
        d.serve();
        is_kept
    }

    fn end(d: &mut Desk, is_gone: bool) {
        d.b.torn(is_gone, &d.kit());
        d.serve();
    }

    #[test]
    fn se_saca_al_alejarse_de_la_tira() {
        // La tira va de 5 a 35 de alto, y la ventana mide 1000 de ancho.
        let near = [(500.0, 52.9), (500.0, -12.9), (-17.9, 20.0), (1017.9, 20.0)];
        let far = [(500.0, 53.1), (500.0, -13.1), (-18.1, 20.0), (1018.1, 20.0)];
        for (near, far) in near.into_iter().zip(far) {
            let mut d = three();
            grab(&mut d, 1);
            let was = d.names();
            d.to(near);
            assert_eq!(asked(&mut d), [], "{near:?}");
            assert_eq!((d.names() == was, d.b.strip.carried()), (false, Some(d.b.tab().id)));
            d.to(far);
            let own = d.b.tab().luggage();
            assert_eq!(asked(&mut d), [(own, (40.0, 10.0), false)], "{far:?}");
            // Por el camino ha cambiado de puesto, y vuelve al suyo.
            assert_eq!(d.names(), was, "{far:?}");
            // Ya no la lleva la tira, y lo que haga el ratón desde entonces no es cosa suya.
            assert_eq!((d.b.strip.carried(), &d.b.grip), (None, &Grip::None));
            d.to((0.0, 20.0));
            d.to((500.0, 300.0));
            d.up();
            assert_eq!((d.names(), d.asks()), (was, vec![]));
        }
        // La única también se puede llevar, a otra ventana.
        let mut d = window(&[r"C:\uno"]);
        grab(&mut d, 0);
        d.to((300.0, 300.0));
        assert!(matches!(asked(&mut d)[..], [(_, _, true)]));
    }

    /// El sitio que se le hace a la que pasa, si es que se le hace, y por dónde empieza cada una de las que hay.
    fn berth(d: &mut Desk) -> (Vec<RectF>, Vec<f32>) {
        d.step();
        let own = boxes(d, paints().accent.faded(0.28)).into_iter().filter(|r| r.y < HEAD).collect();
        (own, (0..d.b.tabs().len()).filter_map(|i| d.find(&Act::Tab(d.id(i)))).map(|r| r.x).collect())
    }

    /// El sitio que se hace, según por dónde empiece.
    fn room(x: f32) -> RectF {
        RectF::new(x, 5.0, 96.0, 30.0)
    }

    /// Las demás se apartan. Solo en la fila de las pestañas.
    #[test]
    fn se_le_hace_sitio() {
        let mut d = three();
        d.look = Box::leak(Box::new(paints()));
        let still = vec![8.0, 104.0, 200.0];
        for (x, at, all) in [
            (0.0, 8.0, [104.0, 200.0, 296.0]),
            (55.0, 8.0, [104.0, 200.0, 296.0]),
            (57.0, 104.0, [8.0, 200.0, 296.0]),
            (170.0, 200.0, [8.0, 104.0, 296.0]),
            (999.0, 296.0, [8.0, 104.0, 200.0]),
        ] {
            for (y, out) in [(0.0, (x, -0.1)), (20.0, (x, 40.0)), (39.9, (x, 300.0))] {
                assert!(d.b.pass(Some((x, y)), &d.kit()));
                assert_eq!(berth(&mut d), (vec![room(at)], all.to_vec()), "{x} {y}");
                assert!(!d.b.pass(Some(out), &d.kit()));
                assert_eq!(berth(&mut d), (vec![], still.clone()));
            }
        }
        // Con el sitio hecho, hasta el centro de la siguiente no pasa al otro lado.
        for (x, at) in [(57.0, 104.0), (247.0, 104.0), (249.0, 200.0), (153.0, 200.0), (151.0, 104.0)] {
            d.b.pass(Some((x, 20.0)), &d.kit());
            assert_eq!(berth(&mut d).0, [room(at)], "{x}");
        }
        d.b.pass(None, &d.kit());
        assert_eq!(berth(&mut d), (vec![], still));
        // Si no caben, se ve entero.
        let mut d = window(&[r"C:\uno", r"C:\dos", r"C:\tres", r"C:\uno", r"C:\dos"]);
        (d.look, d.room) = (Box::leak(Box::new(paints())), MIN);
        for (x, at) in [(999.0, 252.0), (20.0, 60.0), (10.0, 8.0)] {
            d.b.pass(Some((x, 20.0)), &d.kit());
            assert_eq!(berth(&mut d).0, [room(at)], "{x}");
        }
    }

    /// Al soltarla está ya en su sitio, y las demás no se mueven.
    #[test]
    fn ocupa_el_sitio_que_se_le_ha_hecho() {
        let all = three().b.tab().luggage();
        let mut d = three();
        (d.look, d.moves) = (Box::leak(Box::new(paints())), true);
        d.b.pass(Some((57.0, 20.0)), &d.kit());
        d.wait(1.0);
        assert!(drop_on(&mut d, &all, (57.0, 20.0)));
        assert_eq!((d.names(), berth(&mut d)), ("uno [uno] dos tres".into(), (vec![], vec![8.0, 104.0, 200.0, 296.0])));
        assert_eq!(d.find(&Act::Tab(d.id(1))).unwrap().w, 96.0);
    }

    /// La que ha salido de esta va ya por el puesto en el que quedaría. Si se aleja, vuelve al suyo.
    #[test]
    fn la_suya_se_mueve_ya() {
        let mut d = three();
        d.look = Box::leak(Box::new(paints()));
        tear(&mut d, 1);
        assert_eq!(berth(&mut d), (vec![], vec![8.0, 104.0, 200.0]));
        for (x, at, all) in
            [(0.0, 8.0, [104.0, 8.0, 200.0]), (999.0, 200.0, [8.0, 200.0, 104.0]), (100.0, 104.0, [8.0, 104.0, 200.0])]
        {
            d.b.pass(Some((x, 20.0)), &d.kit());
            assert_eq!(berth(&mut d), (vec![room(at)], all.to_vec()), "{x}");
            d.b.pass(None, &d.kit());
            assert_eq!(berth(&mut d), (vec![], vec![8.0, 104.0, 200.0]));
        }
        assert_eq!(d.names(), "uno [dos] tres");
        // De que se cierre otra, la tira se entera después.
        d.b.pass(Some((999.0, 20.0)), &d.kit());
        d.act(Act::Close(Some(d.id(2))));
        assert_eq!((berth(&mut d), d.names()), ((vec![room(104.0)], vec![8.0, 104.0]), "uno [dos]".into()));
    }

    #[test]
    fn se_queda_con_la_que_le_sueltan() {
        // Con su historia, lo que se buscaba y lo que estaba elegido.
        let mut from = three();
        from.go(r"C:\dos\c");
        from.go(r"C:\dos");
        from.key("ctrl+f");
        from.write("d");
        from.keys("enter");
        assert_eq!((from.names(), from.says()), ("[dos] dos tres".into(), "[d*]".into()));
        let all = from.b.tab().luggage();

        for (x, names) in
            [(0.0, "[dos] tres Datos (D:)"), (60.0, "tres [dos] Datos (D:)"), (999.0, "tres Datos (D:) [dos]")]
        {
            let mut d = window(&[r"C:\tres", r"D:\"]);
            d.reads();
            assert!(drop_on(&mut d, &all, (x, 20.0)));
            assert_eq!((d.names(), d.reads(), d.says()), (names.into(), vec![r"C:\dos".into()], "[d*]".into()));
            assert_eq!((d.b.focus, d.field(Field::Seek)), (Focus::List, "d".into()));
            // Con su número, que es nuevo.
            let mut ids: Vec<_> = d.b.tabs().iter().map(|t| t.id).collect();
            ids.sort();
            ids.dedup();
            assert_eq!(ids.len(), 3);
            d.keys("alt+left alt+left");
            assert_eq!(d.path(), r"C:\uno");
        }
        // Da igual que ya haya otra en el mismo sitio.
        let mut d = window(&[r"C:\dos"]);
        assert!(drop_on(&mut d, &all, (500.0, 0.0)));
        assert_eq!(d.names(), "dos [dos]");
        // Lo que se estuviera haciendo se deja como al ir a otra.
        let mut d = window(&[r"C:\uno"]);
        d.keys("down f2");
        d.write("x");
        assert!(drop_on(&mut d, &all, (500.0, 20.0)));
        assert_eq!(d.names(), "uno [dos]");
        assert!(d.get(r"C:\uno\x").is_some() && d.b.naming.is_none());
        let mut d = window(&[r"C:\uno"]);
        d.keys("down space");
        assert!(d.b.peek.is_some());
        assert!(drop_on(&mut d, &all, (500.0, 20.0)));
        assert!(d.b.peek.is_none());
        let mut d = window(&[r"C:\uno"]);
        let at = d.place(&Act::Item(0));
        d.down(at, false, false);
        assert!(drop_on(&mut d, &all, (500.0, 20.0)));
        assert_eq!(d.b.grip, Grip::None);
    }

    #[test]
    fn no_se_queda_con_cualquiera() {
        let mut from = three();
        let good = tear(&mut from, 1);
        let bad: Luggage = toml::from_str(&toml::to_string(&good).unwrap().replace(r"C:\dos", "dos")).unwrap();
        assert_ne!(good, bad);
        let mut d = window(&[r"C:\uno"]);
        d.keys("down f2");
        d.write("x");
        d.reads();
        for (all, at) in [(&bad, (500.0, 20.0)), (&good, (500.0, 40.0)), (&good, (500.0, -1.0))] {
            assert!(!drop_on(&mut d, all, at));
            // Ni se entera.
            assert_eq!((d.names(), d.reads(), d.b.naming.is_some()), ("[uno]".into(), vec![], true));
        }
    }

    /// Debajo del puntero y cogida por el mismo sitio.
    #[test]
    fn donde_sale_su_ventana() {
        let mut from = three();
        grab(&mut from, 1);
        from.to((500.0, 300.0));
        let (all, hold, _) = asked(&mut from).pop().unwrap();
        let mut d = window(&[r"C:\uno"]);
        d.b = Browse::carried(Prefs::default(), here(), all, 0.0).unwrap();
        d.serve();
        let own = d.find(&Act::Tab(d.id(0))).unwrap();
        let good = Spot { at: (700, 400), hold: (own.x + 40.0, own.y + 10.0), size: d.room };
        assert_eq!(spot((700, 400), hold, d.room), good);
    }

    /// Soltarla en la tira de la que ha salido es cambiarla de puesto.
    #[test]
    fn la_suya_solo_cambia_de_puesto() {
        let places = [
            (0.0, "[dos] uno tres"),
            (55.0, "[dos] uno tres"),
            (57.0, "uno [dos] tres"),
            (150.0, "uno [dos] tres"),
            (170.0, "uno [dos] tres"),
            (247.0, "uno [dos] tres"),
            (249.0, "uno tres [dos]"),
            (999.0, "uno tres [dos]"),
        ];
        for (x, names) in places {
            let mut d = three();
            let all = tear(&mut d, 1);
            d.reads();
            assert!(drop_on(&mut d, &all, (x, 20.0)));
            // Quien la llevaba dirá que se la ha quedado otra: era esta.
            end(&mut d, true);
            assert_eq!((d.names(), d.reads(), d.asks()), (names.into(), vec![], vec![]), "{x}");
        }
    }

    #[test]
    fn la_que_se_va_ya_no_es_de_esta_ventana() {
        let mut d = three();
        tear(&mut d, 1);
        d.reads();
        end(&mut d, true);
        // Se queda en la de su derecha, como al cerrarla. Pero no se ha cerrado: no hay ninguna que recuperar.
        assert_eq!((d.names(), d.says(), d.reads()), ("uno [tres]".into(), "f".into(), all(&[r"C:\tres"])));
        assert!(!d.b.can(&Act::Reopen));
        // Si al final no se va, sigue como estaba.
        tear(&mut d, 0);
        d.reads();
        end(&mut d, false);
        assert_eq!((d.names(), d.says(), d.reads()), ("[uno] tres".into(), "a b".into(), vec![]));
        // Que se diga dos veces da igual.
        end(&mut d, true);
        assert_eq!((d.names(), d.asks()), ("[uno] tres".into(), vec![]));
        // Con la única se va la ventana.
        let mut d = window(&[r"C:\uno"]);
        tear(&mut d, 0);
        end(&mut d, true);
        assert_eq!(d.asks(), [Ask::Close]);
        // La que ya no está, ya no está.
        let mut d = three();
        let id = d.id(1);
        tear(&mut d, 1);
        d.act(Act::Close(Some(id)));
        end(&mut d, true);
        assert_eq!((d.names(), d.asks()), ("uno [tres]".into(), vec![]));
    }

    #[test]
    fn desde_su_menu() {
        let mut d = three();
        let (id, own) = (d.id(2), d.b.tabs()[2].luggage());
        d.act(Act::Pull(id));
        assert_eq!(d.asks(), [Ask::Pull(Box::new(own))]);
        end(&mut d, false);
        assert_eq!(d.names(), "[uno] dos tres");
        d.act(Act::Pull(id));
        end(&mut d, true);
        assert_eq!(d.names(), "[uno] dos");
        // Con la única, la ventana nueva sería la misma.
        d.act(Act::Close(None));
        let id = d.id(0);
        assert!(!d.b.can(&Act::Pull(id)));
    }

    #[test]
    fn una_ventana_para_ella() {
        let mut from = three();
        from.go(r"C:\dos");
        from.key("ctrl+f");
        from.write("e");
        from.keys("enter");
        let all = from.b.tab().luggage();
        // Se empieza a leer antes de que haya ventana.
        let mut b = Browse::carried(Prefs::default(), here(), all, 0.0).unwrap();
        let place = |a: &Ask| if let Ask::Read { place, fresh, .. } = a { Some((place.clone(), *fresh)) } else { None };
        assert_eq!(b.asks.iter().map(place).collect::<Vec<_>>(), [Some((from.b.tab().place.clone(), false))]);
        assert_eq!(said(&b.seek), "e");
        let mut d = window(&[r"C:\uno"]);
        b.set_drives(d.b.drives.clone());
        b.front = true;
        d.b = b;
        d.serve();
        assert_eq!((d.names(), d.says(), d.field(Field::Seek)), ("[dos]".into(), "[e*]".into(), "e".into()));
        d.key("alt+left");
        assert_eq!((d.path(), d.says()), (r"C:\uno".into(), "a b".into()));
        // Si no vale, no hay ventana.
        let bad = toml::to_string(&from.b.tab().luggage()).unwrap().replace(r"C:\dos", "dos");
        assert!(Browse::carried(Prefs::default(), here(), toml::from_str(&bad).unwrap(), 0.0).is_none());
    }
}
