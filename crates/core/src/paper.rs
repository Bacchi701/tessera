//! Lo que se escribe, en papel: cómo son las hojas, qué va arriba y abajo de cada una y qué renglones caben.
//!
//! Todo se mide en partes de pulgada, siempre las mismas: el reparto no cambia de una impresora a otra.

use crate::geom::Rect;
use crate::page::{Piece, Typist};
use crate::text::Text;
use serde::{Deserialize, Serialize};
use std::ops::Range;

/// El margen más ancho que se admite, en milímetros.
const WIDEST: f32 = 200.0;
/// En cuántas partes se divide una pulgada.
pub const INCH: i32 = 600;
/// Con menos sitio que esto no se imprime nada que se pueda leer.
const LEAST: i32 = INCH;

/// Cómo son las hojas.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Paper {
    /// El número que le da Windows a ese papel. Cero, el que tenga puesto la impresora.
    pub kind: i16,
    /// Tumbado.
    pub wide: bool,
    /// Los márgenes en milímetros: a la izquierda, arriba, a la derecha y abajo.
    pub margins: [f32; 4],
    /// Lo que va arriba y abajo de cada hoja, con las claves de [`line`].
    pub header: String,
    pub footer: String,
}

impl Default for Paper {
    fn default() -> Self {
        Self { kind: 0, wide: false, margins: [20.0, 25.0, 20.0, 25.0], header: "&f".into(), footer: "&p".into() }
    }
}

/// Dónde va cada cosa en una hoja, desde su esquina.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sheet {
    /// El hueco del texto y cuántos renglones enteros caben.
    pub text: Rect,
    pub rows: usize,
    /// A qué altura empieza lo que va arriba y lo que va abajo, si se pone.
    pub header: Option<i32>,
    pub footer: Option<i32>,
}

impl Paper {
    /// Lo mismo con todo en su sitio.
    pub fn tidy(mut self) -> Self {
        self.kind = self.kind.max(0);
        for (m, usual) in self.margins.iter_mut().zip(Self::default().margins) {
            *m = if m.is_nan() { usual } else { m.clamp(0.0, WIDEST) };
        }
        self
    }

    /// Una hoja de ese tamaño, en la que la impresora solo llega a `free`, con renglones de esa altura.
    pub fn sheet(&self, size: (i32, i32), free: Rect, row: i32) -> Sheet {
        let [left, top, right, bottom] = self.margins.map(|mm| (mm / 25.4 * INCH as f32).round() as i32);
        // Si los márgenes no dejan sitio, en esa dirección no se les hace caso.
        let span = |near: i32, far: i32, free: (i32, i32)| {
            let (a, b) = (near.max(free.0), far.min(free.1));
            if b - a < LEAST { free } else { (a, b) }
        };
        let (x, right) = span(left, size.0 - right, (free.x, free.right()));
        let (y, bottom) = span(top, size.1 - bottom, (free.y, free.bottom()));
        // Lo que se pone arriba y abajo va con un renglón en blanco, si aún queda para el texto.
        let (all, is_set) = ((bottom - y) / row, |t: &str| !t.trim().is_empty());
        let mut own = [is_set(&self.header), is_set(&self.footer)];
        if all <= 2 * own.iter().filter(|is| **is).count() as i32 {
            own = [false; 2];
        }
        let [up, down] = own.map(|is| if is { 2 * row } else { 0 });
        let text = Rect::new(x, y + up, (right - x).max(1), bottom - y - up - down);
        Sheet {
            text,
            rows: (text.h / row).max(1) as usize,
            header: own[0].then_some(y),
            footer: own[1].then_some(bottom - row),
        }
    }
}

/// Lo que se puede decir de lo que se imprime.
#[derive(Clone, Copy, Debug, Default)]
pub struct About<'a> {
    pub name: &'a str,
    pub date: &'a str,
    pub time: &'a str,
}

