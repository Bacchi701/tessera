//! Escribir en un texto: el cursor, lo elegido, deshacer y rehacer.
//!
//! Lo que se teclea seguido se deshace palabra a palabra, y lo que se borra seguido, de una vez. No
//! sabe de renglones ni de ventanas: a dónde va el cursor con cada tecla se lo dice quien los conoce.

use crate::text::{Eol, Text};
use std::ops::Range;

/// Lo que puede ocupar lo guardado para deshacer, en bytes. El último paso se guarda siempre.
const LIMIT: usize = if cfg!(test) { 4096 } else { 32 << 20 };

/// Dónde empezó lo elegido y dónde está el cursor.
#[derive(Clone, Copy, Default)]
struct Pick {
    from: usize,
    head: usize,
}

enum Change {
    /// En un solo sitio.
    One { at: usize, old: String, new: String },
    /// En varios. Los dos textos comparten todo lo que no cambia.
    Many { old: Text, new: Text },
}

struct Step {
    change: Change,
    before: Pick,
    after: Pick,
    /// Lo que ocupa.
    size: usize,
}

pub struct Writer {
    text: Text,
    pick: Pick,
    eol: Eol,
    steps: Vec<Step>,
    /// Cuántos pasos están dados; los demás son los que se pueden rehacer.
    now: usize,
    /// Cuántos lo estaban al guardar, si aún se puede volver allí.
    saved: Option<usize>,
    /// Lo mismo de lo que se está guardando.
    going: Option<usize>,
    /// Si lo que se teclee o se borre puede ir con el último paso.
    open: bool,
    /// Lo que ocupan todos.
    size: usize,
}

impl Writer {
    /// `eol` es con lo que acabarán las líneas nuevas si el texto no tiene ninguna.
    pub fn new(text: Text, eol: Eol) -> Self {
        let eol = text.eol().unwrap_or(eol);
        let pick = Pick::default();
        Self { text, pick, eol, steps: vec![], now: 0, saved: Some(0), going: None, open: false, size: 0 }
    }

    pub fn text(&self) -> &Text {
        &self.text
    }

    pub fn eol(&self) -> Eol {
        self.eol
    }

    /// Dónde parpadea el cursor.
    pub fn head(&self) -> usize {
        self.pick.head
    }

    /// Lo elegido. Si no hay nada, un hueco en el sitio del cursor.
    pub fn picked(&self) -> Range<usize> {
        self.pick.from.min(self.pick.head)..self.pick.from.max(self.pick.head)
    }

    fn place(&mut self, from: usize, head: usize) {
        self.pick = Pick { from: self.text.near(from), head: self.text.near(head) };
    }

    /// Lleva el cursor a un sitio. Eligiendo, lo de en medio queda elegido.
    pub fn go(&mut self, to: usize, picking: bool) {
        self.place(if picking { self.pick.from } else { to }, to);
        self.open = false;
    }

    /// Elige una parte y deja el cursor al final.
    pub fn pick(&mut self, r: Range<usize>) {
        self.place(r.start, r.end);
        self.open = false;
    }

    /// Si se está escribiendo: desde la última letra no se ha hecho otra cosa.
    pub fn is_typing(&self) -> bool {
        self.open
    }

    /// Lo mismo, con los saltos de línea de este texto.
    fn fit(&self, new: &str) -> String {
        let plain = new.replace("\r\n", "\n").replace('\r', "\n");
        if self.eol == Eol::Lf { plain } else { plain.replace('\n', self.eol.text()) }
    }

    /// Teclear: ocupa el lugar de lo elegido.
    pub fn write(&mut self, new: &str) {
        let (new, r) = (self.fit(new), self.picked());
        let goes_on = |had: &str| {
            let is_new_word = had.ends_with(char::is_whitespace) && !new.starts_with(char::is_whitespace);
            !(had.is_empty() || new.starts_with(['\r', '\n']) || is_new_word)
        };
        let goes_on = match self.steps.last() {
            Some(Step { change: Change::One { at, new: had, .. }, .. }) => at + had.len() == r.start && goes_on(had),
            _ => false,
        };
        self.edit(r.clone(), new, self.open && r.is_empty() && goes_on);
    }

