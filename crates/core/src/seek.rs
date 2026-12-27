//! La barra de buscar, de reemplazar y de ir a una línea: lo que se escribe en ella y lo que le hace a la
//! hoja.

use crate::find::{Find, Finder};
use crate::pad::Pad;
use crate::page::Typist;
use crate::text::{Eol, Text};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Find,
    Replace,
    /// Ir a una línea.
    Line,
}

/// Los campos: lo que se busca, por qué se cambia y a qué línea se va.
pub const WHAT: usize = 0;
pub const WITH: usize = 1;
pub const LINE: usize = 2;

impl Tool {
    pub fn fields(self) -> &'static [usize] {
        match self {
            Tool::Find => &[WHAT],
            Tool::Replace => &[WHAT, WITH],
            Tool::Line => &[LINE],
        }
    }
}

/// Lo que se sabe de lo que se busca.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    /// No se busca nada.
    Idle,
    None,
    /// Cuántas veces está y, si lo elegido es una de ellas, cuál. La primera es la uno.
    Some {
        at: Option<usize>,
        all: usize,
    },
    /// Más de [`MOST`].
    Many,
    /// Se acaban de cambiar tantas.
    Swapped(usize),
}

/// Las que se cuentan como mucho, y lo que se lee de una vez, en bytes.
pub const MOST: usize = if cfg!(test) { 20 } else { 10_000 };
const PART: usize = if cfg!(test) { 16 } else { 2 << 20 };
/// Lo elegido en la hoja se busca si no es más largo que esto.
const LONG: usize = 1000;

/// Lo que va contado.
#[derive(Default)]
struct Count {
    /// De qué texto es, y hasta dónde se ha leído.
    stamp: Option<u64>,
    to: usize,
    /// Dónde empieza cada una.
    all: Vec<usize>,
}

pub struct Seek {
    /// La que se ve.
    pub tool: Option<Tool>,
    pub fields: [Pad; 3],
    /// En qué campo se escribe. Si en ninguno, en la hoja.
    pub focus: Option<usize>,
    pub case: bool,
    pub whole: bool,
    /// Lo último que se ha buscado, y lo mismo ya preparado.
    find: Find,
    finder: Option<Finder>,
    /// Desde dónde se busca según se escribe.
    origin: usize,
    count: Count,
    /// Cuántas se han cambiado de una vez, y qué texto quedó.
    swapped: Option<(u64, usize)>,
}

/// Lo que se puede escribir en un campo: lo que haya hasta que acabe la línea y, para ir a una, cifras.
pub fn only(field: usize, new: &str) -> String {
    let line = new.split(['\r', '\n']).next().unwrap_or_default();
    line.chars().filter(|c| field != LINE || c.is_ascii_digit()).collect()
}

impl Default for Seek {
    fn default() -> Self {
        Self {
            tool: None,
            fields: std::array::from_fn(|_| Pad::new(Text::default(), Eol::Lf)),
            focus: None,
            case: false,
            whole: false,
            find: Find::default(),
            finder: None,
            origin: 0,
            count: Count::default(),
            swapped: None,
        }
    }
}

impl Seek {
    /// Abre una, o vuelve a ella. Lo elegido en la hoja es lo que se busca.
    pub fn open(&mut self, tool: Tool, sheet: &Pad, t: &dyn Typist) {
        let (text, r) = (sheet.writer.text(), sheet.writer.picked());
        if tool == Tool::Line {
            let line = text.line_at(sheet.writer.head()) + 1;
            self.fields[LINE].load(Text::new(line.to_string()));
        } else if !r.is_empty() && r.len() <= LONG && text.end(r.start) >= r.end {
            self.fields[WHAT].load(Text::new(text.read(r).into_owned()));
        }
        self.tool = Some(tool);
        self.prepare();
        self.take(tool.fields()[0], sheet, t);
    }

    pub fn close(&mut self) {
        (self.tool, self.focus, self.swapped) = (None, None, None);
    }

    /// Pasa a escribir en un campo.
    pub fn enter(&mut self, field: usize, sheet: &Pad) {
        (self.focus, self.origin) = (Some(field), sheet.writer.picked().start);
    }

    /// Lo mismo, con todo elegido para escribir encima.
    fn take(&mut self, field: usize, sheet: &Pad, t: &dyn Typist) {
        self.enter(field, sheet);
        let p = &mut self.fields[field];
        p.pick(0..p.writer.text().len(), t);
    }

    /// Pasa al otro campo, si hay dos.
    pub fn next(&mut self, sheet: &Pad, t: &dyn Typist) {
        let all = self.tool.map_or(&[][..], Tool::fields);
        if let Some(other) = all.iter().find(|f| Some(**f) != self.focus) {
            self.take(*other, sheet, t);
        }
    }

