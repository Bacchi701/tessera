//! Cómo se escriben los números y las fechas en este equipo, qué día es y en qué lenguas se escribe.

use tessera_core::almanac::Order;
use tessera_core::calc::Marks;
use tessera_core::dates::Date;
use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::Globalization::*;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_MULTI_SZ, RegGetValueW};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::core::{PCWSTR, w};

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

/// Si se mide en milímetros, y no en pulgadas.
pub fn is_metric() -> bool {
    ask(LOCALE_IMEASURE) != "1"
}

/// En qué orden van el día, el mes y el año.
pub fn order() -> Order {
    Order::of(&ask(LOCALE_SSHORTDATE))
}

/// La hora y la fecha de ahora, como se escriben aquí: «10:32 27/12/2026».
pub fn moment() -> String {
    now().join(" ")
}

/// Lo mismo, cada una por su lado.
pub fn now() -> [String; 2] {
    written(&unsafe { GetLocalTime() })
}

fn written(t: &SYSTEMTIME) -> [String; 2] {
    let (no, t) = (PCWSTR::null(), Some(t as *const _));
    let (mut time, mut date) = ([0; 80], [0; 80]);
    let long = unsafe {
        let time = GetTimeFormatEx(no, TIME_NOSECONDS, t, no, Some(&mut time));
        [time, GetDateFormatEx(no, DATE_SHORTDATE, t, no, Some(&mut date), no)]
    };
    [(time, long[0]), (date, long[1])].map(|(text, n)| String::from_utf16_lossy(&text[..(n - 1).max(0) as usize]))
}

/// Las lenguas en las que se escribe, la preferida primero: las que se han elegido en la configuración de
/// Windows o, si no se sabe, la de los números y las fechas.
pub fn tongues() -> Vec<String> {
    let mut all = [0u16; 1024];
    let mut n = size_of_val(&all) as u32;
    let key = w!(r"Control Panel\International\User Profile");
    let to = Some(all.as_mut_ptr().cast());
    let r =
        unsafe { RegGetValueW(HKEY_CURRENT_USER, key, w!("Languages"), RRF_RT_REG_MULTI_SZ, None, to, Some(&mut n)) };
    let all = if r.is_ok() { &all[..n as usize / 2] } else { &[] };
    let all: Vec<_> = all.split(|c| *c == 0).filter(|t| !t.is_empty()).map(String::from_utf16_lossy).collect();
    if all.is_empty() { vec![ask(LOCALE_SNAME)] } else { all }
}

pub fn today() -> Date {
    let t = unsafe { GetLocalTime() };
    let date = Date::new(t.wYear.into(), t.wMonth.into(), t.wDay.into());
    date.expect("el reloj de Windows da un día que existe")
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::w;

    #[test]
    fn la_hora_va_sin_segundos_y_luego_la_fecha() {
        let t =
            SYSTEMTIME { wYear: 2031, wMonth: 12, wDay: 25, wHour: 8, wMinute: 5, wSecond: 47, ..Default::default() };
        let [time, date] = written(&t);
        println!("{time}, {date}");
        assert!(time.contains(":05") && time.contains('8') && !time.contains("47"), "{time}");
        assert!(date.contains("25") && date.contains("31") && date.contains("12"), "{date}");
        assert!(!time.contains('\0') && !date.contains('\0'));
        // A medianoche también es una hora.
        assert!(written(&SYSTEMTIME { wHour: 0, wMinute: 0, ..t })[0].contains(":00"));
        assert!(moment().contains(' '));
    }

    #[test]
    fn las_lenguas_son_las_de_la_configuracion() {
        let script = "(Get-WinUserLanguageList).LanguageTag -join ' '";
        let out = std::process::Command::new("powershell").args(["-NoProfile", "-Command", script]).output().unwrap();
        let said = String::from_utf8_lossy(&out.stdout).trim().to_string();
        println!("{said}");
        assert_eq!(tongues().join(" "), said);
    }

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
