//! Textos con datos en vivo: `"CPU {cpu}%  {time:%H:%M}"`.

use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    Time(String),
    Cpu,
    Ram,
    RamUsed,
    RamTotal,
    NetDown,
    NetUp,
    Disk(char),
    Battery,
    Uptime,
    Volume,
    /// Salida de un programa definido en `[[source]]`.
    Custom(String),
    Title,
    Workspace,
    Layout,
}

#[derive(Clone, Debug, PartialEq)]
enum Part {
    Lit(String),
    Src(Source),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Template(Vec<Part>);

/// Última muestra del sistema. Los valores que nadie usa no se consultan.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub time: Time,
    pub cpu: f32,
    pub ram_used: u64,
    pub ram_total: u64,
    pub net_down: u64,
    pub net_up: u64,
    /// Porcentaje ocupado por unidad.
    pub disks: Vec<(char, f32)>,
    pub battery: Option<f32>,
    pub uptime_s: u64,
    /// `None` si no hay salida de audio; negativo si está silenciada.
    pub volume: Option<f32>,
    pub custom: std::collections::BTreeMap<String, String>,
    pub title: String,
    pub workspace: u8,
    pub layout: &'static str,
    pub spanish: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Time {
    pub year: u16,
    pub month: u16,
    pub day: u16,
    /// 0 = domingo.
    pub weekday: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
}

impl Time {
    pub fn format(&self, f: &str, spanish: bool) -> String {
        strftime(f, self, spanish)
    }
}

impl Template {
    pub fn parse(s: &str) -> Result<Template, String> {
        let mut parts = Vec::new();
        let mut lit = String::new();
        let mut it = s.chars().peekable();
        while let Some(c) = it.next() {
            match c {
                '{' | '}' if it.peek() == Some(&c) => {
                    it.next();
                    lit.push(c);
                }
                '{' => {
                    let mut name = String::new();
                    loop {
                        match it.next() {
                            Some('}') => break,
                            Some(c) => name.push(c),
                            None => return Err(format!("falta «}}» en «{s}»")),
                        }
                    }
                    if !lit.is_empty() {
                        parts.push(Part::Lit(std::mem::take(&mut lit)));
                    }
                    parts.push(Part::Src(source(&name)?));
                }
                '}' => return Err(format!("sobra «}}» en «{s}»")),
                c => lit.push(c),
            }
        }
        if !lit.is_empty() {
            parts.push(Part::Lit(lit));
        }
        Ok(Template(parts))
    }

    pub fn literal(c: char) -> Template {
        Template(vec![Part::Lit(c.into())])
    }

    pub fn sources(&self, out: &mut BTreeSet<Source>) {
        out.extend(self.0.iter().filter_map(|p| match p {
            Part::Src(s) => Some(s.clone()),
            Part::Lit(_) => None,
        }));
    }

    pub fn render(&self, s: &Snapshot) -> String {
        let mut out = String::new();
        for p in &self.0 {
            match p {
                Part::Lit(l) => out.push_str(l),
                Part::Src(src) => out.push_str(&src.text(s)),
            }
        }
        out
    }
}

fn source(name: &str) -> Result<Source, String> {
    let (key, arg) = name.split_once(':').map_or((name, None), |(k, a)| (k, Some(a)));
    Ok(match (key, arg) {
        ("time", a) => Source::Time(a.unwrap_or("%H:%M").to_string()),
        ("disk", a) => {
            let c = a.unwrap_or("C").chars().next().unwrap_or('C').to_ascii_uppercase();
            if !c.is_ascii_uppercase() {
                return Err(format!("unidad no válida en «{{{name}}}»"));
            }
            Source::Disk(c)
        }
        ("cpu", None) => Source::Cpu,
        ("ram", None) => Source::Ram,
        ("ram_used", None) => Source::RamUsed,
        ("ram_total", None) => Source::RamTotal,
        ("net_down", None) => Source::NetDown,
        ("net_up", None) => Source::NetUp,
        ("battery", None) => Source::Battery,
        ("uptime", None) => Source::Uptime,
        ("volume", None) => Source::Volume,
        ("custom", Some(n)) if !n.is_empty() => Source::Custom(n.to_string()),
        ("title", None) => Source::Title,
        ("workspace", None) => Source::Workspace,
        ("layout", None) => Source::Layout,
        _ => return Err(format!("dato desconocido «{{{name}}}»")),
    })
}

impl Source {
    /// Interpreta el campo `value` de medidores y gráficos.
    pub fn numeric(name: &str) -> Result<Source, String> {
        match source(name)? {
            s @ (Source::Cpu
            | Source::Ram
            | Source::Disk(_)
            | Source::Battery
            | Source::Volume
            | Source::Custom(_)
            | Source::NetDown
            | Source::NetUp) => Ok(s),
            _ => Err(format!("«{name}» no es un valor numérico")),
        }
    }

    /// Valor de 0 a 100, salvo la red, que va en bytes por segundo.
    pub fn value(&self, s: &Snapshot) -> f32 {
        match self {
            Source::Cpu => s.cpu,
            Source::Ram if s.ram_total > 0 => (s.ram_used as f64 * 100.0 / s.ram_total as f64) as f32,
            Source::Disk(d) => s.disks.iter().find(|x| x.0 == *d).map_or(0.0, |x| x.1),
            Source::Battery => s.battery.unwrap_or(100.0),
            Source::Volume => s.volume.unwrap_or(0.0).max(0.0),
            Source::Custom(n) => {
                s.custom.get(n).and_then(|v| v.trim().parse().ok()).filter(|v: &f32| v.is_finite()).unwrap_or(0.0)
            }
            Source::NetDown => s.net_down as f32,
            Source::NetUp => s.net_up as f32,
            _ => 0.0,
        }
    }