    /// Mira qué hay que buscar. Devuelve si ha cambiado.
    fn prepare(&mut self) -> bool {
        let t = self.fields[WHAT].writer.text();
        let find = Find { what: t.read(0..t.len()).into_owned(), case: self.case, whole: self.whole };
        let is_new = find != self.find;
        if is_new {
            (self.finder, self.find) = (Finder::new(&find), find);
            (self.count, self.swapped) = (Count::default(), None);
        }
        is_new
    }

    /// Ha cambiado lo que hay escrito en los campos, o cómo se busca: si es lo que se busca, va a donde
    /// esté.
    pub fn changed(&mut self, sheet: &mut Pad, t: &dyn Typist) {
        if self.prepare() {
            // La hoja puede haber cambiado desde entonces.
            let at = sheet.writer.text().near(self.origin);
            let to = self.after(sheet.writer.text(), at).unwrap_or(at..at);
            sheet.pick(to, t);
        }
    }

    /// La primera desde un sitio. Tras la última va la primera.
    fn after(&self, t: &Text, at: usize) -> Option<Range<usize>> {
        let f = self.finder.as_ref()?;
        f.first(t, at..t.len()).or_else(|| f.first(t, 0..t.len()))
    }

    fn before(&self, t: &Text, at: usize) -> Option<Range<usize>> {
        let f = self.finder.as_ref()?;
        f.last(t, 0..at).or_else(|| f.last(t, 0..t.len()))
    }

    /// La que sigue, o la de antes.
    pub fn go(&mut self, on: bool, sheet: &mut Pad, t: &dyn Typist) {
        self.swapped = None;
        let (text, r) = (sheet.writer.text(), sheet.writer.picked());
        if let Some(to) = if on { self.after(text, r.end) } else { self.before(text, r.start) } {
            self.origin = to.start;
            sheet.pick(to, t);
        }
    }

    fn with(&self) -> String {
        let t = self.fields[WITH].writer.text();
        t.read(0..t.len()).into_owned()
    }

    /// Cambia la que está elegida y pasa a la que sigue. Si no hay ninguna elegida, solo pasa.
    pub fn swap(&mut self, sheet: &mut Pad, t: &dyn Typist) {
        if self.is_hit(sheet) {
            sheet.put(&self.with(), t);
        }
        self.go(true, sheet, t);
    }

    pub fn swap_all(&mut self, sheet: &mut Pad, t: &dyn Typist) {
        let Some(f) = &self.finder else { return };
        let text = sheet.writer.text();
        let all: Vec<_> = f.all(text, 0..text.len()).collect();
        let n = all.len();
        sheet.change(all, &self.with(), t);
        self.swapped = (n > 0).then(|| (sheet.writer.text().stamp(), n));
    }

    /// Va a la línea que está escrita.
    pub fn to_line(&mut self, sheet: &mut Pad, t: &dyn Typist) {
        let line = self.fields[LINE].writer.text();
        let line = line.read(0..line.len());
        if !line.is_empty() {
            // Si no cabe en un número, es la última.
            let line = line.parse().unwrap_or(usize::MAX).max(1) - 1;
            let at = sheet.writer.text().line(line).start;
            sheet.pick(at..at, t);
        }
        self.close();
    }

    /// Cuenta un poco más. Devuelve si queda.
    pub fn count(&mut self, t: &Text) -> bool {
        let mut c = std::mem::take(&mut self.count);
        if c.stamp != Some(t.stamp()) {
            c = Count { stamp: Some(t.stamp()), ..Count::default() };
        }
        let goes_on = |c: &Count| c.to < t.len() && c.all.len() <= MOST;
        if let Some(f) = self.finder().filter(|_| goes_on(&c)) {
            let (some, next) = f.part(t, c.to..t.near((c.to + PART).min(t.len())));
            c.all.extend(some.iter().map(|m| m.start));
            c.to = next;
        }
        let goes_on = self.finder().is_some() && goes_on(&c);
        self.count = c;
        goes_on
    }

    /// Lo elegido en la hoja es algo de lo que se busca.
    fn is_hit(&self, sheet: &Pad) -> bool {
        self.finder.as_ref().is_some_and(|f| f.is(sheet.writer.text(), sheet.writer.picked()))
    }