    /// Pegar: lo mismo, pero se deshace entero y aparte.
    pub fn put(&mut self, new: &str) {
        self.edit(self.picked(), self.fit(new), false);
        self.open = false;
    }

    /// Lo mismo en otra parte que no está elegida.
    pub fn put_in(&mut self, r: Range<usize>, new: &str) {
        self.edit(r, self.fit(new), false);
        self.open = false;
    }

    /// Borra una parte.
    pub fn erase(&mut self, r: Range<usize>) {
        let goes_on = match self.steps.last() {
            Some(Step { change: Change::One { at, new, .. }, .. }) => new.is_empty() && [r.start, r.end].contains(at),
            _ => false,
        };
        self.edit(r, String::new(), self.open && goes_on);
    }

    /// Cambia una parte por otra cosa, en un paso nuevo o como parte del último.
    fn edit(&mut self, r: Range<usize>, new: String, goes_on: bool) {
        if r.is_empty() && new.is_empty() {
            return;
        }
        let (before, old) = (self.pick, self.text.read(r.clone()).into_owned());
        self.text.replace(r.clone(), &new);
        let end = r.start + new.len();
        self.place(end, end);
        let size = old.len() + new.len();
        if goes_on
            && let Some(s) = self.steps.last_mut()
            && let Change::One { at, old: gone, new: had } = &mut s.change
        {
            had.push_str(&new);
            gone.insert_str(if *at == r.end { 0 } else { gone.len() }, &old);
            *at = r.start.min(*at);
            (s.after, s.size) = (self.pick, s.size + size);
            self.size += size;
            return;
        }
        self.push(Change::One { at: r.start, old, new }, before, size);
    }

    fn push(&mut self, change: Change, before: Pick, size: usize) {
        let size = size + 64;
        self.size += size;
        self.size -= self.steps.drain(self.now..).map(|s| s.size).sum::<usize>();
        let now = self.now;
        for n in [&mut self.saved, &mut self.going] {
            n.take_if(|n| *n > now);
        }
        self.steps.push(Step { change, before, after: self.pick, size });
        let gone = self.steps[..self.now].iter().take_while(|s| {
            let is_over = self.size > LIMIT;
            self.size -= if is_over { s.size } else { 0 };
            is_over
        });
        let gone = gone.count();
        self.steps.drain(..gone);
        self.now = self.steps.len();
        for n in [&mut self.saved, &mut self.going] {
            *n = n.and_then(|n| n.checked_sub(gone));
        }
        self.open = true;
    }

    /// Lo mismo en varios sitios a la vez, y a dónde va el cursor.
    fn swap(&mut self, new: Text, to: Pick) {
        let (before, old) = (self.pick, std::mem::replace(&mut self.text, new.clone()));
        let size = old.apart(&new) + new.apart(&old);
        self.place(to.from, to.head);
        self.push(Change::Many { old, new }, before, size);
        self.open = false;
    }

    /// Cambia varias partes, en orden y sin pisarse, de una vez. Devuelve dónde queda lo que había en `at`.
    pub fn change(&mut self, places: impl IntoIterator<Item = Range<usize>>, new: &str, at: usize) -> usize {
        let places: Vec<_> = places.into_iter().collect();
        if places.is_empty() {
            return at;
        }
        let new = self.fit(new);
        // A un sitio lo mueve cada cambio de antes de él, y uno que lo tenga dentro lo deja al final.
        let moved = |at: usize| {
            let before = places.iter().take_while(|r| r.start < at);
            before.fold(at, |to, r| to + new.len() - r.len().min(at - r.start))
        };
        let (head, at) = (moved(self.pick.head), moved(at));
        self.swap(self.text.with(places, &new), Pick { from: head, head });
        at
    }

    /// Lleva lo elegido a otro sitio, y lo deja elegido.
    pub fn bring(&mut self, to: usize, copy: bool) {
        let r = self.picked();
        let is_inside = if copy { r.start < to && to < r.end } else { r.start <= to && to <= r.end };
        if r.is_empty() || is_inside {
            return;
        }
        let (what, mut text) = (self.text.read(r.clone()).into_owned(), self.text.clone());
        text.replace(to..to, &what);
        let from = if copy || to < r.start { to } else { to - what.len() };
        if !copy {
            let moved = if to < r.start { what.len() } else { 0 };
            text.replace(r.start + moved..r.end + moved, "");
        }
        self.swap(text, Pick { from, head: from + what.len() });
    }