    pub fn is_network(&self) -> bool {
        matches!(self, Source::NetDown | Source::NetUp)
    }

    /// Necesita consultarse cada pocos segundos (a diferencia de los que llegan
    /// por eventos, como el título).
    pub fn is_sampled(&self) -> bool {
        !matches!(self, Source::Time(_) | Source::Title | Source::Workspace | Source::Layout | Source::Custom(_))
    }

    pub fn ticks_every_second(&self) -> bool {
        matches!(self, Source::Time(f) if f.contains("%S"))
    }

    fn text(&self, s: &Snapshot) -> String {
        match self {
            Source::Time(f) => strftime(f, &s.time, s.spanish),
            Source::Cpu | Source::Ram | Source::Disk(_) => format!("{:.0}", self.value(s)),
            Source::RamUsed => format!("{:.1}", s.ram_used as f64 / GIB),
            Source::RamTotal => format!("{:.1}", s.ram_total as f64 / GIB),
            Source::NetDown => rate(s.net_down),
            Source::NetUp => rate(s.net_up),
            Source::Battery => s.battery.map_or("–".into(), |b| format!("{b:.0}")),
            Source::Uptime => format!("{}h {:02}m", s.uptime_s / 3600, s.uptime_s / 60 % 60),
            Source::Volume => s.volume.map_or("–".into(), |v| if v < 0.0 { "0".into() } else { format!("{v:.0}") }),
            Source::Custom(n) => s.custom.get(n).cloned().unwrap_or_default(),
            Source::Title => s.title.clone(),
            Source::Workspace => s.workspace.to_string(),
            Source::Layout => s.layout.to_string(),
        }
    }
}

const GIB: f64 = 1_073_741_824.0;

fn rate(b: u64) -> String {
    match b {
        0..1_000_000 => format!("{} kB/s", b / 1000),
        _ => format!("{:.1} MB/s", b as f64 / 1e6),
    }
}

const DAYS: [[&str; 7]; 2] = [
    ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"],
    ["domingo", "lunes", "martes", "miércoles", "jueves", "viernes", "sábado"],
];
const MONTHS: [[&str; 12]; 2] = [
    [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ],
    [
        "enero",
        "febrero",
        "marzo",
        "abril",
        "mayo",
        "junio",
        "julio",
        "agosto",
        "septiembre",
        "octubre",
        "noviembre",
        "diciembre",
    ],
];

pub(crate) fn strftime(f: &str, t: &Time, spanish: bool) -> String {
    let lang = spanish as usize;
    let day = DAYS[lang][t.weekday as usize % 7];
    let month = MONTHS[lang][(t.month.max(1) as usize - 1) % 12];
    let short = |s: &str| s.chars().take(3).collect::<String>();
    let mut out = String::new();
    let mut it = f.chars();
    while let Some(c) = it.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('H') => out += &format!("{:02}", t.hour),
            Some('I') => out += &format!("{:02}", (t.hour + 11) % 12 + 1),
            Some('p') => out += if t.hour < 12 { "AM" } else { "PM" },
            Some('M') => out += &format!("{:02}", t.minute),
            Some('S') => out += &format!("{:02}", t.second),
            Some('d') => out += &format!("{:02}", t.day),
            Some('e') => out += &t.day.to_string(),
            Some('m') => out += &format!("{:02}", t.month),
            Some('Y') => out += &t.year.to_string(),
            Some('y') => out += &format!("{:02}", t.year % 100),
            Some('A') => out += day,
            Some('a') => out += &short(day),
            Some('B') => out += month,
            Some('b') => out += &short(month),
            Some('%') => out.push('%'),
            Some(other) => {
                out.push('%');
                out.push(other);
            }
            None => out.push('%'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap() -> Snapshot {
        Snapshot {
            time: Time { year: 2026, month: 12, day: 5, weekday: 6, hour: 0, minute: 7, second: 9 },
            cpu: 12.6,
            ram_used: 8 << 30,
            ram_total: 16 << 30,
            net_down: 2_500_000,
            spanish: true,
            ..Default::default()
        }
    }

    #[test]
    fn textos() {
        let r = |t: &str| Template::parse(t).unwrap().render(&snap());
        assert_eq!(r("{cpu}% {ram}% {{x}}"), "13% 50% {x}");
        assert_eq!(r("{time:%A %e de %B, %H:%M}"), "sábado 5 de diciembre, 00:07");
        assert_eq!(r("{time:%a %I:%M %p}"), "sáb 12:07 AM");
        assert_eq!(r("{net_down} {battery}"), "2.5 MB/s –");
    }

    #[test]
    fn errores_claros() {
        for t in ["{nada}", "{cpu", "cpu}", "{disk:1}", "{cpu:x}"] {
            assert!(Template::parse(t).is_err(), "{t}");
        }
        assert!(Source::numeric("title").is_err());
    }

    #[test]
    fn solo_pide_los_datos_que_usa() {
        let mut s = BTreeSet::new();
        Template::parse("{time:%H:%M:%S} {cpu}").unwrap().sources(&mut s);
        assert_eq!(s.len(), 2);
        assert!(s.iter().any(Source::ticks_every_second));
    }
}
