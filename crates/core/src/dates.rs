//! Cuentas con fechas: lo que va de una a otra, y cuál cae tantos años, meses y días antes o después.

use crate::template::{Time, strftime};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

/// Lo que va de una fecha a otra: primero los años y los meses que caben, y luego las semanas y los días.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub years: i64,
    pub months: i64,
    pub weeks: i64,
    pub days: i64,
    /// Todo en días.
    pub total: i64,
}

/// El primer día es el 1 de enero del año 1, y el último, el 31 de diciembre de 9999.
const LAST: i64 = 3_652_058;

pub fn days_in(year: i32, month: u32) -> u32 {
    match month {
        2 if year % 4 == 0 && year % 100 != 0 || year % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Los días que hay antes del 1 de enero de ese año.
fn before(year: i32) -> i64 {
    let y = i64::from(year) - 1;
    y * 365 + y / 4 - y / 100 + y / 400
}

impl Date {
    /// Nada si no existe.
    pub fn new(year: i32, month: u32, day: u32) -> Option<Date> {
        let real = (1..=9999).contains(&year) && (1..=12).contains(&month);
        (real && (1..=days_in(year, month)).contains(&day)).then_some(Date { year, month, day })
    }

    /// Los días que han pasado desde el primero.
    pub fn number(self) -> i64 {
        let months: u32 = (1..self.month).map(|m| days_in(self.year, m)).sum();
        before(self.year) + i64::from(months + self.day) - 1
    }

    pub fn from_number(n: i64) -> Option<Date> {
        if !(0..=LAST).contains(&n) {
            return None;
        }
        // En 400 años hay 146.097 días: con eso se acierta o se queda al lado.
        let mut year = (n * 400 / 146_097) as i32 + 1;
        year += i32::from(before(year + 1) <= n) - i32::from(before(year) > n);
        let (mut month, mut day) = (1, (n - before(year)) as u32);
        while day >= days_in(year, month) {
            day -= days_in(year, month);
            month += 1;
        }
        Date::new(year, month, day + 1)
    }

    /// Domingo es 0, como en Windows.
    pub fn weekday(self) -> u32 {
        ((self.number() + 1) % 7) as u32
    }

    /// Unos meses después. En los que no tienen ese día, el último.
    fn months(self, n: i64) -> Option<Date> {
        let all = (i64::from(self.year) * 12 + i64::from(self.month) - 1).checked_add(n)?;
        let (year, month) = (i32::try_from(all.div_euclid(12)).ok()?, all.rem_euclid(12) as u32 + 1);
        Date::new(year, month, self.day.min(days_in(year, month)))
    }

    fn days(self, n: i64) -> Option<Date> {
        Date::from_number(self.number().checked_add(n)?)
    }

    pub fn after(self, years: i64, months: i64, days: i64) -> Option<Date> {
        self.months(years.checked_mul(12)?.checked_add(months)?)?.days(days)
    }

    /// Primero los días: así se vuelve por el mismo camino.
    pub fn before(self, years: i64, months: i64, days: i64) -> Option<Date> {
        self.days(days.checked_neg()?)?.months(years.checked_mul(12)?.checked_add(months)?.checked_neg()?)
    }

    /// Lo que va hasta otra, sin importar cuál es antes.
    pub fn span(self, to: Date) -> Span {
        let (a, b) = (self.min(to), self.max(to));
        let all = i64::from(b.year - a.year) * 12 + i64::from(b.month) - i64::from(a.month);
        // El último mes puede no estar entero.
        let all = if a.months(all).is_none_or(|d| d > b) { all - 1 } else { all };
        let rest = b.number() - a.months(all).unwrap_or(a).number();
        Span { years: all / 12, months: all % 12, weeks: rest / 7, days: rest % 7, total: b.number() - a.number() }
    }

    fn format(self, how: &str, spanish: bool) -> String {
        let (year, month, day) = (self.year as u16, self.month as u16, self.day as u16);
        let time = Time { year, month, day, weekday: self.weekday() as u16, ..Default::default() };
        strftime(how, &time, spanish)
    }

    pub fn text(self, spanish: bool) -> String {
        self.format(if spanish { "%A, %e de %B de %Y" } else { "%A, %B %e, %Y" }, spanish)
    }

    /// «lunes, 28 de diciembre».
    pub fn day_text(self, spanish: bool) -> String {
        self.format(if spanish { "%A, %e de %B" } else { "%A, %B %e" }, spanish)
    }

    /// «diciembre de 2026».
    pub fn month_text(self, spanish: bool) -> String {
        self.format(if spanish { "%B de %Y" } else { "%B %Y" }, spanish)
    }
}

impl Span {
    pub fn text(&self, spanish: bool) -> String {
        let names = if spanish {
            [("año", "años"), ("mes", "meses"), ("semana", "semanas"), ("día", "días")]
        } else {
            [("year", "years"), ("month", "months"), ("week", "weeks"), ("day", "days")]
        };
        let parts: Vec<String> = [self.years, self.months, self.weeks, self.days]
            .into_iter()
            .zip(names)
            .filter(|(n, _)| *n > 0)
            .map(|(n, (one, many))| format!("{n} {}", if n == 1 { one } else { many }))
            .collect();
        match parts.split_last() {
            None => if spanish { "Es el mismo día" } else { "It's the same day" }.into(),
            Some((last, [])) => last.clone(),
            Some((last, rest)) => format!("{} {} {last}", rest.join(", "), if spanish { "y" } else { "and" }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(text: &str) -> Date {
        let n: Vec<i32> = text.split('-').map(|n| n.parse().unwrap()).collect();
        Date::new(n[0], n[1] as u32, n[2] as u32).unwrap_or_else(|| panic!("no existe el {text}"))
    }

    #[test]
    fn los_dias_van_uno_detras_de_otro() {
        for (date, n, weekday) in [
            ("1-1-1", 0, 1),
            ("1600-2-29", 584_081, 2),
            ("1970-1-1", 719_162, 4),
            ("2000-2-29", 730_178, 2),
            ("2026-12-27", 739_976, 0),
            ("9999-12-31", 3_652_058, 5),
        ] {
            assert_eq!((d(date).number(), d(date).weekday()), (n, weekday), "{date}");
        }
        let mut last = d("1-1-1");
        for n in 1..=3_652_058 {
            let next = Date::from_number(n).unwrap();
            let whole = last.day == days_in(last.year, last.month);
            let want = match last {
                Date { year, month: 12, .. } if whole => (year + 1, 1, 1),
                Date { year, month, .. } if whole => (year, month + 1, 1),
                Date { year, month, day } => (year, month, day + 1),
            };
            assert_eq!(((next.year, next.month, next.day), next.number()), (want, n));
            last = next;
        }
        assert_eq!((Date::from_number(-1), Date::from_number(3_652_059)), (None, None));
    }

    #[test]
    fn las_que_no_existen_no_se_dan() {
        for (y, m, day) in [
            (2026, 2, 29),
            (1900, 2, 29),
            (2026, 4, 31),
            (2026, 13, 1),
            (2026, 0, 1),
            (2026, 1, 0),
            (0, 1, 1),
            (10_000, 1, 1),
        ] {
            assert_eq!(Date::new(y, m, day), None, "{y}-{m}-{day}");
        }
        assert!(Date::new(2000, 2, 29).is_some() && Date::new(2028, 2, 29).is_some());
    }

    #[test]
    fn lo_que_va_de_una_a_otra() {
        let span = |a: &str, b: &str| {
            let s = d(a).span(d(b));
            (s.years, s.months, s.weeks, s.days, s.total)
        };
        assert_eq!(span("2026-12-27", "2026-12-27"), (0, 0, 0, 0, 0));
        assert_eq!(span("2026-12-27", "2027-1-1"), (0, 0, 0, 5, 5));
        assert_eq!(span("2026-1-1", "2026-12-31"), (0, 11, 4, 2, 364));
        assert_eq!(span("2000-1-1", "2026-12-27"), (26, 11, 3, 5, 9857));
        // Un mes después del 31 de enero es el último día de febrero.
        assert_eq!(span("2026-1-31", "2026-2-28"), (0, 1, 0, 0, 28));
        assert_eq!(span("2026-1-31", "2026-3-1"), (0, 1, 0, 1, 29));
        assert_eq!(span("2024-2-29", "2025-2-28"), (1, 0, 0, 0, 365));
        // Da igual cuál va primero.
        assert_eq!(span("2027-3-15", "2026-12-27"), span("2026-12-27", "2027-3-15"));
    }

    #[test]
    fn antes_y_despues() {
        let after = |a: &str, y, m, n| d(a).after(y, m, n);
        assert_eq!(after("2026-12-27", 0, 0, 5), Some(d("2027-1-1")));
        assert_eq!(after("2026-12-27", 1, 2, 3), Some(d("2028-3-1")));
        assert_eq!(after("2026-1-31", 0, 1, 0), Some(d("2026-2-28")));
        assert_eq!(after("2024-2-29", 1, 1, 0), Some(d("2025-3-29")));
        assert_eq!(after("9999-12-31", 0, 0, 1), None);
        assert_eq!(after("2026-1-1", i64::MAX, i64::MAX, i64::MAX), None);
        // Al restar, primero los días: así se vuelve por el mismo camino.
        assert_eq!(d("2028-3-1").before(1, 2, 3), Some(d("2026-12-27")));
        assert_eq!(d("1-1-1").before(0, 0, 1), None);
        assert_eq!(d("2026-1-1").before(i64::MAX, i64::MAX, i64::MAX), None);
    }

    #[test]
    fn lo_que_va_sumado_a_la_primera_da_la_segunda() {
        let mut seed = 7u64;
        for _ in 0..100_000 {
            let mut roll = || {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                Date::from_number(((seed >> 33) % 3_652_059) as i64).unwrap()
            };
            let (a, b) = (roll(), roll());
            let s = a.span(b);
            assert_eq!(a.min(b).after(s.years, s.months, s.weeks * 7 + s.days), Some(a.max(b)), "{a:?} {b:?}");
            assert!(s.months < 12 && s.weeks < 5 && s.days < 7 && s.total == (a.number() - b.number()).abs());
        }
    }

    #[test]
    fn se_dice_con_palabras() {
        let span = |a: &str, b: &str, es| d(a).span(d(b)).text(es);
        assert_eq!(span("2000-1-1", "2026-12-27", true), "26 años, 11 meses, 3 semanas y 5 días");
        assert_eq!(span("2000-1-1", "2026-12-27", false), "26 years, 11 months, 3 weeks and 5 days");
        assert_eq!(span("2026-12-27", "2028-1-28", true), "1 año, 1 mes y 1 día");
        assert_eq!(span("2026-12-27", "2027-1-3", true), "1 semana");
        assert_eq!(span("2026-12-27", "2026-12-27", true), "Es el mismo día");
        assert_eq!(d("2026-12-27").text(true), "domingo, 27 de diciembre de 2026");
        assert_eq!(d("2026-12-27").text(false), "Sunday, December 27, 2026");
    }
}