    /// Cambia con qué acaban las líneas, todas. Devuelve dónde queda lo que había en `at`.
    pub fn set_eol(&mut self, eol: Eol, at: usize) -> usize {
        self.eol = eol;
        let other = self.text.ends().filter(|(_, e)| *e != eol);
        let places: Vec<_> = other.map(|(at, e)| at..at + e.text().len()).collect();
        self.change(places, "\n", at)
    }

    fn turn(&mut self, back: bool) {
        let s = &self.steps[self.now];
        match &s.change {
            Change::One { at, old, new } => {
                let (gone, put) = if back { (new, old) } else { (old, new) };
                self.text.replace(*at..at + gone.len(), put);
            }
            Change::Many { old, new } => {
                self.text = if back { old } else { new }.clone();
                self.eol = self.text.eol().unwrap_or(self.eol);
            }
        }
        let to = if back { s.before } else { s.after };
        self.place(to.from, to.head);
        self.open = false;
    }

    pub fn undo(&mut self) -> bool {
        let can = self.can_undo();
        if can {
            self.now -= 1;
            self.turn(true);
        }
        can
    }

    pub fn redo(&mut self) -> bool {
        let can = self.can_redo();
        if can {
            self.turn(false);
            self.now += 1;
        }
        can
    }

    pub fn can_undo(&self) -> bool {
        self.now > 0
    }

    pub fn can_redo(&self) -> bool {
        self.now < self.steps.len()
    }

    /// El archivo ha cambiado, y ahora dice esto. Se puede deshacer, salvo que ocupe demasiado.
    pub fn renew(&mut self, new: Text) {
        self.eol = new.eol().unwrap_or(self.eol);
        self.swap(new, self.pick);
        if self.size > LIMIT {
            (self.steps, self.now, self.size) = (vec![], 0, 0);
        }
        self.saved = Some(self.now);
    }

    /// Se manda guardar tal como está. Mientras tanto se puede seguir escribiendo.
    pub fn send(&mut self) {
        (self.going, self.open) = (Some(self.now), false);
    }

    /// Ya está guardado, o no se ha podido.
    pub fn sent(&mut self, ok: bool) {
        let going = self.going.take();
        self.saved = if ok { going } else { self.saved };
    }

    /// Lo que hay no está en ningún archivo.
    pub fn stray(&mut self) {
        self.saved = None;
    }

