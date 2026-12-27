//! Cómo se escriben los números y las fechas en este equipo, y qué día es.

use tessera_core::almanac::Order;
use tessera_core::calc::Marks;
use tessera_core::dates::Date;
use windows::Win32::Globalization::*;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::core::PCWSTR;

fn ask(what: u32) -> String {
    let mut text = [0; 80];
    let n = unsafe { GetLocaleInfoEx(PCWSTR::null(), what, Some(&mut text)) };
    String::from_utf16_lossy(&text[..(n - 1).max(0) as usize])
}

/// Con qué se separan los decimales y los miles.
pub fn marks() -> Marks {
    let point = ask(LOCALE_SDECIMAL).chars().next().unwrap_or('.');
    Marks { point, group: ask(LOCALE_STHOUSAND).chars().next().filter(|c| *c != point) }
}

/// En qué orden van el día, el mes y el año.
pub fn order() -> Order {
    Order::of(&ask(LOCALE_SSHORTDATE))
}

pub fn today() -> Date {
    let t = unsafe { GetLocalTime() };
    let date = Date::new(t.wYear.into(), t.wMonth.into(), t.wDay.into());
    date.expect("el reloj de Windows da un día que existe")
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::SYSTEMTIME;
    use windows::core::w;

    /// Lo mismo que escribe Windows cuando se lo pide cualquier programa.
    #[test]
    fn como_lo_escribe_windows() {
        let mut text = [0; 80];
        let n = unsafe { GetNumberFormatEx(PCWSTR::null(), 0, w!("1234567.89"), None, Some(&mut text)) };
        let number = String::from_utf16_lossy(&text[..n as usize - 1]);
        let m = marks();
        println!("{number}: {m:?}, {:?}", order());
        assert_eq!(number.chars().nth(1), m.group);
        assert_eq!(number.split(m.point).next_back(), Some("89"), "{number}");

        let day = SYSTEMTIME { wYear: 2031, wMonth: 12, wDay: 25, ..Default::default() };
        let no = PCWSTR::null();
        let n = unsafe { GetDateFormatEx(no, DATE_SHORTDATE, Some(&day), no, Some(&mut text), no) };
        let date = String::from_utf16_lossy(&text[..n as usize - 1]);
        let first = match order() {
            Order::DayMonthYear => "25",
            Order::MonthDayYear => "12",
            Order::YearMonthDay => "20",
        };
        assert!(date.starts_with(first), "{date} con {:?}", order());
        assert!((2026..2100).contains(&today().year), "{:?}", today());
    }
}