/// Lo que va arriba o abajo de una hoja: a la izquierda, en el centro y a la derecha. Sus claves son las de
/// siempre: `&f` es el nombre; `&p`, el número de la hoja; `&d` y `&t`, el día y la hora; `&l`, `&c` y `&r`
/// dicen hacia dónde va lo que sigue, que si no es el centro; y `&&` es ese mismo signo.
pub fn line(text: &str, about: &About, sheet: usize) -> [String; 3] {
    let (mut out, mut side) = (<[String; 3]>::default(), 1);
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        let key = if c == '&' { chars.clone().next() } else { None };
        match key.map(|k| k.to_ascii_lowercase()) {
            Some('l') => side = 0,
            Some('c') => side = 1,
            Some('r') => side = 2,
            Some('f') => out[side] += about.name,
            Some('d') => out[side] += about.date,
            Some('t') => out[side] += about.time,
            Some('p') => out[side] += &sheet.to_string(),
            Some('&') => out[side].push('&'),
            _ => {
                out[side].push(c);
                continue;
            }
        }
        chars.next();
    }
    out
}

/// Unos renglones de un trozo de texto.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Strip {
    pub at: Range<usize>,
    pub rows: Range<usize>,
    /// En qué renglón de la hoja va el primero.
    pub to: usize,
}

/// Un texto repartido en hojas. Siempre hay una, aunque no haya nada escrito.
pub struct Sheets<'a> {
    text: &'a Text,
    typist: &'a dyn Typist,
    wide: f32,
    rows: usize,
    /// Por dónde sigue: el trozo y el primero de sus renglones que falta.
    next: Option<(Piece, usize)>,
}

impl<'a> Sheets<'a> {
    /// En hojas de tantos renglones, de esa anchura en puntos.
    pub fn new(text: &'a Text, typist: &'a dyn Typist, wide: f32, rows: usize) -> Self {
        Self { text, typist, wide, rows, next: Some((Piece::over(text, 0), 0)) }
    }
}