    /// Lo que hay que decir de lo que se busca.
    pub fn found(&self, sheet: &Pad) -> Found {
        let (text, all) = (sheet.writer.text(), &self.count.all);
        if self.finder().is_none() {
            return Found::Idle;
        }
        if let Some((_, n)) = self.swapped.filter(|(stamp, _)| *stamp == text.stamp()) {
            return Found::Swapped(n);
        }
        let at = || all.binary_search(&sheet.writer.picked().start).ok().filter(|_| self.is_hit(sheet));
        match all.len() {
            0 if self.count.to < text.len() => Found::Idle,
            0 => Found::None,
            n if n > MOST => Found::Many,
            all => Found::Some { at: at().map(|i| i + 1), all },
        }
    }

    /// Aún no se ha buscado nada.
    pub fn is_idle(&self) -> bool {
        self.finder.is_none()
    }

    /// Lo que hay que marcar en la hoja.
    pub fn finder(&self) -> Option<&Finder> {
        self.finder.as_ref().filter(|_| matches!(self.tool, Some(Tool::Find | Tool::Replace)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page::Shape;
    use crate::page::tests::Tens;
    use crate::text::tests::Dice;

    const T: &Tens = &Tens;

    /// La barra, la hoja y lo que hace falta para escribir en ellas.
    struct Desk {
        s: Seek,
        sheet: Pad,
    }

    impl Desk {
        fn new(t: &str) -> Self {
            let shape = Shape { wide: 200.0, letter: 10.0, high: 200, row: 20, scale: 1.0, wrap: true, font: 0 };
            let mut sheet = Pad::new(Text::new(t.into()), Eol::Crlf);
            sheet.fit(shape);
            let mut s = Seek::default();
            s.fields.iter_mut().for_each(|p| p.fit(Shape { high: 20, wrap: false, ..shape }));
            Self { s, sheet }
        }

        fn open(&mut self, tool: Tool) {
            self.s.open(tool, &self.sheet, T);
        }

        /// Teclea en el campo en el que se esté.
        fn write(&mut self, t: &str) {
            for c in t.chars() {
                self.s.fields[self.s.focus.unwrap()].write(c.encode_utf8(&mut [0; 4]), T);
                self.s.changed(&mut self.sheet, T);
            }
        }

        fn erase(&mut self) {
            self.s.fields[self.s.focus.unwrap()].erase(crate::page::Move::Left, T);
            self.s.changed(&mut self.sheet, T);
        }

        fn go(&mut self, on: bool) -> Range<usize> {
            self.s.go(on, &mut self.sheet, T);
            self.picked()
        }

        fn picked(&self) -> Range<usize> {
            self.sheet.writer.picked()
        }

        fn found(&mut self) -> Found {
            while self.s.count(self.sheet.writer.text()) {}
            self.s.found(&self.sheet)
        }

        fn text(&self) -> String {
            let t = self.sheet.writer.text();
            t.read(0..t.len()).into_owned()
        }

        fn field(&self, i: usize) -> String {
            let t = self.s.fields[i].writer.text();
            t.read(0..t.len()).into_owned()
        }
    }

    fn some(at: usize, all: usize) -> Found {
        Found::Some { at: Some(at), all }
    }

    #[test]
    fn busca_segun_se_escribe() {
        let mut d = Desk::new("uno dos uno DOS tres dos");
        d.open(Tool::Find);
        assert_eq!((d.found(), d.picked()), (Found::Idle, 0..0));
        d.write("d");
        assert_eq!(d.picked(), 4..5);
        d.write("os");
        assert_eq!((d.picked(), d.found()), (4..7, some(1, 3)));
        assert_eq!((d.go(true), d.found()), (12..15, some(2, 3)));
        // Tras la última, la primera, y al revés.
        assert_eq!((d.go(true), d.go(true), d.go(false), d.go(false)), (21..24, 4..7, 21..24, 12..15));
        // Desde donde se estaba, y no desde el principio.
        d.write(" ");
        assert_eq!((d.picked(), d.found()), (12..16, some(2, 2)));
        // Si no está, el cursor se queda donde estaba.
        d.write("x");
        assert_eq!((d.picked(), d.found()), (12..12, Found::None));
        assert_eq!(d.go(true), 12..12);
        d.erase();
        assert_eq!(d.picked(), 12..16);
        // Con mayúsculas y minúsculas.
        d.erase();
        d.s.case = true;
        d.s.changed(&mut d.sheet, T);
        assert_eq!((d.picked(), d.found()), (21..24, some(2, 2)));
        d.s.whole = true;
        for _ in 0..2 {
            d.erase();
        }
        assert_eq!(d.found(), Found::None, "«d» no es una palabra");
        // Sin nada que buscar no se elige nada.
        d.erase();
        assert_eq!((d.picked(), d.found()), (12..12, Found::Idle));
        assert_eq!(d.go(true), 12..12);
    }

    #[test]
    fn se_sigue_buscando_aunque_la_hoja_haya_encogido() {
        let mut d = Desk::new("uno dos uno dos");
        d.sheet.pick(15..15, T);
        d.open(Tool::Find);
        d.write("do");
        d.sheet.pick(0..15, T);
        d.sheet.write("dos", T);
        // Cambiar cómo se busca no pasa por el campo, y lo de la otra vez ya no existe.
        d.s.whole = true;
        d.s.changed(&mut d.sheet, T);
        assert_eq!(d.picked(), 3..3);
        d.write("s");
        assert_eq!(d.picked(), 0..3);
        // O cae a mitad de una letra.
        let mut d = Desk::new("abñ");
        d.sheet.pick(1..1, T);
        d.open(Tool::Find);
        d.write("ñ");
        d.sheet.pick(0..4, T);
        d.sheet.write("ñb", T);
        d.s.case = true;
        d.s.changed(&mut d.sheet, T);
        assert_eq!(d.picked(), 0..2);
    }

    #[test]
    fn lo_elegido_es_lo_que_se_busca() {
        let mut d = Desk::new("uno dos\r\nuno dos");
        d.sheet.pick(4..7, T);
        d.open(Tool::Find);
        assert_eq!((d.field(WHAT), d.s.focus, d.found()), ("dos".into(), Some(WHAT), some(1, 2)));
        assert_eq!(d.s.fields[WHAT].writer.picked(), 0..3, "para escribir encima");
        assert_eq!(d.picked(), 4..7, "abrirla no mueve nada");
        // De varias líneas, no: se queda lo de antes.
        d.sheet.pick(4..12, T);
        d.open(Tool::Replace);
        assert_eq!((d.field(WHAT), d.s.tool), ("dos".into(), Some(Tool::Replace)));
        // Algo muy largo, tampoco. Y si lo elegido solo empieza igual, no es una de ellas.
        d.sheet.pick(4..5, T);
        assert_eq!(d.found(), Found::Some { at: None, all: 2 });
        let mut long = Desk::new(&"a".repeat(LONG + 1));
        long.sheet.pick(0..LONG + 1, T);
        long.open(Tool::Find);
        assert_eq!(long.field(WHAT), "");
        long.sheet.pick(0..LONG, T);
        long.open(Tool::Find);
        assert_eq!(long.field(WHAT).len(), LONG);
        // Al cerrarla ya no se marca nada, pero se puede seguir buscando lo mismo.
        assert!(d.s.finder().is_some());
        d.s.close();
        assert!(d.s.finder().is_none() && d.s.tool.is_none() && d.s.focus.is_none());
        assert_eq!((d.go(true), d.go(true)), (13..16, 4..7));
        // Y al abrirla, lo que se buscaba sigue ahí.
        d.sheet.pick(0..0, T);
        d.open(Tool::Find);
        assert_eq!((d.field(WHAT), d.picked()), ("dos".into(), 0..0));
    }

    #[test]
    fn reemplaza_de_una_en_una_y_todas() {
        let mut d = Desk::new("uno dos uno dos dos");
        d.open(Tool::Replace);
        d.write("dos");
        d.s.next(&d.sheet, T);
        assert_eq!(d.s.focus, Some(WITH));
        d.write("2");
        assert_eq!(d.picked(), 4..7, "escribir por qué se cambia no busca nada");
        d.s.swap(&mut d.sheet, T);
        assert_eq!((d.text(), d.picked()), ("uno 2 uno dos dos".into(), 10..13));
        // Si no está elegida, primero la enseña.
        d.sheet.pick(0..3, T);
        d.s.swap(&mut d.sheet, T);
        assert_eq!((d.text(), d.picked()), ("uno 2 uno dos dos".into(), 10..13));
        d.s.swap_all(&mut d.sheet, T);
        assert_eq!((d.text(), d.found()), ("uno 2 uno 2 2".into(), Found::Swapped(2)));
        // Se dice hasta que se haga otra cosa.
        let swap = |d: &mut Desk| {
            d.sheet.undo(T);
            d.s.swap_all(&mut d.sheet, T);
            assert_eq!(d.found(), Found::Swapped(2));
        };
        d.go(true);
        assert_eq!(d.found(), Found::None);
        swap(&mut d);
        d.s.close();
        d.open(Tool::Replace);
        assert_eq!(d.found(), Found::None);
        swap(&mut d);
        d.write("u");
        assert!(matches!(d.found(), Found::Some { at: Some(_), all: 2 }));
        d.s.next(&d.sheet, T);
        d.s.next(&d.sheet, T);
        d.write("dos");
        d.s.next(&d.sheet, T);
        d.sheet.undo(T);
        assert_eq!(d.text(), "uno 2 uno dos dos");
        assert!(matches!(d.found(), Found::Some { all: 2, .. }), "lo que se dijo ya no vale");
        // Si no hay ninguna, no se cambia nada ni hay nada que deshacer.
        d.sheet.undo(T);
        d.s.next(&d.sheet, T);
        assert_eq!(d.s.focus, Some(WHAT));
        d.write("cinco");
        d.s.swap_all(&mut d.sheet, T);
        d.s.swap(&mut d.sheet, T);
        assert_eq!(
            (d.text(), d.found(), d.sheet.writer.can_undo()),
            ("uno dos uno dos dos".into(), Found::None, false)
        );
        // La nueva puede contener la vieja: no se cambia dos veces.
        d.open(Tool::Replace);
        d.write("dos");
        d.s.next(&d.sheet, T);
        d.write("dosdos");
        d.sheet.pick(4..7, T);
        d.s.swap(&mut d.sheet, T);
        assert_eq!((d.text(), d.picked()), ("uno dosdos uno dos dos".into(), 15..18));
    }

    #[test]
    fn va_a_una_linea() {
        let mut d = Desk::new("a\r\nb\r\nccc\r\nd");
        d.sheet.pick(4..4, T);
        d.open(Tool::Line);
        assert_eq!((d.field(LINE), d.s.focus, d.s.finder().is_none()), ("2".into(), Some(LINE), true));
        d.write("3");
        assert_eq!(d.picked(), 4..4, "hasta que no se diga, no se mueve");
        d.s.to_line(&mut d.sheet, T);
        assert_eq!((d.picked(), d.s.tool), (6..6, None));
        for (line, at) in [("0", 0), ("99999999999999999999999", 11), ("1", 0), ("", 0)] {
            d.open(Tool::Line);
            d.erase();
            d.write(line);
            d.s.to_line(&mut d.sheet, T);
            assert_eq!(d.picked(), at..at, "{line}");
        }
        // Solo admite cifras, y un campo, una sola línea.
        assert_eq!((super::only(LINE, "1a.2\n"), super::only(LINE, "x")), ("12".into(), "".into()));
        assert_eq!((super::only(WHAT, "uno dos\r\ntres"), super::only(WITH, "\n")), ("uno dos".into(), "".into()));
    }

    #[test]
    fn hasta_mirarlo_todo_no_dice_que_no_esta() {
        let mut d = Desk::new(&"b".repeat(3 * PART));
        d.open(Tool::Find);
        d.write("a");
        let seen: Vec<_> = (0..4).map(|_| (d.s.found(&d.sheet), d.s.count(d.sheet.writer.text()))).collect();
        assert_eq!(seen, [(Found::Idle, true), (Found::Idle, true), (Found::Idle, false), (Found::None, false)]);
    }

    #[test]
    fn cuenta_poco_a_poco_y_cuenta_bien() {
        for seed in 1..=300 {
            let mut d = Dice::new(seed);
            let t: String = (0..d.below(120)).map(|_| ["a", "b", " ", "\r\n", "ab"][d.below(5)]).collect();
            let mut k = Desk::new(&t);
            k.open(Tool::Find);
            k.write(["a", "ab", "b a"][d.below(3)]);
            let all: Vec<_> = Finder::new(&k.s.find).unwrap().all(&Text::new(t.clone()), 0..t.len()).collect();
            let good = match all.len() {
                0 => Found::None,
                n if n > MOST => Found::Many,
                n => Found::Some { at: all.iter().position(|r| *r == k.picked()).map(|i| i + 1), all: n },
            };
            assert_eq!(k.found(), good, "{t:?}");
            assert!(k.s.count.all.len() <= MOST + PART);
            // Al cambiar el texto se vuelve a contar, pero solo entonces, y de poco en poco.
            assert!(!k.s.count(k.sheet.writer.text()));
            k.sheet.writer.pick(0..0);
            k.sheet.write("ab ", T);
            let mut turns = 1;
            while k.s.count(k.sheet.writer.text()) {
                turns += 1;
            }
            assert!(turns > t.len() / (PART + 4) || k.found() == Found::Many, "{turns}");
            let more = Finder::new(&k.s.find).unwrap().all(k.sheet.writer.text(), 0..t.len() + 3).count();
            let got = match k.found() {
                Found::None => 0,
                Found::Some { all, .. } => all,
                Found::Many => more.max(MOST + 1),
                f => panic!("{f:?}"),
            };
            assert_eq!(got, more);
        }
    }
}
