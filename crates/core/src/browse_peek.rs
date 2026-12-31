//! El explorador de archivos: la vista rápida. Con la barra espaciadora se ve lo que hay dentro del archivo al que se ha
//! ido, y con las flechas se pasa a otros. De mirar dentro se encarga quien lo usa, con [`Ask::Peek`], y lo cuenta en
//! [`Browse::peeked`].

use crate::book::Book;
use crate::browse::{
    Ask, Browse, DOWN, END, ESC, F6, Focus, HOME, Kit, LEFT, Large, PAGE_DOWN, PAGE_UP, Pages, RIGHT, TAB, UP,
};
use crate::browse_peek_view;
use crate::browse_view::piece;
use crate::folder::AWAY;
use crate::pad::Pad;
use crate::roll::{GLIDE, LINE};
use crate::route;
use crate::text::{Eol, Text};

/// En qué hay que mirar.
#[derive(Clone, Debug, PartialEq)]
pub struct Glance {
    /// Con qué número hay que contar lo que se vea.
    pub turn: u64,
    pub path: String,
    pub is_folder: bool,
}

/// Lo que hay dentro.
#[derive(Clone, Debug, PartialEq)]
pub enum Inside {
    /// Se ve como una imagen.
    Picture,
    /// Un documento, que se ve por páginas.
    Pages,
    /// Cómo empieza, y si sigue.
    Text { start: String, goes_on: bool },
    /// Lo que se lleva contado, y si ya es todo.
    Folder { folders: usize, files: usize, bytes: u64, is_over: bool },
    /// Nada que se pueda enseñar.
    Nothing,
}

/// La vista rápida, abierta. Lo que se ve es siempre lo que tiene el borde en la lista.
pub(crate) struct Peek {
    tab: u64,
    /// Lo que se ve: su ruta, cuándo cambió y lo que ocupa.
    of: Option<(String, i64, u64)>,
    /// Las veces que se había elegido algo en la pestaña.
    picks: u64,
    turn: u64,
    /// Cuándo se ha empezado a ver, y cuándo hay que mirar dentro, si aún no se ha mirado.
    since: f64,
    at: Option<f64>,
    inside: Option<Inside>,
    /// El texto, si es uno y tiene algo escrito.
    sheet: Option<Box<Pad>>,
    /// De un documento, lo que se sabe de sus páginas y dónde va cada una.
    pages: Pages,
    book: Book,
    /// Lo más que puede medir una imagen, y desde cuándo es eso.
    hall: (u32, u32),
    steady: f64,
    /// Qué sitio ocupaba, y si se va hacia delante.
    place: usize,
    on: bool,
    /// Las extensiones de lo que se ha visto como una imagen.
    shown: Vec<String>,
}

/// Si lo de antes se ha visto menos de esto, es que se va deprisa: hasta que no se para un poco, no se mira dentro. En
/// segundos.
pub(crate) const CALM: f64 = 0.3;
pub(crate) const STILL: f64 = 0.12;
/// Lo que se espera a saber lo que hay dentro sin enseñar otra cosa, y a que esté una imagen: la primera tarda más.
const LATE: f64 = 0.15;
pub(crate) const SLOW: f64 = 0.5;
/// Lo que tiene que llevar sin cambiar el tamaño de la ventana para pedir las imágenes de ese tamaño.
pub(crate) const STEADY: f64 = 0.2;
/// El tipo de los documentos que se ven por páginas.
pub const PAPER: &str = "pdf";

impl Peek {
    /// Se ven sus páginas.
    fn has_pages(&self) -> bool {
        self.inside == Some(Inside::Pages) && matches!(self.pages, Pages::Here(_))
    }
}

impl Browse {
    /// Cuál se ve en la vista rápida, si está abierta.
    pub fn seen(&self) -> Option<usize> {
        self.peek.as_ref().and(self.tab().pick.focus())
    }

    /// Lo que se sabe de lo que hay dentro. De un texto, lo que dice está en [`Browse::sheet`].
    pub fn seen_inside(&self) -> Option<&Inside> {
        self.peek.as_ref().and_then(|p| p.inside.as_ref())
    }

    /// El texto que se ve, si es uno y tiene algo escrito.
    pub fn sheet(&self) -> Option<&Pad> {
        self.peek.as_ref()?.sheet.as_deref()
    }