impl Iterator for Sheets<'_> {
    type Item = Vec<Strip>;

    fn next(&mut self) -> Option<Vec<Strip>> {
        let ((mut piece, mut from), mut sheet, mut used) = (self.next.take()?, vec![], 0);
        while used < self.rows {
            let all = self.typist.lay(&self.text.read(piece.at.clone()), Some(self.wide)).rows();
            let rows = from..all.min(from + self.rows - used);
            sheet.push(Strip { at: piece.at.clone(), rows: rows.clone(), to: used });
            used += rows.len();
            if rows.end < all {
                self.next = Some((piece, rows.end));
                return Some(sheet);
            }
            let Some(below) = piece.below(self.text) else { return Some(sheet) };
            (piece, from) = (below, 0);
        }
        // El salto con el que acaba un texto no pide otra hoja.
        let is_over = piece.at.is_empty() && piece.below(self.text).is_none();
        self.next = (!is_over).then_some((piece, 0));
        Some(sheet)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page::tests::Tens;
    use crate::text::tests::Dice;

    fn say(text: &str) -> [String; 3] {
        line(text, &About { name: "A&B.txt", date: "28/12/2026", time: "21:30" }, 7)
    }

    #[test]
    fn las_claves_de_arriba_y_de_abajo() {
        assert_eq!(say(""), ["", "", ""]);
        assert_eq!(say("Informe"), ["", "Informe", ""]);
        assert_eq!(say("&f"), ["", "A&B.txt", ""], "el nombre no lleva claves");
        assert_eq!(say("Página &p"), ["", "Página 7", ""]);
        assert_eq!(say("&l&d &t&cHoja &p&r&f"), ["28/12/2026 21:30", "Hoja 7", "A&B.txt"]);
        // Da igual en mayúsculas, y varias veces en el mismo lado van seguidas.
        assert_eq!(say("&LUno&RDos&LTres&P"), ["UnoTres7", "", "Dos"]);
        assert_eq!(say("I&&D"), ["", "I&D", ""]);
        // Lo que no es una clave se queda como está.
        assert_eq!(say("a & b &x &"), ["", "a & b &x &", ""]);
        assert_eq!(say("&ñ&&&"), ["", "&ñ&&", ""]);
    }

    /// Una hoja A4 en partes de pulgada, y lo que deja libre casi cualquier impresora.
    const A4: (i32, i32) = (4961, 7016);
    const FREE: Rect = Rect { x: 100, y: 100, w: 4761, h: 6816 };

    fn bare() -> Paper {
        Paper { header: String::new(), footer: String::new(), ..Paper::default() }
    }

    #[test]
    fn el_texto_va_entre_los_margenes() {
        // 20 mm son 472 partes, y 25 mm, 591.
        let s = bare().sheet(A4, FREE, 100);
        assert_eq!((s.text, s.rows), (Rect::new(472, 591, 4961 - 2 * 472, 5834), 58));
        assert_eq!((s.header, s.footer), (None, None));
        let s = Paper { margins: [10.0, 20.0, 30.0, 40.0], ..bare() }.sheet(A4, FREE, 100);
        assert_eq!(s.text, Rect::new(236, 472, 4961 - 236 - 709, 7016 - 472 - 945));
        // La impresora no llega a la orilla de la hoja.
        let s = Paper { margins: [0.0; 4], ..bare() }.sheet(A4, FREE, 100);
        assert_eq!((s.text, s.rows), (FREE, 68));
    }

    #[test]
    fn lo_de_arriba_y_lo_de_abajo_van_en_sus_renglones() {
        // Cada uno con otro en blanco, entre los márgenes.
        let s = Paper::default().sheet(A4, FREE, 100);
        assert_eq!((s.header, s.footer), (Some(591), Some(591 + 5834 - 100)));
        assert_eq!((s.text.y, s.rows), (591 + 200, 54));
        assert!(s.text.y + s.rows as i32 * 100 + 100 <= s.footer.unwrap());
        let s = Paper { footer: String::new(), ..Paper::default() }.sheet(A4, FREE, 100);
        assert_eq!((s.header, s.footer, s.rows), (Some(591), None, 56));
        let s = Paper { header: String::new(), ..Paper::default() }.sheet(A4, FREE, 100);
        assert_eq!((s.header, s.footer, s.text.y, s.rows), (None, Some(6325), 591, 56));
        // Solo con espacios no hay nada que poner.
        assert_eq!(Paper { header: "  ".into(), ..Paper::default() }.sheet(A4, FREE, 100).header, None);
    }

    #[test]
    fn si_los_margenes_no_dejan_sitio_no_se_les_hace_caso() {
        // A lo ancho no queda ni una pulgada; a lo alto, sí.
        let s = Paper { margins: [100.0, 25.0, 100.0, 25.0], ..bare() }.sheet(A4, FREE, 100);
        assert_eq!((s.text.x, s.text.w), (FREE.x, FREE.w));
        assert_eq!((s.text.y, s.rows), (591, 58));
        let s = Paper { margins: [20.0, 200.0, 20.0, 200.0], ..bare() }.sheet(A4, FREE, 100);
        assert_eq!((s.text.y, s.text.h, s.text.x), (FREE.y, FREE.h, 472));
        // Ni si la letra es tan grande que no cabe otra cosa que el texto.
        let s = Paper::default().sheet(A4, FREE, 1100);
        assert_eq!((s.header, s.footer, s.rows), (Some(591), Some(591 + 5834 - 1100), 1));
        let s = Paper::default().sheet(A4, FREE, 1400);
        assert_eq!((s.header, s.footer, s.rows), (None, None, 4));
        let s = Paper::default().sheet(A4, FREE, 9000);
        assert_eq!((s.header, s.footer, s.rows), (None, None, 1));
        // Una impresora que no dice nada.
        let s = Paper::default().sheet((0, 0), Rect::default(), 100);
        assert_eq!((s.text.w, s.rows), (1, 1));
    }

    /// Lo que dice cada renglón de cada hoja, y en cuál va.
    fn spread(t: &str, wide: f32, rows: usize) -> Vec<Vec<(usize, String)>> {
        let text = Text::new(t.to_owned());
        let said = |s: &Strip| {
            let own = text.read(s.at.clone());
            let laid = Tens.lay(&own, Some(wide));
            assert!(!s.rows.is_empty() && s.rows.end <= laid.rows(), "{s:?}");
            s.rows.clone().map(|r| (s.to + r - s.rows.start, own[laid.row(r)].to_owned())).collect::<Vec<_>>()
        };
        Sheets::new(&text, &Tens, wide, rows).map(|s| s.iter().flat_map(said).collect()).collect()
    }

    fn words(all: &[(usize, String)]) -> Vec<(usize, &str)> {
        all.iter().map(|(n, t)| (*n, t.as_str())).collect()
    }

    #[test]
    fn cada_renglon_va_en_su_hoja() {
        let all = spread("uno\r\ndos\r\n\r\ncuatro\r\ncinco", 100.0, 2);
        assert_eq!(all.len(), 3);
        assert_eq!(words(&all[0]), [(0, "uno"), (1, "dos")]);
        assert_eq!(words(&all[1]), [(0, ""), (1, "cuatro")]);
        assert_eq!(words(&all[2]), [(0, "cinco")]);
        // Una línea larga sigue en la hoja que haga falta.
        let all = spread("una frase bastante larga\nfin", 60.0, 3);
        assert_eq!(words(&all[0]), [(0, "una "), (1, "frase "), (2, "bastan")]);
        assert_eq!(words(&all[1]), [(0, "te "), (1, "larga"), (2, "fin")]);
        assert_eq!(all.len(), 2);
    }

    #[test]
    fn siempre_hay_una_hoja_y_ninguna_en_blanco_de_mas() {
        assert_eq!(spread("", 100.0, 2), [vec![(0, String::new())]]);
        // El salto del final no pide otra hoja.
        let all = spread("uno\ndos\n", 100.0, 2);
        assert_eq!(all.len(), 1);
        assert_eq!(words(&all[0]), [(0, "uno"), (1, "dos")]);
        // Si se han dejado renglones en blanco, sí.
        assert_eq!(spread("uno\ndos\n\n", 100.0, 2).len(), 2);
        assert_eq!(spread("uno\n", 100.0, 2), [vec![(0, "uno".to_owned()), (1, String::new())]]);
    }

    /// Comparado con hacer primero todos los renglones y luego cortar.
    #[test]
    fn al_azar_no_falta_ni_se_repite_ningun_renglon() {
        for seed in 0..300 {
            let mut dice = Dice::new(seed);
            let mut t = String::new();
            for _ in 0..dice.below(200) {
                t.push_str(["a", "bc ", "def", "\t", "中", "e\u{301}", "\n", "\r\n", "\r", " "][dice.below(10)]);
            }
            let (wide, rows) = ((3 + dice.below(12)) as f32 * 10.0, 1 + dice.below(6));
            let all = spread(&t, wide, rows);
            let text = Text::new(t.clone());
            let mut whole = vec![];
            let mut at = Some(Piece::over(&text, 0));
            while let Some(p) = at {
                let own = text.read(p.at.clone());
                let laid = Tens.lay(&own, Some(wide));
                whole.extend((0..laid.rows()).map(|r| own[laid.row(r)].to_owned()));
                at = p.below(&text);
            }
            if whole.len() > 1 && whole.len() % rows == 1 % rows && whole.last().unwrap().is_empty() {
                whole.pop();
            }
            let want: Vec<Vec<_>> = whole.chunks(rows).map(|c| c.iter().cloned().enumerate().collect()).collect();
            assert_eq!(all, want, "semilla {seed}: {t:?} en {wide} y {rows}");
        }
    }
}
