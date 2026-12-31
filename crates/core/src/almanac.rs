//! La página de fechas de la calculadora: lo que se va a contar, lo que se escribe en ella y lo que
//! sale. Las cuentas están en [`crate::dates`], y cómo se ve, en [`crate::calc_view`].

use crate::calc::Marks;
use crate::dates::Date;

/// Lo que se está cambiando.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Field {
    #[default]
    From,
    To,
    Years,
    Months,
    Days,
}

/// En qué orden se escriben las fechas en este equipo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Order {
    #[default]
    DayMonthYear,
    MonthDayYear,
    YearMonthDay,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Lo que hay entre dos fechas.
    Between,
    /// Sumarle algo a una, o restárselo.
    Adding {
        minus: bool,
    },
    Field(Field),
    Next(bool),
    Day(Date),
    Today,
    /// Días para una fecha, y de uno en uno para lo demás.
    Step(Field, i32),
    /// La fecha, tantos meses después.
    Leap(i32),
    /// Solo el calendario.
    Turn(i32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Dates {
    pub adding: bool,
    pub minus: bool,
    pub from: Date,
    pub to: Date,
    /// Años, meses y días.
    pub count: [u32; 3],
    pub field: Field,
    /// El día 1 del mes que enseña el calendario.
    pub month: Date,
    /// Lo que se va escribiendo.
    pub typing: String,
    pub today: Date,
    order: Order,
}

/// Lo más que se suma de cada cosa, como en la de Windows.
const MOST: u32 = 999;

impl Order {
    /// Según lo que va primero en cómo escribe las fechas Windows: dd-MM-yyyy.
    pub fn of(format: &str) -> Order {
        match format.chars().find(|c| matches!(c, 'd' | 'M' | 'y')) {
            Some('M') => Order::MonthDayYear,
            Some('y') => Order::YearMonthDay,
            _ => Order::DayMonthYear,
        }
    }
}

/// Las partes de una fecha escrita con números, con algo que las separe o sin nada.
fn parts(text: &str, order: Order) -> Vec<&str> {
    let text = text.trim_matches(|c: char| !c.is_ascii_digit());
    if text.len() == 8 && text.bytes().all(|b| b.is_ascii_digit()) {
        let (a, b) = if order == Order::YearMonthDay { (4, 6) } else { (2, 4) };
        return vec![&text[..a], &text[a..b], &text[b..]];
    }
    text.split(|c: char| !c.is_ascii_digit()).collect()
}

/// Lleva el año con sus cuatro cifras: no hace falta esperar a más.
fn is_whole(text: &str, order: Order) -> bool {
    let parts = parts(text, order);
    parts.len() == 3 && (parts[2].len() == 4 || parts[0].len() == 4 && parts[2].len() == 2)
}

/// Una fecha escrita con números: 27/12/2026, 27-12-26, 27122026 o 27/12.
fn read(text: &str, order: Order, today: Date) -> Option<Date> {
    let parts = parts(text, order);
    let number = |t: &str| if t.len() <= 4 { t.parse::<u32>().ok() } else { None };
    let year = |t: &str| {
        let n = number(t)? as i32;
        // Sin el siglo es el que lo deja más cerca, hasta veinte años después de hoy.
        let near = today.year - today.year % 100 + n;
        Some(if t.len() > 2 { n } else { near - if near > today.year + 20 { 100 } else { 0 } })
    };
    let (year, month, day) = match parts[..] {
        [y, m, d] if y.len() == 4 || order == Order::YearMonthDay => (year(y)?, m, d),
        [m, d, y] if order == Order::MonthDayYear => (year(y)?, m, d),
        [d, m, y] => (year(y)?, m, d),
        [d, m] if order == Order::DayMonthYear => (today.year, m, d),
        [m, d] => (today.year, m, d),
        _ => return None,
    };
    Date::new(year, number(month)?, number(day)?)
}

impl Dates {
    pub fn new(today: Date, order: Order) -> Dates {
        Dates {
            adding: false,
            minus: false,
            from: today,
            to: today,
            count: [0; 3],
            field: Field::From,
            month: Date { day: 1, ..today },
            typing: String::new(),
            today,
            order,
        }
    }

    /// La fecha que se está cambiando, que es la que se ve en el calendario.
    pub fn date(&self) -> Date {
        if self.field == Field::To { self.to } else { self.from }
    }

    fn set(&mut self, date: Date) {
        if self.field == Field::To {
            self.to = date;
        } else {
            self.from = date;
        }
        self.month = Date { day: 1, ..date };
    }

    /// Cuál de los tres números se está cambiando.
    fn counted(&self) -> Option<usize> {
        match self.field {
            Field::Years => Some(0),
            Field::Months => Some(1),
            Field::Days => Some(2),
            Field::From | Field::To => None,
        }
    }

    /// Los campos que se ven, en orden.
    fn fields(&self) -> &'static [Field] {
        use Field::*;
        if self.adding { &[From, Years, Months, Days] } else { &[From, To] }
    }

    fn focus(&mut self, field: Field) {
        self.field = field;
        self.month = Date { day: 1, ..self.date() };
    }

    /// Da por bueno lo que se estaba escribiendo, si se entiende.
    pub fn settle(&mut self) {
        let typing = std::mem::take(&mut self.typing);
        if self.counted().is_none()
            && let Some(date) = read(&typing, self.order, self.today)
        {
            self.set(date);
        }
    }

    pub fn act(&mut self, act: Act) {
        self.settle();
        match act {
            Act::Between | Act::Adding { .. } => {
                let adding = act != Act::Between;
                if let Act::Adding { minus } = act {
                    self.minus = minus;
                }
                if std::mem::replace(&mut self.adding, adding) != adding {
                    self.focus(Field::From);
                }
            }
            Act::Field(f) => self.focus(f),
            Act::Next(back) => {
                let all = self.fields();
                let at = all.iter().position(|f| *f == self.field).unwrap_or(0);
                self.focus(all[(at + if back { all.len() - 1 } else { 1 }) % all.len()]);
            }
            Act::Day(date) => {
                if self.counted().is_some() {
                    self.field = Field::From;
                }
                self.set(date);
            }
            Act::Today => self.act(Act::Day(self.today)),
            Act::Step(field, n) => {
                self.focus(field);
                match self.counted() {
                    Some(i) => self.count[i] = self.count[i].saturating_add_signed(n).min(MOST),
                    None => self.set(self.date().after(0, 0, n.into()).unwrap_or(self.date())),
                }
            }
            Act::Leap(n) => self.set(self.date().after(0, n.into(), 0).unwrap_or(self.date())),
            Act::Turn(n) => self.month = self.month.after(0, n.into(), 0).unwrap_or(self.month),
        }
    }

    /// Un carácter del teclado. Falso si ahí no va.
    pub fn typed(&mut self, c: char) -> bool {
        if let Some(i) = self.counted() {
            if !c.is_ascii_digit() || self.typing.len() >= 3 {
                return false;
            }
            self.typing.push(c);
            self.count[i] = self.typing.parse().unwrap_or(0);
            return true;
        }
        let apart = matches!(c, '/' | '-' | '.' | ' ') && self.typing.ends_with(|c: char| c.is_ascii_digit());
        if !c.is_ascii_digit() && !apart || self.typing.len() >= 10 || is_whole(&self.typing, self.order) {
            return false;
        }
        self.typing.push(c);
        self.follow();
        true
    }

    /// Pone una fecha copiada de otro sitio. Falso si no lo es.
    pub fn paste(&mut self, text: &str) -> bool {
        let date = read(text, self.order, self.today);
        if let Some(date) = date {
            self.act(Act::Day(date));
        }
        date.is_some()
    }

    /// Borra lo último que se ha escrito, o lo último de lo que hay.
    pub fn back(&mut self) {
        if self.typing.is_empty() {
            self.typing = self.counted().map_or_else(|| self.short(self.date()), |i| self.count[i].to_string());
        }
        self.typing.pop();
        match self.counted() {
            Some(i) => self.count[i] = self.typing.parse().unwrap_or(0),
            None => self.follow(),
        }
    }

    /// La fecha se cambia en cuanto está escrita entera.
    fn follow(&mut self) {
        if is_whole(&self.typing, self.order)
            && let Some(date) = read(&self.typing, self.order, self.today)
        {
            self.set(date);
        }
    }

    /// Una fecha con números, como se escribe aquí.
    pub fn short(&self, date: Date) -> String {
        let Date { year, month, day } = date;
        match self.order {
            Order::DayMonthYear => format!("{day}/{month}/{year:04}"),
            Order::MonthDayYear => format!("{month}/{day}/{year:04}"),
            Order::YearMonthDay => format!("{year:04}/{month}/{day}"),
        }
    }

    /// La fecha que da sumar o restar lo que se ha puesto.
    pub fn sum(&self) -> Option<Date> {
        let [years, months, days] = self.count.map(i64::from);
        if self.minus { self.from.before(years, months, days) } else { self.from.after(years, months, days) }
    }

    /// Lo que sale, y si hace falta, lo mismo en días.
    pub fn answer(&self, marks: Marks, spanish: bool) -> (String, String) {
        if self.adding {
            let none = if spanish { "Se sale del calendario" } else { "Out of the calendar" };
            return (self.sum().map_or(none.into(), |d| d.text(spanish)), String::new());
        }
        let span = self.from.span(self.to);
        let days = || format!("{} {}", marks.dress(&span.total.to_string()), if spanish { "días" } else { "days" });
        (span.text(spanish), if span.total == span.days { String::new() } else { days() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ES: Marks = Marks { point: ',', group: Some('.') };
    const EN: Marks = Marks { point: '.', group: Some(',') };

    fn d(text: &str) -> Date {
        read(text, Order::YearMonthDay, day(2026, 12, 27)).unwrap_or_else(|| panic!("no existe el {text}"))
    }

    fn day(year: i32, month: u32, day: u32) -> Date {
        Date::new(year, month, day).unwrap()
    }

    fn page() -> Dates {
        Dates::new(day(2026, 12, 27), Order::DayMonthYear)
    }

    fn typed(p: &mut Dates, text: &str) {
        for c in text.chars() {
            assert!(p.typed(c), "«{c}» de «{text}»");
        }
    }

    #[test]
    fn se_escriben_como_en_cada_pais() {
        use Order::*;
        let today = day(2026, 12, 27);
        for (text, order, want) in [
            ("27/12/1987", DayMonthYear, Some((1987, 12, 27))),
            ("5-3-2024", DayMonthYear, Some((2024, 3, 5))),
            ("5 3 2024", MonthDayYear, Some((2024, 5, 3))),
            ("27121987", DayMonthYear, Some((1987, 12, 27))),
            ("12271987", MonthDayYear, Some((1987, 12, 27))),
            ("19871227", YearMonthDay, Some((1987, 12, 27))),
            // Con el año delante se entiende en todas partes.
            ("1987-12-27", MonthDayYear, Some((1987, 12, 27))),
            // Sin el siglo, el que esté más cerca; sin el año, el de hoy.
            ("1/2/30", DayMonthYear, Some((2030, 2, 1))),
            ("1/2/87", DayMonthYear, Some((1987, 2, 1))),
            ("1/2", DayMonthYear, Some((2026, 2, 1))),
            ("2/1", YearMonthDay, Some((2026, 2, 1))),
            ("29/2/2023", DayMonthYear, None),
            ("27/12/", DayMonthYear, Some((2026, 12, 27))),
            ("27/12/", MonthDayYear, None),
            ("27", DayMonthYear, None),
            ("", DayMonthYear, None),
            ("1/2/3/4", DayMonthYear, None),
            ("99999999999", DayMonthYear, None),
        ] {
            assert_eq!(read(text, order, today), want.map(|(y, m, d)| day(y, m, d)), "{text}");
        }
        for (format, order) in
            [("dd-MM-yyyy", DayMonthYear), ("M/d/yyyy", MonthDayYear), ("yyyy-MM-dd", YearMonthDay), ("", DayMonthYear)]
        {
            assert_eq!(Order::of(format), order, "{format}");
        }
    }

    #[test]
    fn se_elige_en_el_calendario_o_se_escribe() {
        let mut p = page();
        assert_eq!((p.from, p.to, p.month, p.field), (d("2026-12-27"), d("2026-12-27"), d("2026-12-1"), Field::From));
        p.act(Act::Day(d("2026-12-5")));
        assert_eq!((p.from, p.to), (d("2026-12-5"), d("2026-12-27")));
        // Pasar de mes solo mueve el calendario.
        p.act(Act::Turn(1));
        p.act(Act::Turn(1));
        assert_eq!((p.from, p.month), (d("2026-12-5"), d("2027-2-1")));
        // Al ir a la otra, el calendario enseña su mes.
        p.act(Act::Field(Field::To));
        assert_eq!(p.month, d("2026-12-1"));
        // Escrita se pone en cuanto está entera, y el calendario va con ella.
        typed(&mut p, "1/3/19");
        assert_eq!((p.to, p.typing.as_str()), (d("2026-12-27"), "1/3/19"));
        typed(&mut p, "87");
        assert_eq!((p.to, p.month), (d("1987-3-1"), d("1987-3-1")));
        // Una a medias se da por buena al irse, si se entiende.
        p.act(Act::Field(Field::From));
        assert_eq!((p.to, p.typing.as_str()), (d("1987-3-1"), ""));
        typed(&mut p, "4/7");
        p.act(Act::Next(false));
        assert_eq!((p.from, p.field), (d("2026-7-4"), Field::To));
        typed(&mut p, "99/99");
        p.settle();
        assert_eq!((p.to, p.typing.as_str()), (d("1987-3-1"), ""));
        // Se corrige lo que se está escribiendo.
        typed(&mut p, "1/45");
        p.back();
        typed(&mut p, "/2020");
        assert_eq!(p.to, d("2020-4-1"));
        // Letras no, ni más cifras de las que tiene una fecha.
        assert!(!p.typed('a') && !p.typed('9'));
        assert_eq!(p.typing, "1/4/2020");
        p.act(Act::Today);
        assert_eq!((p.to, p.month, p.typing.as_str()), (d("2026-12-27"), d("2026-12-1"), ""));
    }

    #[test]
    fn se_mueve_con_las_flechas() {
        let mut p = page();
        p.act(Act::Step(Field::From, 7));
        assert_eq!((p.from, p.month), (d("2027-1-3"), d("2027-1-1")));
        p.act(Act::Day(d("2027-1-31")));
        p.act(Act::Leap(1));
        assert_eq!(p.from, d("2027-2-28"));
        // No se sale del calendario.
        p.act(Act::Day(d("9999-12-31")));
        for act in [Act::Step(Field::From, 1), Act::Leap(1), Act::Turn(12)] {
            p.act(act);
            assert_eq!((p.from, p.month), (d("9999-12-31"), d("9999-12-1")), "{act:?}");
        }
        // De un campo a otro, dando la vuelta, y solo por los que se ven.
        let mut round = |adding: bool, back: bool| {
            p.act(if adding { Act::Adding { minus: false } } else { Act::Between });
            let first = p.field;
            let mut all = vec![];
            while all.last() != Some(&first) {
                p.act(Act::Next(back));
                all.push(p.field);
            }
            all
        };
        use Field::*;
        assert_eq!(round(false, false), [To, From]);
        assert_eq!(round(true, false), [Years, Months, Days, From]);
        assert_eq!(round(true, true), [Days, Months, Years, From]);
    }

    #[test]
    fn lo_que_sale() {
        let mut p = page();
        assert_eq!(p.answer(ES, true), ("Es el mismo día".into(), String::new()));
        p.act(Act::Day(d("2000-1-1")));
        assert_eq!(p.answer(ES, true), ("26 años, 11 meses, 3 semanas y 5 días".into(), "9.857 días".into()));
        assert_eq!(p.answer(EN, false).1, "9,857 days");
        // Si ya está todo en días, no se repite.
        p.act(Act::Day(d("2026-12-26")));
        assert_eq!(p.answer(ES, true), ("1 día".into(), String::new()));
        p.act(Act::Day(d("2026-12-13")));
        assert_eq!(p.answer(ES, true), ("2 semanas".into(), "14 días".into()));

        p.act(Act::Adding { minus: false });
        assert_eq!(p.field, Field::From);
        p.act(Act::Day(d("2026-12-27")));
        p.act(Act::Field(Field::Days));
        typed(&mut p, "100");
        assert_eq!(p.answer(ES, true), ("martes, 6 de abril de 2027".into(), String::new()));
        // De sumar a restar se sigue donde se estaba.
        p.act(Act::Adding { minus: true });
        assert_eq!((p.answer(ES, true).0.as_str(), p.field), ("viernes, 18 de septiembre de 2026", Field::Days));
        p.act(Act::Field(Field::Years));
        typed(&mut p, "999");
        p.act(Act::Field(Field::From));
        typed(&mut p, "1/1/0900");
        assert_eq!(p.answer(ES, true), ("Se sale del calendario".into(), String::new()));
    }

    #[test]
    fn los_anos_meses_y_dias_se_escriben_o_se_suben() {
        let mut p = page();
        p.act(Act::Adding { minus: false });
        p.act(Act::Field(Field::Months));
        typed(&mut p, "12");
        assert_eq!(p.count, [0, 12, 0]);
        // Ni más de tres cifras, ni signos.
        typed(&mut p, "3");
        assert!(!p.typed('4') && !p.typed('/'));
        assert_eq!(p.count, [0, 123, 0]);
        p.back();
        assert_eq!(p.count, [0, 12, 0]);
        for (n, want) in [(1, 13), (-1, 12), (-1, 11)] {
            p.act(Act::Step(Field::Months, n));
            assert_eq!(p.count[1], want);
        }
        // Después de tocar los botones, borrar quita la última cifra, y escribir empieza de nuevo.
        p.back();
        assert_eq!(p.count[1], 1);
        typed(&mut p, "7");
        assert_eq!(p.count[1], 17);
        p.act(Act::Step(Field::Months, 1));
        typed(&mut p, "7");
        assert_eq!(p.count[1], 7);
        p.act(Act::Step(Field::Years, -1));
        assert_eq!((p.count[0], p.field), (0, Field::Years));
        p.count[0] = MOST;
        p.act(Act::Step(Field::Years, 1));
        assert_eq!(p.count[0], MOST);
    }
}