    pub(crate) fn sheet_mut(&mut self) -> Option<&mut Pad> {
        self.peek.as_mut()?.sheet.as_deref_mut()
    }

    /// Las páginas que se ven, si es un documento y ya se sabe lo que miden.
    pub(crate) fn book(&self) -> Option<&Book> {
        self.peek.as_ref().filter(|p| p.has_pages()).map(|p| &p.book)
    }

    pub(crate) fn book_mut(&mut self) -> Option<&mut Book> {
        self.peek.as_mut().filter(|p| p.has_pages()).map(|p| &mut p.book)
    }

    /// Es un documento protegido.
    pub(crate) fn is_locked(&self) -> bool {
        self.peek.as_ref().is_some_and(|p| matches!(p.pages, Pages::Locked))
    }

    /// Por qué página se va, contando desde uno, y cuántas hay.
    pub fn seen_page(&self, now: f64) -> Option<(usize, usize)> {
        self.book().map(|own| (own.at(now) + 1, own.many()))
    }

    /// Los elegidos. Con la vista rápida, solo el que se ve: lo que se haga es de él.
    pub(crate) fn these(&self) -> impl Iterator<Item = usize> + '_ {
        let all = self.tab().pick.all().filter(|_| self.peek.is_none());
        self.seen().into_iter().chain(all)
    }

    /// Cuántos son.
    pub(crate) fn many(&self) -> usize {
        self.seen().map_or(self.tab().pick.many(), |_| 1)
    }

    /// La abre o, si ya lo está, la cierra.
    pub(crate) fn turn_peek(&mut self, kit: &Kit) {
        if self.peek.is_some() {
            return self.shut_peek();
        }
        self.focus = Focus::List;
        let t = self.tab();
        let (tab, first) = (t.id, t.pick.focus().or_else(|| t.pick.all().next()).unwrap_or(0));
        let is_on = t.pick.has(first);
        let pick = self.choose();
        if is_on {
            pick.look(first)
        } else {
            pick.go(first, false, false)
        }
        self.peek = Some(Peek {
            tab,
            of: None,
            picks: 0,
            turn: 0,
            since: f64::MIN,
            at: None,
            inside: None,
            sheet: None,
            pages: Pages::Soon,
            book: Book::default(),
            hall: browse_peek_view::hall(kit),
            steady: f64::MIN,
            place: 0,
            on: true,
            shown: vec![],
        });
        self.bring(first, kit);
    }

    pub(crate) fn shut_peek(&mut self) {
        if self.peek.take().is_some() {
            self.ask_peek(None);
        }
    }

    fn ask_peek(&mut self, what: Option<Glance>) {
        self.asks.retain(|a| !matches!(a, Ask::Peek(_)));
        self.asks.push(Ask::Peek(what));
    }

    /// El de detrás del que se ve, o el de delante. Con varios elegidos, de entre ellos.
    pub(crate) fn next_seen(&self, on: bool) -> Option<usize> {
        let (t, at) = (self.tab(), self.seen()?);
        let is_one = |i: &usize| t.pick.many() < 2 || t.pick.has(*i);
        if on { (at + 1..t.shown.all.len()).find(is_one) } else { (0..at).rev().find(is_one) }
    }

    /// Las teclas que con ella abierta hacen otra cosa. Falso si no es de esas.
    pub(crate) fn key_in_peek(&mut self, vk: u16, ctrl: bool, shift: bool, kit: &Kit) -> bool {
        if self.peek.is_none() || ctrl || shift && !matches!(vk, TAB | F6) {
            return false;
        }
        if matches!(vk, PAGE_UP | PAGE_DOWN) && self.page_peek(vk == PAGE_DOWN, kit) {
            return true;
        }
        let pick = &self.tab().pick;
        let are_many = pick.many() > 1;
        let to = match vk {
            ESC => {
                self.shut_peek();
                None
            }
            // Lo que hay al lado no se ve.
            TAB | F6 => None,
            LEFT => self.next_seen(false),
            RIGHT => self.next_seen(true),
            UP | PAGE_UP if are_many => self.next_seen(false),
            DOWN | PAGE_DOWN if are_many => self.next_seen(true),
            HOME if are_many => pick.all().next(),
            END if are_many => pick.all().last(),
            _ => return false,
        };
        if let Some(to) = to {
            let pick = self.choose();
            if are_many {
                pick.look(to)
            } else {
                pick.go(to, false, false)
            }
            self.bring(to, kit);
        }
        true
    }

    /// Mira si sigue abierta y si lo que se ve ya es otro. Dentro de él se mira cuando se para.
    pub(crate) fn mind_peek(&mut self, kit: &Kit) {
        let now = kit.now;
        let (Some(p), t) = (&self.peek, self.tab()) else { return };
        let is_here = p.tab == t.id && self.focus == Focus::List && self.over.is_none() && !t.is_stale();
        let Some(mut i) = t.pick.focus().filter(|_| is_here) else { return self.shut_peek() };
        let is_other = self.identity(i) != p.of;
        if is_other && p.picks == t.picks && !t.pick.has(i) {
            // El que se veía ya no está: el siguiente de los elegidos o, si no queda ninguno, el que ocupa su lugar.
            let near = (i..t.shown.all.len()).chain((0..i).rev()).find(|i| t.pick.has(*i));
            i = near.unwrap_or(i);
            let pick = self.choose();
            if near.is_some() { pick.look(i) } else { pick.go(i, false, false) }
        }
        let (of, picks) = (self.identity(i), self.tab().picks);
        let turn = if is_other { self.number() } else { 0 };
        let Some(p) = &mut self.peek else { return };
        p.picks = picks;
        let hall = browse_peek_view::hall(kit);
        if p.hall != hall {
            (p.hall, p.steady) = (hall, now);
        }
        if is_other {
            let when = if now - p.since > CALM { now } else { now + STILL };
            if p.of.as_ref().map(|of| &of.0) == of.as_ref().map(|of| &of.0) {
                // El mismo, que ha cambiado. Puede que no pare.
                p.at.get_or_insert(when);
            } else {
                (p.at, p.inside, p.sheet, p.on) = (Some(when), None, None, i >= p.place);
                (p.pages, p.book) = (Pages::Soon, Book::default());
            }
            (p.of, p.turn, p.since) = (of, turn, now);
        }
        p.place = i;
        if p.at.is_some_and(|at| now >= at) {
            p.at = None;
            let turn = p.turn;
            let what = self.glance(i, turn);
            if what.is_none() {
                self.peeked(turn, Inside::Nothing);
            }
            self.ask_peek(what);
        }
    }

    /// Lo que dice si es el mismo, y si ha cambiado.
    pub(crate) fn identity(&self, i: usize) -> Option<(String, i64, u64)> {
        let t = self.tab();
        let item = t.list.at(*t.shown.all.get(i)?);
        Some((t.path(i)?, item.changed, item.size))
    }

    /// En qué hay que mirar, si se puede.
    fn glance(&self, i: usize, turn: u64) -> Option<Glance> {
        let (t, n) = (self.tab(), self.tab().shown.all[i]);
        let item = t.list.at(n);
        // Lo que solo está en la nube habría que bajarlo, y de una unidad ya se sabe todo.
        let path = t.path(i).filter(|path| item.bits & AWAY == 0 && !item.odd && !route::is_root(path))?;
        Some(Glance { turn, path, is_folder: t.list.is_folder(n) })
    }

    /// Cuándo toca mirar dentro, o dejar de esperar a que se sepa.
    pub(crate) fn due_peek(&self, now: f64) -> Option<f64> {
        let p = self.peek.as_ref()?;
        let late = match p.inside {
            None => [p.since + LATE, f64::MIN],
            Some(Inside::Picture | Inside::Pages) => [p.since + SLOW, p.steady + STEADY],
            Some(_) => [f64::MIN; 2],
        };
        p.at.into_iter().chain(late.into_iter().filter(|at| *at > now)).min_by(f64::total_cmp)
    }

    /// Lo que se ve, en grande, si es una imagen o aún no se sabe. Si ya está, pide también la siguiente: así no hay que
    /// esperarla.
    pub(crate) fn seen_large(&self, kit: &Kit) -> Large {
        let (Some(p), Some(i), t) = (&self.peek, self.seen(), self.tab()) else { return Large::Never };
        let ext = |i: usize| &t.list.kind(t.shown.all[i]).ext;
        let asks = match p.inside {
            // La miniatura que haya no se parece a lo que se va a ver.
            None if ext(i) == PAPER => return Large::Soon,
            None => false,
            Some(Inside::Picture) => self.is_steady(kit),
            Some(_) => return Large::Never,
        };
        // El hueco de lo que se está dibujando: puede haber cambiado desde que se miró.
        let of = |i: usize| kit.art.large(&piece(self, i, 0.0), browse_peek_view::hall(kit), asks);
        let got = of(i);
        let is_over = matches!(got, Large::Never | Large::Here { is_own: true, .. });
        if let Some(next) = self.next_seen(p.on).filter(|i| asks && is_over && p.shown.contains(ext(*i))) {
            of(next);
        }
        got
    }

    /// La ventana lleva un rato midiendo lo mismo: ya se pueden pedir las imágenes que le van.
    pub(crate) fn is_steady(&self, kit: &Kit) -> bool {
        let hall = browse_peek_view::hall(kit);
        self.peek.as_ref().is_some_and(|p| p.hall == hall && kit.now >= p.steady + STEADY)
    }

    /// Mira lo que se sabe de las páginas de lo que se ve, si es un documento, y las pone en su hueco.
    pub(crate) fn open_book(&mut self, kit: &Kit) {
        let Some(i) = self.seen().filter(|_| self.seen_inside() == Some(&Inside::Pages)) else { return };
        let got = kit.art.pages(&piece(self, i, 0.0));
        if let Some(p) = &mut self.peek {
            p.pages = got;
        }
        self.lay_book(kit);
    }

    /// Las pone en el hueco que haya ahora.
    pub(crate) fn lay_book(&mut self, kit: &Kit) {
        let r = browse_peek_view::pages(kit);
        if let Some(Peek { pages: Pages::Here(all), book, .. }) = &mut self.peek {
            book.lay(all, (r.w, r.h), kit.scale, kit.now);
        }
    }

    /// Se enseña su icono: lo que hay dentro no se puede ver, o tarda en saberse. `large` es lo que hay de él en grande.
    pub(crate) fn is_bare(&self, large: Large, now: f64) -> bool {
        let (Some(p), Some(i)) = (&self.peek, self.seen()) else { return false };
        match &p.inside {
            Some(Inside::Picture) => large == Large::Never || now >= p.since + SLOW,
            Some(Inside::Pages) => match p.pages {
                Pages::Here(_) => false,
                Pages::Soon => now >= p.since + SLOW,
                Pages::Locked | Pages::Never => true,
            },
            Some(_) => p.sheet.is_none(),
            None => now >= p.since + LATE || self.glance(i, 0).is_none_or(|own| own.is_folder),
        }
    }

    /// Lo que hay dentro de lo que se ha pedido mirar.
    pub fn peeked(&mut self, turn: u64, mut got: Inside) {
        let ext = self.seen().map(|i| self.tab().list.kind(self.tab().shown.all[i]).ext.clone());
        let Some(p) = self.peek.as_mut().filter(|p| p.turn == turn) else { return };
        if let Some(ext) = ext.filter(|ext| got == Inside::Picture && !p.shown.contains(ext)) {
            p.shown.push(ext);
        }
        p.sheet = match &mut got {
            Inside::Text { start, .. } if !start.is_empty() => {
                let text = Text::new(std::mem::take(start));
                // Si es el mismo, que ha cambiado, se sigue por donde se iba.
                let was = p.sheet.take().map(|mut pad| {
                    pad.renew(text.clone());
                    pad
                });
                Some(was.unwrap_or_else(|| Box::new(Pad::new(text, Eol::default()))))
            }
            _ => None,
        };
        p.inside = Some(got);
    }

    /// Lo que se mueve con cada renglón de la rueda, y lo que se ve de una vez.
    fn paces(&self, kit: &Kit) -> (f32, f32) {
        match self.book() {
            Some(_) => (LINE, browse_peek_view::pages(kit).h),
            None => (kit.page.size().0 as f32 / kit.scale, browse_peek_view::sheet(kit).0.h),
        }
    }

    /// Mueve el texto o las páginas con la rueda.
    pub(crate) fn wheel_peek(&mut self, turns: f32, lines: f32, kit: &Kit) {
        let (row, high) = self.paces(kit);
        let by = -turns * (lines * row).min(high);
        self.move_peek(by, if turns.abs() < 1.0 { GLIDE / 4.0 } else { GLIDE }, kit);
    }

    /// Lo mueve todo lo que se ve, menos un renglón. Falso si cabe entero.
    fn page_peek(&mut self, down: bool, kit: &Kit) -> bool {
        let (row, high) = self.paces(kit);
        let by = high - row;
        self.move_peek(if down { by } else { -by }, GLIDE, kit)
    }

    /// Lo lleva a una parte de él, de 0 a 1.
    pub(crate) fn jump_peek(&mut self, part: f32, kit: &Kit) {
        if let Some(pad) = self.sheet_mut() {
            pad.jump(part, kit.page);
        } else if let Some(own) = self.book_mut() {
            own.roll.go(part * own.roll.most(), kit.now, 0.0);
        }
    }

    fn move_peek(&mut self, by: f32, seconds: f32, kit: &Kit) -> bool {
        self.fit(kit);
        if let Some(own) = self.book_mut() {
            if own.moves() {
                own.roll.go(own.roll.goal() + by, kit.now, kit.seconds(seconds));
            }
            return own.moves();
        }
        let Some(pad) = self.sheet_mut() else { return false };
        let moves = pad.view(kit.page).bar().is_some();
        if moves {
            pad.wheel(by, kit.now, kit.seconds(seconds));
        }
        moves
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::browse::tests::{Desk, Thing, all, at, binned};
    use crate::browse_menu::{Act, Field};
    use crate::browse_prefs::Prefs;
    use crate::browse_view::GAP;
    use crate::tab::View;

    /// El que se ve en la vista rápida. Si está cerrada, ninguno.
    fn seen(d: &Desk) -> &str {
        d.b.seen().map_or("", |i| d.b.tab().name(i))
    }

    fn glance(path: &str) -> Option<Glance> {
        Some(Glance { turn: 0, path: path.into(), is_folder: false })
    }

    /// Lo que tiene que ser verdad siempre: se mira dentro solo de lo que se ve, y mientras está abierta.
    pub fn check(d: &Desk) {
        let Some(p) = &d.b.peek else { return assert_eq!(d.peeked, None) };
        let (t, i) = (d.b.tab(), d.b.seen().expect("abierta y sin nada que ver"));
        assert_eq!((p.tab, d.b.focus), (t.id, Focus::List));
        assert_eq!(p.of.as_ref().map(|of| &of.0), t.path(i).as_ref());
        if p.at.is_none() {
            assert!(d.peeked.as_ref().is_none_or(|own| own.turn == p.turn && Some(&own.path) == t.path(i).as_ref()));
        }
        if let Some((at, many)) = d.b.seen_page(d.now) {
            let own = d.b.book().unwrap();
            assert!((1..=many).contains(&at) && own.roll.goal() <= own.roll.most() + 0.1);
            // De una a otra solo hay un hueco pequeño: siempre se ve alguna.
            assert!(!own.seen(d.now, GAP).is_empty(), "{at} de {many}, a {}", own.roll.goal());
        }
    }

    #[test]
    fn con_espacio_se_abre_y_se_cierra() {
        let mut d = Desk::new(r"C:\uno", "a b c");
        d.keys("down down space");
        assert_eq!((seen(&d), d.says()), ("b", "a [b*] c".into()));
        d.key("space");
        assert_eq!((seen(&d), d.says()), ("", "a [b*] c".into()));
        d.keys("space esc");
        assert_eq!((seen(&d), d.says()), ("", "a [b*] c".into()));
        // Donde no hay nada, no hay nada que ver. Tampoco mientras se va a otra carpeta.
        let mut d = Desk::new(r"C:\uno", "");
        d.key("space");
        assert!(d.b.seen().is_none() && !d.b.can(&Act::Peek));
        d.add(r"C:\uno", "a dos/");
        d.arrive();
        d.slow = true;
        d.keys("home enter space");
        assert_eq!((d.path(), seen(&d)), (r"C:\uno\dos".into(), ""));
    }

    /// Lo que hubiera elegido sigue elegido.
    #[test]
    fn al_abrirla_se_ve_uno_de_los_elegidos() {
        let opens = [
            ("space", "[a*] b c", "a"),
            ("down down space", "a [b*] c", "b"),
            ("down shift+down space", "[a] [b*] c", "b"),
            // El borde está en uno que no lo está: se elige solo ese.
            ("down ctrl+down space", "a [b*] c", "b"),
            ("ctrl+a space", "[a*] [b] [c]", "a"),
        ];
        for (keys, says, name) in opens {
            let mut d = Desk::new(r"C:\uno", "a b c");
            d.keys(keys);
            assert_eq!((seen(&d), d.says()), (name, says.into()), "{keys}");
        }
    }

    /// El espacio de un nombre que se está escribiendo es una letra más, si alguno sigue así.
    #[test]
    fn el_espacio_de_un_nombre() {
        let mut d = Desk::new(r"C:\uno", "alfa beta");
        ["hola mundo", "hola otra vez"].iter().for_each(|n| d.put(&format!(r"C:\uno\{n}"), Thing::default()));
        d.arrive();
        d.write("hola o");
        assert_eq!((seen(&d), d.says()), ("", "alfa beta hola mundo [hola otra vez*]".into()));
        d.wait(2.0);
        d.write("al ");
        assert_eq!((seen(&d), d.says()), ("alfa", "[alfa*] beta hola mundo hola otra vez".into()));
        // Las letras de después empiezan otro nombre, y se ve al que se va.
        d.write("hola o");
        assert_eq!(seen(&d), "hola otra vez");
        d.write(" ");
        assert_eq!(seen(&d), "");
    }

    #[test]
    fn con_las_teclas_se_pasa_a_otro() {
        let mut d = Desk::new(r"C:\uno", "a b c d e");
        d.keys("down space");
        // Las de los lados, también en los detalles.
        let moves = [
            ("down", "b"),
            ("right", "c"),
            ("left", "b"),
            ("up", "a"),
            ("up", "a"),
            ("left", "a"),
            ("end", "e"),
            ("right", "e"),
            ("home", "a"),
            ("pagedown", "e"),
            ("pageup", "a"),
            // Lo de al lado no se ve.
            ("tab", "a"),
            ("f6", "a"),
        ];
        for (key, name) in moves {
            d.key(key);
            assert_eq!((seen(&d), d.b.tab().pick.many()), (name, 1), "{key}");
        }
        // Con Ctrl o Mayús, como en la lista.
        for (key, says, name) in [
            ("ctrl+down", "[a] b* c d e", "b"),
            ("ctrl+space", "[a] [b*] c d e", "b"),
            ("shift+down", "a [b] [c*] d e", "c"),
        ] {
            d.key(key);
            assert_eq!((seen(&d), d.says()), (name, says.into()), "{key}");
        }
    }

    /// Con varios elegidos se va de uno a otro, y siguen elegidos todos.
    #[test]
    fn con_varios_se_pasa_por_ellos() {
        let mut d = Desk::new(r"C:\uno", "a b c d e");
        d.keys("home ctrl+down ctrl+down ctrl+space ctrl+down ctrl+space space");
        assert_eq!((seen(&d), d.says()), ("d", "[a] b [c] [d*] e".into()));
        let moves = [
            ("up", "c"),
            ("left", "a"),
            ("left", "a"),
            ("pageup", "a"),
            ("right", "c"),
            ("down", "d"),
            ("pagedown", "d"),
            ("home", "a"),
            ("end", "d"),
        ];
        for (key, name) in moves {
            d.key(key);
            assert_eq!((seen(&d), d.b.tab().pick.many()), (name, 3), "{key}");
        }
    }

    /// Al cerrarla, lo último que se ha visto está a la vista en la lista.
    #[test]
    fn la_lista_va_detras_de_lo_que_se_ve() {
        let mut d = Desk::new(r"C:\uno", "");
        (0..200).for_each(|i| d.put(&format!(r"C:\uno\a{i}"), Thing::default()));
        d.arrive();
        d.key("home");
        d.b.wheel(-20.0, 3.0, false, (500.0, 300.0), &d.kit());
        assert!(d.b.tab().roll.goal() > 1000.0);
        d.key("space");
        assert_eq!((seen(&d), d.b.tab().roll.goal()), ("a0", 0.0));
        (0..60).for_each(|_| d.key("right"));
        assert_eq!(seen(&d), "a60");
        assert!(d.b.tab().roll.goal() > 1000.0);
    }

    /// Lo que se haga es de lo que se ve, aunque haya más elegidos.
    #[test]
    fn todo_es_del_que_se_ve() {
        let mut d = Desk::new(r"C:\uno", "a b c");
        d.keys("ctrl+a space right");
        let b = || all(&[r"C:\uno\b"]);
        let keys = [
            ("ctrl+c", Ask::Files { paths: b(), cut: false }),
            ("ctrl+x", Ask::Files { paths: b(), cut: true }),
            ("ctrl+shift+c", Ask::Text("\"C:\\uno\\b\"".into())),
            ("alt+enter", Ask::Properties(b())),
            ("shift+f10", Ask::More { folder: r"C:\uno".into(), paths: b() }),
            ("ctrl+enter", Ask::Open(b())),
            ("shift+enter", Ask::Open(b())),
        ];
        for (key, ask) in keys {
            d.key(key);
            assert_eq!((d.asks(), seen(&d)), (vec![ask], "b"), "{key}");
        }
        // Al abrirlo ya no hace falta verlo así.
        d.key("enter");
        assert_eq!((d.asks(), seen(&d), d.says()), (vec![Ask::Open(b())], "", "[a] [b*] [c]".into()));
        // Al cambiarle el nombre se deja de ver, y a los demás no se les cambia.
        d.keys("space f2");
        assert_eq!((d.field(Field::Name), seen(&d)), ("[b]".into(), ""));
        d.write("z");
        d.key("enter");
        assert_eq!(d.asks(), [crate::browse::tests::renamed(r"C:\uno\b", "z")]);
        // Son más de los que se abren de una vez, y se abre uno.
        let mut d = Desk::new(r"C:\uno", "");
        (0..16).for_each(|i| d.put(&format!(r"C:\uno\a{i}"), Thing::default()));
        d.arrive();
        d.keys("ctrl+a space enter");
        assert_eq!((d.asks(), d.note()), (vec![Ask::Open(all(&[r"C:\uno\a0"]))], ""));
    }

    #[test]
    fn al_borrarlo_se_pasa_al_siguiente() {
        let mut d = Desk::new(r"C:\uno", "a b c d");
        d.keys("down down space delete");
        assert_eq!((d.asks(), seen(&d), d.says()), (vec![binned(&[r"C:\uno\b"])], "c", "a [c*] d".into()));
        // Lo que se deshace se vuelve a ver.
        d.key("ctrl+z");
        assert_eq!((seen(&d), d.says()), ("b", "a [b*] c d".into()));
        d.keys("end delete");
        assert_eq!((seen(&d), d.says()), ("c", "a b [c*]".into()));
        // De varios, al siguiente de ellos.
        d.asks();
        d.keys("esc home ctrl+down ctrl+down ctrl+space home");
        d.add(r"C:\uno", "a2 a3");
        d.arrive();
        d.keys("ctrl+a ctrl+down ctrl+space ctrl+home space");
        assert_eq!((seen(&d), d.says()), ("a", "[a*] a2 [a3] [b] [c]".into()));
        d.key("delete");
        assert_eq!((d.asks(), seen(&d), d.says()), (vec![binned(&[r"C:\uno\a"])], "a3", "a2 [a3*] [b] [c]".into()));
        // El último de ellos: al de antes.
        d.keys("end delete");
        assert_eq!((seen(&d), d.says()), ("b", "a2 [a3] [b*]".into()));
        // Lo mismo si lo borra otro. Cuando no queda ninguno, se cierra.
        for (gone, name) in [("b", "a3"), ("a3", "a2"), ("a2", "")] {
            d.drop(&format!(r"C:\uno\{gone}"));
            d.arrive();
            assert_eq!(seen(&d), name, "{gone}");
        }
    }

    #[test]
    fn lo_que_la_cierra() {
        let files = [(r"C:\uno", "a b"), (r"C:\dos", "c")];
        let desk = || {
            let mut d = Desk::with(Prefs::default(), &files, &[r"C:\uno", r"C:\dos"]);
            d.keys("down space");
            assert_eq!(seen(&d), "a");
            d
        };
        for key in ["f2", "ctrl+f", "ctrl+l", "ctrl+t", "ctrl+tab", "alt+up", "f10", "ctrl+shift+n"] {
            let mut d = desk();
            d.key(key);
            assert_eq!(seen(&d), "", "{key}");
            // Al volver no se abre sola.
            d.keys("esc ctrl+shift+tab");
            assert_eq!(seen(&d), "", "{key}");
        }
        let mut d = desk();
        d.b.open(at(r"C:\uno"), all(&["b"]), &d.kit());
        d.serve();
        assert_eq!((seen(&d), d.says()), ("", "a [b*]".into()));
        // Lo que no la cambia de sitio la deja.
        for key in ["f5", "ctrl+shift+b", "ctrl+plus", "ctrl+h", "f11", "ctrl+c"] {
            let mut d = desk();
            d.key(key);
            assert_eq!((seen(&d), d.b.focus), ("a", Focus::List), "{key}");
        }
        d = desk();
        d.act(Act::View(View::Icons(96)));
        assert_eq!(seen(&d), "a");
        // Con la tecla del menú no sale el de la lista, que está debajo.
        assert_eq!(d.b.aim_here(), None);
    }

    /// Dentro de los que se van pasando deprisa no se mira.
    #[test]
    fn cuando_se_mira_dentro() {
        let mut d = Desk::new(r"C:\uno", "dos/ a b c d");
        d.keys("end space");
        assert_eq!(d.peeks(), [glance(r"C:\uno\d")]);
        d.wait(1.0);
        d.key("up");
        assert_eq!(d.peeks(), [glance(r"C:\uno\c")]);
        d.key("up");
        assert_eq!((d.peeks(), d.b.due(d.now)), (vec![], Some(d.now + 0.12)));
        d.wait(0.1);
        d.key("up");
        d.wait(0.1);
        assert_eq!((d.peeks(), seen(&d)), (vec![], "a"));
        d.wait(0.1);
        assert_eq!(d.peeks(), [glance(r"C:\uno\a")]);
        d.wait(1.0);
        d.key("up");
        assert_eq!(d.peeks(), [Some(Glance { turn: 0, path: r"C:\uno\dos".into(), is_folder: true })]);
        // Al cerrarla ya no hace falta. Ni al empezar otra cosa, si no se había mirado.
        d.key("space");
        assert_eq!(d.peeks(), [None]);
        d.keys("space space");
        assert_eq!(d.peeks().last(), Some(&None));
    }

    /// Lo que solo está en la nube habría que bajarlo, y al de nombre raro no se llega. De una unidad ya se sabe todo.
    #[test]
    fn donde_no_se_mira() {
        let mut d = Desk::new(r"C:\uno", "a");
        for (name, is_folder, bits) in [("lejos", true, 0x4_0000), ("nube", false, 0x40_0000)] {
            d.put(&route::join(r"C:\uno", name), Thing { is_folder, bits, ..Thing::default() });
        }
        d.put(r"C:\uno\raro.", Thing { odd: true, ..Thing::default() });
        d.arrive();
        d.keys("home down space");
        assert_eq!((d.peeks(), d.b.seen_inside()), (vec![glance(r"C:\uno\a")], None));
        for (key, name) in [("down", "nube"), ("down", "raro."), ("home", "lejos")] {
            d.key(key);
            d.wait(1.0);
            assert_eq!((d.peeks(), seen(&d), d.b.seen_inside()), (vec![None], name, Some(&Inside::Nothing)));
        }
        let mut d = Desk::home();
        d.keys("home space");
        assert_eq!(d.peeks().len(), 1);
        d.keys("down down");
        d.wait(1.0);
        assert_eq!((d.peeks(), seen(&d), d.b.seen_inside()), (vec![None], r"C:\", Some(&Inside::Nothing)));
    }

    #[test]
    fn lo_que_llega_es_de_lo_que_se_ve() {
        let mut d = Desk::new(r"C:\uno", "a b");
        d.keys("down space");
        let text = |t: &str| Inside::Text { start: t.into(), goes_on: false };
        let old = d.peeked.clone();
        d.wait(1.0);
        d.key("down");
        let new = std::mem::replace(&mut d.peeked, old);
        d.tells(text("a"));
        assert_eq!(d.b.seen_inside(), None);
        d.peeked = new;
        d.tells(Inside::Picture);
        assert_eq!(d.b.seen_inside(), Some(&Inside::Picture));
        // Si cambia mientras se ve, se vuelve a mirar. Hasta que se sepa, se queda lo que había.
        d.peeks();
        d.put(r"C:\uno\b", Thing { size: 7, ..Thing::default() });
        d.arrive();
        d.wait(1.0);
        assert_eq!((d.peeks(), d.b.seen_inside()), (vec![glance(r"C:\uno\b")], Some(&Inside::Picture)));
        // Aunque no pare de cambiar.
        for size in 8..20 {
            d.put(r"C:\uno\b", Thing { size, ..Thing::default() });
            d.arrive();
            d.wait(0.05);
        }
        assert!(!d.peeks().is_empty());
        // Si es otro lo que cambia, no.
        d.wait(1.0);
        d.peeks();
        d.put(r"C:\uno\a", Thing { size: 7, ..Thing::default() });
        d.arrive();
        d.wait(1.0);
        assert_eq!(d.peeks(), []);
    }
}