    pub fn is_saved(&self) -> bool {
        self.saved == Some(self.now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::tests::Dice;

    fn writer(t: &str) -> Writer {
        Writer::new(Text::new(t.into()), Eol::Crlf)
    }

    fn all(w: &Writer) -> String {
        w.text().read(0..w.text().len()).into_owned()
    }

    fn typed(w: &mut Writer, t: &str) {
        t.chars().for_each(|c| w.write(c.encode_utf8(&mut [0; 4])));
    }

    #[test]
    fn lo_tecleado_se_deshace_palabra_a_palabra() {
        let mut w = writer("");
        typed(&mut w, "hola, mundo\n\nadiós");
        assert_eq!(all(&w), "hola, mundo\r\n\r\nadiós");
        let mut seen = vec![];
        while w.undo() {
            seen.push(all(&w));
        }
        assert_eq!(seen, ["hola, mundo\r\n\r\n", "hola, mundo\r\n", "hola, mundo", "hola, ", ""]);
        assert!(!w.can_undo() && w.can_redo());
        while w.redo() {}
        assert_eq!(all(&w), "hola, mundo\r\n\r\nadiós");
        assert_eq!(w.picked(), w.text().len()..w.text().len());
        // Lo que se escribe tras deshacer borra lo que quedaba por rehacer.
        w.undo();
        w.write("!");
        assert!(!w.can_redo());
        assert_eq!(all(&w), "hola, mundo\r\n\r\n!");
    }

    #[test]
    fn mover_el_cursor_empieza_otro_paso() {
        let mut w = writer("");
        typed(&mut w, "ac");
        w.go(1, false);
        w.write("b");
        w.go(3, false);
        typed(&mut w, "de");
        assert_eq!(all(&w), "abcde");
        assert_eq!([w.undo(), w.undo()], [true; 2]);
        assert_eq!((all(&w).as_str(), w.picked()), ("ac", 1..1));
    }

    #[test]
    fn lo_borrado_seguido_vuelve_de_una_vez() {
        let mut w = writer("uno dos tres");
        w.go(12, false);
        for at in (7..12).rev() {
            w.erase(at..at + 1);
        }
        assert_eq!((all(&w).as_str(), w.head()), ("uno dos", 7));
        w.undo();
        assert_eq!((all(&w).as_str(), w.picked()), ("uno dos tres", 12..12));
        w.go(4, false);
        (0..4).for_each(|_| w.erase(4..5));
        assert_eq!((all(&w).as_str(), w.head()), ("uno tres", 4));
        w.undo();
        assert_eq!((all(&w).as_str(), w.picked()), ("uno dos tres", 4..4));
        w.redo();
        assert_eq!(all(&w), "uno tres");
        // Borrar nada no es un paso.
        w.erase(3..3);
        w.undo();
        assert_eq!(all(&w), "uno dos tres");
    }

    #[test]
    fn escribir_sobre_lo_elegido_es_un_paso() {
        let mut w = writer("uno dos tres");
        w.pick(4..7);
        typed(&mut w, "xy");
        assert_eq!((all(&w).as_str(), w.picked()), ("uno xy tres", 6..6));
        w.undo();
        assert_eq!((all(&w).as_str(), w.picked()), ("uno dos tres", 4..7));
        // Elegir hacia atrás.
        w.go(7, false);
        w.go(3, true);
        assert_eq!((w.picked(), w.head()), (3..7, 3));
        w.write("");
        assert_eq!(all(&w), "uno tres");
    }

    #[test]
    fn cambiar_una_parte_no_elegida() {
        let mut w = writer("uno dos tres\r\n");
        w.pick(5..6);
        w.put_in(4..7, "x\ny");
        assert_eq!((all(&w).as_str(), w.picked()), ("uno x\r\ny tres\r\n", 8..8));
        // Es un paso, y lo que se teclee después es otro.
        typed(&mut w, "z");
        w.undo();
        assert_eq!((all(&w).as_str(), w.picked()), ("uno x\r\ny tres\r\n", 8..8));
        w.undo();
        assert_eq!((all(&w).as_str(), w.picked()), ("uno dos tres\r\n", 5..6));
    }

    #[test]
    fn lo_pegado_lleva_los_saltos_del_documento() {
        let mut w = Writer::new(Text::new("x\ny".into()), Eol::Crlf);
        assert_eq!(w.eol(), Eol::Lf);
        w.go(1, false);
        typed(&mut w, "z");
        w.put("a\r\nb\rc\nd e");
        assert_eq!(all(&w), "xza\nb\nc\nd e\ny");
        w.undo();
        assert_eq!(all(&w), "xz\ny");
        w.redo();
        typed(&mut w, "f");
        w.undo();
        assert_eq!(all(&w), "xza\nb\nc\nd e\ny");
    }

    #[test]
    fn sabe_si_queda_algo_por_guardar() {
        let mut w = writer("uno");
        assert!(w.is_saved());
        w.go(3, false);
        typed(&mut w, " do");
        assert!(!w.is_saved());
        w.send();
        w.sent(true);
        // Lo que sigue es otro paso, aunque sea la misma palabra: así se puede volver a lo guardado.
        typed(&mut w, "s");
        assert!(!w.is_saved());
        w.undo();
        assert_eq!((all(&w).as_str(), w.is_saved()), ("uno do", true));
        w.undo();
        assert!(!w.is_saved());
        w.write("!");
        w.undo();
        w.redo();
        assert!(!w.is_saved(), "lo guardado ya no se puede recuperar");
    }

    #[test]
    fn mientras_se_guarda_se_sigue_escribiendo() {
        let mut w = writer("");
        typed(&mut w, "uno");
        w.send();
        assert!(!w.is_saved(), "aún no está guardado");
        typed(&mut w, "s");
        w.sent(true);
        assert!(!w.is_saved());
        w.undo();
        assert_eq!((all(&w).as_str(), w.is_saved()), ("uno", true));
        // Si no se pudo, sigue guardado lo de antes.
        typed(&mut w, "!");
        w.send();
        w.sent(false);
        assert!(!w.is_saved());
        w.undo();
        assert!(w.is_saved());
        // Se deshizo lo que se estaba guardando y se escribió otra cosa: a aquello ya no se vuelve.
        typed(&mut w, "?");
        w.send();
        w.undo();
        typed(&mut w, "x");
        w.sent(true);
        assert!(!w.is_saved());
        w.undo();
        assert!(!w.is_saved());
    }

    #[test]
    fn lo_que_no_esta_en_ningun_archivo() {
        let mut w = writer("recuperado");
        w.stray();
        assert!(!w.is_saved());
        w.write("x");
        w.undo();
        assert!(!w.is_saved());
        w.send();
        w.sent(true);
        assert!(w.is_saved());
    }

    #[test]
    fn el_archivo_dice_otra_cosa() {
        let mut w = writer("uno\ndos");
        w.go(5, false);
        w.write("X");
        w.renew(Text::new("uno\r\ndos y tres".into()));
        assert_eq!((all(&w).as_str(), w.head(), w.eol()), ("uno\r\ndos y tres", 6, Eol::Crlf));
        assert!(w.is_saved());
        // Se puede volver a lo que se había escrito, y ya no es lo que hay en el archivo.
        w.undo();
        assert_eq!((all(&w).as_str(), w.eol(), w.is_saved()), ("uno\ndXos", Eol::Lf, false));
        w.redo();
        assert_eq!((all(&w).as_str(), w.is_saved()), ("uno\r\ndos y tres", true));
        // Lo que se teclee después es otro paso.
        w.write("!");
        w.undo();
        assert!(w.is_saved());
        // Con uno muy grande no se guardan los dos.
        w.renew(Text::new("a".repeat(LIMIT)));
        assert!(w.is_saved() && !w.can_undo() && !w.can_redo());
        w.write("!");
        w.undo();
        assert!(w.is_saved());
    }

    #[test]
    fn varias_partes_se_cambian_de_una_vez() {
        let mut w = writer("uno dos uno dos uno");
        w.go(12, false);
        // En medio de una parte que cambia, al final de ella.
        assert_eq!(w.change([0..3, 8..11, 16..19], "cuatro", 9), 17);
        assert_eq!((all(&w).as_str(), w.picked()), ("cuatro dos cuatro dos cuatro", 18..18));
        assert!(w.undo() && !w.can_undo());
        assert_eq!((all(&w).as_str(), w.picked()), ("uno dos uno dos uno", 12..12));
        w.redo();
        assert_eq!(all(&w), "cuatro dos cuatro dos cuatro");
        assert_eq!(w.change([], "nada", 9), 9);
        w.undo();
        assert!(!w.can_undo(), "no cambiar nada no es un paso");
        // Justo antes de una parte que cambia no se mueve, y justo después va con ella.
        w.go(8, false);
        assert_eq!(w.change(Some(8..11), "x\ny", 11), 12);
        assert_eq!((all(&w).as_str(), w.picked()), ("uno dos x\r\ny dos uno", 8..8));
    }

    #[test]
    fn lleva_lo_elegido_a_otro_sitio() {
        let mut w = writer("uno dos tres");
        w.pick(0..4);
        w.bring(8, false);
        assert_eq!((all(&w).as_str(), w.picked()), ("dos uno tres", 4..8));
        w.bring(0, false);
        assert_eq!((all(&w).as_str(), w.picked()), ("uno dos tres", 0..4));
        w.bring(12, true);
        assert_eq!((all(&w).as_str(), w.picked()), ("uno dos tresuno ", 12..16));
        // Dejarlo donde estaba no cambia nada, ni copiarlo dentro de lo mismo.
        for to in [12, 14, 16] {
            w.bring(to, false);
        }
        w.bring(14, true);
        assert_eq!((all(&w).as_str(), w.picked()), ("uno dos tresuno ", 12..16));
        assert_eq!([(); 4].map(|_| w.undo()), [true, true, true, false]);
        // Pero en sus orillas sí se copia.
        for (to, end) in [(4, 4..8), (8, 8..12)] {
            w.pick(4..8);
            w.bring(to, true);
            assert_eq!((all(&w).as_str(), w.picked()), ("uno dos dos tres", end));
            w.undo();
        }
        assert_eq!(all(&w), "uno dos tres");
    }

    #[test]
    fn todas_las_lineas_pasan_a_acabar_igual() {
        let mut w = writer("a\r\nb\nc\rd\r\n");
        assert_eq!(w.eol(), Eol::Crlf);
        w.go(5, false);
        w.set_eol(Eol::Lf, 0);
        assert_eq!((all(&w).as_str(), w.eol(), w.head()), ("a\nb\nc\nd\n", Eol::Lf, 4));
        typed(&mut w, "\n");
        assert_eq!(all(&w), "a\nb\n\nc\nd\n");
        w.undo();
        w.undo();
        assert_eq!((all(&w).as_str(), w.eol()), ("a\r\nb\nc\rd\r\n", Eol::Crlf));
        // Sin ninguna línea, vale para las que vengan.
        let mut w = writer("");
        w.set_eol(Eol::Cr, 0);
        typed(&mut w, "a\nb");
        assert_eq!(all(&w), "a\rb");
    }

    #[test]
    fn deshacer_no_ocupa_sin_limite() {
        let mut w = writer("");
        for _ in 0..50 {
            w.put(&"x".repeat(300));
        }
        let steps = std::iter::from_fn(|| w.undo().then_some(())).count();
        assert!((10..=13).contains(&steps), "{steps}");
        assert!(!w.is_saved());
        // Uno que no cabe se puede deshacer igual.
        w.put(&"x".repeat(9000));
        assert_eq!([w.undo(), w.undo()], [true, false]);
    }

    #[test]
    fn deshacer_vuelve_por_donde_se_vino() {
        const PARTS: &[&str] = &["a", "ñ", "😀", " ", "\n", "\r", "\r\n", "dos palabras", "."];
        for seed in 1..=300 {
            let mut d = Dice::new(seed);
            let mut w = writer("una línea\r\notra\nmás\r");
            let mut seen = vec![all(&w)];
            let mut kept = seen[0].clone();
            for _ in 0..40 {
                let at = w.text().near(d.below(w.text().len() + 1));
                let part = PARTS[d.below(PARTS.len())];
                match d.below(16) {
                    0 => w.go(at, false),
                    1 => w.go(at, true),
                    2 => w.put(part),
                    3 => w.bring(at, d.below(2) == 0),
                    4 => drop(w.set_eol([Eol::Crlf, Eol::Lf, Eol::Cr][d.below(3)], 0)),
                    5 => {
                        w.send();
                        w.sent(true);
                        kept = all(&w);
                    }
                    6 => _ = w.undo(),
                    7 => _ = w.redo(),
                    8..=10 => {
                        let end = w.head();
                        w.erase(w.text().near(end.saturating_sub(1))..end);
                    }
                    _ => w.write(part),
                }
                let ends = [w.picked().start, w.picked().end];
                assert_eq!(ends.map(|i| w.text().near(i)), ends, "{:?}", all(&w));
                if w.is_saved() {
                    assert_eq!(all(&w), kept);
                }
                seen.push(all(&w));
            }
            let (end, n) = ((all(&w), w.picked()), std::iter::from_fn(|| w.redo().then_some(())).count());
            (0..n).for_each(|_| _ = w.undo());
            assert_eq!((all(&w), w.picked()).0, end.0);
            let mut back = vec![(all(&w), w.picked())];
            while w.undo() {
                assert!(seen.contains(&all(&w)), "{:?}", all(&w));
                back.push((all(&w), w.picked()));
            }
            assert_eq!(all(&w), seen[0]);
            while let Some((t, _)) = back.pop() {
                assert_eq!(all(&w), t);
                w.redo();
            }
        }
    }
}
