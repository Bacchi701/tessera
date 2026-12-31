//! Los conversores de medidas: las mismas de la calculadora de Windows, con sus valores exactos.

use crate::number::{Num, Out};

/// Una medida de una familia.
pub struct Unit {
    /// En español y en inglés.
    pub name: (&'static str, &'static str),
    pub short: (&'static str, &'static str),
    /// Cuánto vale en la medida con la que se comparan todas las de su familia: un número o una división.
    times: &'static str,
    /// Lo que se suma antes: el cero de cada escala de temperatura está en un sitio.
    plus: &'static str,
}

pub struct Family {
    pub name: (&'static str, &'static str),
    pub units: &'static [Unit],
    /// Con cuáles empieza.
    pub first: (usize, usize),
}

const fn unit(es: &'static str, en: &'static str, short: &'static str, times: &'static str) -> Unit {
    Unit { name: (es, en), short: (short, short), times, plus: "0" }
}

impl Unit {
    const fn en(self, short: &'static str) -> Unit {
        Unit { short: (self.short.0, short), ..self }
    }

    const fn plus(self, plus: &'static str) -> Unit {
        Unit { plus, ..self }
    }
}

pub static FAMILIES: [Family; 12] = [
    Family {
        name: ("Volumen", "Volume"),
        first: (10, 2),
        units: &[
            unit("Mililitros", "Milliliters", "mL", "1"),
            unit("Centímetros cúbicos", "Cubic centimeters", "cm³", "1"),
            unit("Litros", "Liters", "L", "1000"),
            unit("Metros cúbicos", "Cubic meters", "m³", "1000000"),
            unit("Cucharaditas (EE. UU.)", "Teaspoons (US)", "tsp", "4.92892159375"),
            unit("Cucharadas (EE. UU.)", "Tablespoons (US)", "tbsp", "14.78676478125"),
            unit("Onzas líquidas (EE. UU.)", "Fluid ounces (US)", "fl oz", "29.5735295625"),
            unit("Tazas (EE. UU.)", "Cups (US)", "cup", "236.5882365"),
            unit("Pintas (EE. UU.)", "Pints (US)", "pt", "473.176473"),
            unit("Cuartos de galón (EE. UU.)", "Quarts (US)", "qt", "946.352946"),
            unit("Galones (EE. UU.)", "Gallons (US)", "gal", "3785.411784"),
            unit("Pulgadas cúbicas", "Cubic inches", "in³", "16.387064"),
            unit("Pies cúbicos", "Cubic feet", "ft³", "28316.846592"),
            unit("Yardas cúbicas", "Cubic yards", "yd³", "764554.857984"),
            unit("Cucharaditas (Reino Unido)", "Teaspoons (UK)", "tsp RU", "17.7581640625/3").en("tsp UK"),
            unit("Cucharadas (Reino Unido)", "Tablespoons (UK)", "tbsp RU", "17.7581640625").en("tbsp UK"),
            unit("Onzas líquidas (Reino Unido)", "Fluid ounces (UK)", "fl oz RU", "28.4130625").en("fl oz UK"),
            unit("Pintas (Reino Unido)", "Pints (UK)", "pt RU", "568.26125").en("pt UK"),
            unit("Cuartos de galón (Reino Unido)", "Quarts (UK)", "qt RU", "1136.5225").en("qt UK"),
            unit("Galones (Reino Unido)", "Gallons (UK)", "gal RU", "4546.09").en("gal UK"),
        ],
    },
    Family {
        name: ("Longitud", "Length"),
        first: (7, 4),
        units: &[
            unit("Ångstroms", "Angstroms", "Å", "1e-10"),
            unit("Nanómetros", "Nanometers", "nm", "1e-9"),
            unit("Micrómetros", "Micrometers", "µm", "1e-6"),
            unit("Milímetros", "Millimeters", "mm", "0.001"),
            unit("Centímetros", "Centimeters", "cm", "0.01"),
            unit("Metros", "Meters", "m", "1"),
            unit("Kilómetros", "Kilometers", "km", "1000"),
            unit("Pulgadas", "Inches", "in", "0.0254"),
            unit("Pies", "Feet", "ft", "0.3048"),
            unit("Yardas", "Yards", "yd", "0.9144"),
            unit("Millas", "Miles", "mi", "1609.344"),
            unit("Millas náuticas", "Nautical miles", "nmi", "1852"),
        ],
    },
    Family {
        name: ("Peso y masa", "Weight and mass"),
        first: (10, 7),
        units: &[
            unit("Quilates", "Carats", "ct", "0.2"),
            unit("Miligramos", "Milligrams", "mg", "0.001"),
            unit("Centigramos", "Centigrams", "cg", "0.01"),
            unit("Decigramos", "Decigrams", "dg", "0.1"),
            unit("Gramos", "Grams", "g", "1"),
            unit("Decagramos", "Decagrams", "dag", "10"),
            unit("Hectogramos", "Hectograms", "hg", "100"),
            unit("Kilogramos", "Kilograms", "kg", "1000"),
            unit("Toneladas", "Metric tonnes", "t", "1000000"),
            unit("Onzas", "Ounces", "oz", "28.349523125"),
            unit("Libras", "Pounds", "lb", "453.59237"),
            unit("Stones", "Stones", "st", "6350.29318"),
            unit("Toneladas cortas (EE. UU.)", "Short tons (US)", "t EE.", "907184.74").en("ton US"),
            unit("Toneladas largas (Reino Unido)", "Long tons (UK)", "t RU", "1016046.9088").en("ton UK"),
        ],
    },
    Family {
        name: ("Temperatura", "Temperature"),
        first: (1, 0),
        units: &[
            unit("Celsius", "Celsius", "°C", "1").plus("273.15"),
            unit("Fahrenheit", "Fahrenheit", "°F", "5/9").plus("459.67"),
            unit("Kelvin", "Kelvin", "K", "1"),
        ],
    },
    Family {
        name: ("Energía", "Energy"),
        first: (4, 2),
        units: &[
            unit("Electronvoltios", "Electron volts", "eV", "1.602176634e-19"),
            unit("Julios", "Joules", "J", "1"),
            unit("Kilojulios", "Kilojoules", "kJ", "1000"),
            unit("Calorías", "Calories", "cal", "4.184"),
            unit("Kilocalorías (las de los alimentos)", "Kilocalories (food calories)", "kcal", "4184"),
            unit("Pies-libra", "Foot-pounds", "ft·lb", "1.3558179483314004"),
            unit("Unidades térmicas británicas", "British thermal units", "BTU", "1055.05585262"),
            unit("Kilovatios hora", "Kilowatt-hours", "kWh", "3600000"),
        ],
    },
    Family {
        name: ("Área", "Area"),
        first: (6, 2),
        units: &[
            unit("Milímetros cuadrados", "Square millimeters", "mm²", "1e-6"),
            unit("Centímetros cuadrados", "Square centimeters", "cm²", "0.0001"),
            unit("Metros cuadrados", "Square meters", "m²", "1"),
            unit("Hectáreas", "Hectares", "ha", "10000"),
            unit("Kilómetros cuadrados", "Square kilometers", "km²", "1000000"),
            unit("Pulgadas cuadradas", "Square inches", "in²", "0.00064516"),
            unit("Pies cuadrados", "Square feet", "ft²", "0.09290304"),
            unit("Yardas cuadradas", "Square yards", "yd²", "0.83612736"),
            unit("Acres", "Acres", "ac", "4046.8564224"),
            unit("Millas cuadradas", "Square miles", "mi²", "2589988.110336"),
        ],
    },
    Family {
        name: ("Velocidad", "Speed"),
        first: (4, 2),
        units: &[
            unit("Centímetros por segundo", "Centimeters per second", "cm/s", "0.01"),
            unit("Metros por segundo", "Meters per second", "m/s", "1"),
            unit("Kilómetros por hora", "Kilometers per hour", "km/h", "1/3.6"),
            unit("Pies por segundo", "Feet per second", "ft/s", "0.3048"),
            unit("Millas por hora", "Miles per hour", "mph", "0.44704"),
            unit("Nudos", "Knots", "kn", "1.852/3.6"),
            unit("Mach (al nivel del mar)", "Mach (at sea level)", "Mach", "340.294"),
        ],
    },
    Family {
        name: ("Tiempo", "Time"),
        first: (4, 3),
        units: &[
            unit("Microsegundos", "Microseconds", "µs", "1e-6"),
            unit("Milisegundos", "Milliseconds", "ms", "0.001"),
            unit("Segundos", "Seconds", "s", "1"),
            unit("Minutos", "Minutes", "min", "60"),
            unit("Horas", "Hours", "h", "3600"),
            unit("Días", "Days", "d", "86400"),
            unit("Semanas", "Weeks", "sem", "604800").en("wk"),
            unit("Años", "Years", "a", "31557600").en("yr"),
        ],
    },
    Family {
        name: ("Potencia", "Power"),
        first: (3, 1),
        units: &[
            unit("Vatios", "Watts", "W", "1"),
            unit("Kilovatios", "Kilowatts", "kW", "1000"),
            unit("Caballos de vapor", "Metric horsepower", "CV", "735.49875").en("PS"),
            unit("Caballos de fuerza (EE. UU.)", "Horsepower (US)", "hp", "745.69987158227022"),
            unit("Pies-libra por minuto", "Foot-pounds per minute", "ft·lb/min", "1.3558179483314004/60"),
            unit("BTU por minuto", "BTU per minute", "BTU/min", "1055.05585262/60"),
        ],
    },
    Family {
        name: ("Datos", "Data"),
        first: (13, 9),
        units: &[
            unit("Bits", "Bits", "b", "1"),
            unit("Nibbles", "Nibbles", "nibble", "4"),
            unit("Bytes", "Bytes", "B", "8"),
            unit("Kilobits", "Kilobits", "kb", "1000"),
            unit("Kibibits", "Kibibits", "Kib", "1024"),
            unit("Kilobytes", "Kilobytes", "kB", "8000"),
            unit("Kibibytes", "Kibibytes", "KiB", "8192"),
            unit("Megabits", "Megabits", "Mb", "1000000"),
            unit("Mebibits", "Mebibits", "Mib", "1048576"),
            unit("Megabytes", "Megabytes", "MB", "8000000"),
            unit("Mebibytes", "Mebibytes", "MiB", "8388608"),
            unit("Gigabits", "Gigabits", "Gb", "1000000000"),
            unit("Gibibits", "Gibibits", "Gib", "1073741824"),
            unit("Gigabytes", "Gigabytes", "GB", "8000000000"),
            unit("Gibibytes", "Gibibytes", "GiB", "8589934592"),
            unit("Terabits", "Terabits", "Tb", "1000000000000"),
            unit("Tebibits", "Tebibits", "Tib", "1099511627776"),
            unit("Terabytes", "Terabytes", "TB", "8000000000000"),
            unit("Tebibytes", "Tebibytes", "TiB", "8796093022208"),
            unit("Petabits", "Petabits", "Pb", "1000000000000000"),
            unit("Pebibits", "Pebibits", "Pib", "1125899906842624"),
            unit("Petabytes", "Petabytes", "PB", "8000000000000000"),
            unit("Pebibytes", "Pebibytes", "PiB", "9007199254740992"),
            unit("Exabits", "Exabits", "Eb", "1000000000000000000"),
            unit("Exbibits", "Exbibits", "Eib", "1152921504606846976"),
            unit("Exabytes", "Exabytes", "EB", "8000000000000000000"),
            unit("Exbibytes", "Exbibytes", "EiB", "9223372036854775808"),
            unit("Zettabits", "Zettabits", "Zb", "1000000000000000000000"),
            unit("Zebibits", "Zebibits", "Zib", "1180591620717411303424"),
            unit("Zettabytes", "Zettabytes", "ZB", "8000000000000000000000"),
            unit("Zebibytes", "Zebibytes", "ZiB", "9444732965739290427392"),
            unit("Yottabits", "Yottabits", "Yb", "1000000000000000000000000"),
            unit("Yobibits", "Yobibits", "Yib", "1208925819614629174706176"),
            unit("Yottabytes", "Yottabytes", "YB", "8000000000000000000000000"),
            unit("Yobibytes", "Yobibytes", "YiB", "9671406556917033397649408"),
        ],
    },
    Family {
        name: ("Presión", "Pressure"),
        first: (1, 5),
        units: &[
            unit("Atmósferas", "Atmospheres", "atm", "101325"),
            unit("Bares", "Bars", "bar", "100000"),
            unit("Kilopascales", "Kilopascals", "kPa", "1000"),
            unit("Milímetros de mercurio", "Millimeters of mercury", "mmHg", "133.322387415"),
            unit("Pascales", "Pascals", "Pa", "1"),
            unit("Libras por pulgada cuadrada", "Pounds per square inch", "psi", "4.4482216152605/0.00064516"),
        ],
    },
    Family {
        name: ("Ángulo", "Angle"),
        first: (0, 1),
        units: &[
            unit("Grados", "Degrees", "°", "1"),
            unit("Radianes", "Radians", "rad", "180/π"),
            unit("Gradianes", "Gradians", "grad", "0.9"),
        ],
    },
];

impl Family {
    pub fn convert(&self, n: Num, from: usize, to: usize) -> Out {
        let (a, b) = (&self.units[from], &self.units[to]);
        let ((up, under), (down, over)) = (a.times(), b.times());
        (((n + number(a.plus)) * up * over).over(under * down)? - number(b.plus)).fit()
    }
}

impl Unit {
    /// Lo que vale, como una división: así 36 km/h son 10 m/s y no 9,99….
    fn times(&self) -> (Num, Num) {
        let (up, down) = self.times.split_once('/').unwrap_or((self.times, "1"));
        (number(up), number(down))
    }
}

fn number(text: &str) -> Num {
    if text == "π" { Num::PI } else { Num::parse(text).unwrap_or(Num::ZERO) }
}

/// Las cifras con las que se enseña una medida: todas, si es exacta y le bastan 16; si no, diez, o las
/// que hagan falta para sus enteros y dos decimales.
pub fn digits(n: Num) -> usize {
    match n.top() + 3 {
        _ if n.cut(16).is_exact() => 16,
        needed @ 11..=16 => needed as usize,
        _ => 10,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::number::Style;

    fn family(name: &str) -> &'static Family {
        FAMILIES.iter().find(|f| f.name.0 == name).unwrap_or_else(|| panic!("no está «{name}»"))
    }

    fn at(f: &Family, short: &str) -> usize {
        f.units.iter().position(|u| u.short.0 == short).unwrap_or_else(|| panic!("no está «{short}»"))
    }

    #[test]
    fn estan_todas_las_de_windows() {
        let want = [
            (
                "Volumen",
                "mL cm³ L m³ tsp tbsp fl·oz cup pt qt gal in³ ft³ yd³ tsp·RU tbsp·RU fl·oz·RU pt·RU qt·RU gal·RU",
            ),
            ("Longitud", "Å nm µm mm cm m km in ft yd mi nmi"),
            ("Peso y masa", "ct mg cg dg g dag hg kg t oz lb st t·EE. t·RU"),
            ("Temperatura", "°C °F K"),
            ("Energía", "eV J kJ cal kcal ft·lb BTU kWh"),
            ("Área", "mm² cm² m² ha km² in² ft² yd² ac mi²"),
            ("Velocidad", "cm/s m/s km/h ft/s mph kn Mach"),
            ("Tiempo", "µs ms s min h d sem a"),
            ("Potencia", "W kW CV hp ft·lb/min BTU/min"),
            (
                "Datos",
                "b nibble B kb Kib kB KiB Mb Mib MB MiB Gb Gib GB GiB Tb Tib TB TiB Pb Pib PB PiB Eb Eib EB EiB Zb Zib ZB \
                 ZiB Yb Yib YB YiB",
            ),
            ("Presión", "atm bar kPa mmHg Pa psi"),
            ("Ángulo", "° rad grad"),
        ];
        let have: Vec<(&str, String)> = FAMILIES
            .iter()
            .map(|f| (f.name.0, f.units.iter().map(|u| u.short.0.replace(' ', "·")).collect::<Vec<_>>().join(" ")))
            .collect();
        assert_eq!(have, want.map(|(n, u)| (n, u.to_string())));
        for f in &FAMILIES {
            assert!(f.first.0 != f.first.1 && f.first.0.max(f.first.1) < f.units.len(), "{}", f.name.0);
            for lang in [|n: (&'static str, &'static str)| n.0, |n: (&'static str, &'static str)| n.1] {
                let mut names: Vec<&str> = f.units.iter().map(|u| lang(u.name)).collect();
                names.sort_unstable();
                names.dedup();
                assert_eq!(names.len(), f.units.len(), "dos iguales en {}", f.name.0);
            }
        }
    }

    #[test]
    fn cada_medida_vale_lo_que_vale() {
        for (name, from, n, to, out) in [
            ("Longitud", "in", "1", "cm", "2.54"),
            ("Longitud", "cm", "1", "in", "0.3937007874"),
            ("Longitud", "mi", "26.2", "km", "42.1648128"),
            ("Longitud", "nmi", "1", "m", "1852"),
            ("Longitud", "km", "1", "Å", "10000000000000"),
            ("Volumen", "gal", "1", "L", "3.785411784"),
            ("Volumen", "gal RU", "1", "L", "4.54609"),
            ("Volumen", "tbsp RU", "1", "tsp RU", "3"),
            ("Volumen", "ft³", "1", "in³", "1728"),
            ("Volumen", "gal", "1", "in³", "231"),
            ("Peso y masa", "lb", "1", "kg", "0.45359237"),
            ("Peso y masa", "st", "11", "lb", "154"),
            ("Peso y masa", "kg", "70", "lb", "154.3235835"),
            ("Temperatura", "°C", "100", "°F", "212"),
            ("Temperatura", "°F", "-40", "°C", "-40"),
            ("Temperatura", "K", "0", "°C", "-273.15"),
            ("Temperatura", "K", "0", "°F", "-459.67"),
            ("Temperatura", "°F", "98.6", "°C", "37"),
            ("Temperatura", "°F", "1", "°C", "-17.22222222"),
            ("Energía", "kWh", "1", "kJ", "3600"),
            ("Energía", "kWh", "1", "BTU", "3412.141633"),
            ("Energía", "J", "1", "eV", "6.241509074e+18"),
            ("Área", "ha", "1", "ac", "2.471053815"),
            ("Área", "mi²", "1", "ac", "640"),
            ("Velocidad", "km/h", "36", "m/s", "10"),
            ("Velocidad", "mph", "60", "km/h", "96.56064"),
            ("Velocidad", "kn", "1", "km/h", "1.852"),
            ("Tiempo", "a", "1", "d", "365.25"),
            ("Tiempo", "sem", "1", "h", "168"),
            ("Potencia", "hp", "1", "W", "745.6998716"),
            ("Potencia", "CV", "100", "kW", "73.549875"),
            ("Potencia", "kW", "1", "BTU/min", "56.86902722"),
            ("Datos", "GiB", "1", "B", "1073741824"),
            ("Datos", "TB", "1", "GiB", "931.3225746"),
            ("Datos", "YiB", "1", "b", "9.671406557e+24"),
            ("Datos", "B", "1", "nibble", "2"),
            ("Presión", "atm", "1", "mmHg", "759.9998917"),
            ("Presión", "bar", "1", "psi", "14.50377377"),
            ("Ángulo", "°", "180", "rad", "3.141592654"),
            ("Ángulo", "grad", "100", "°", "90"),
        ] {
            let f = family(name);
            let got = f.convert(Num::parse(n).unwrap(), at(f, from), at(f, to)).unwrap();
            assert_eq!(got.text(digits(got), Style::Auto), out, "{n} {from} en {to}");
        }
    }

    #[test]
    fn ir_y_volver_da_lo_mismo() {
        let n = Num::parse("7.25").unwrap();
        for f in &FAMILIES {
            for (a, b) in (0..f.units.len()).flat_map(|a| (0..f.units.len()).map(move |b| (a, b))) {
                let there = f.convert(n, a, b).unwrap();
                let back = f.convert(there, b, a).unwrap();
                assert_eq!(back.text(28, Style::Auto), "7.25", "{} y {}", f.units[a].name.0, f.units[b].name.0);
            }
            assert_eq!(f.convert(n, 0, 0).unwrap(), n);
        }
    }

    #[test]
    fn se_ensena_entera_si_es_exacta() {
        let shown = |a: &str, b: &str| {
            let n = Num::parse(a).unwrap().over(Num::parse(b).unwrap()).unwrap();
            n.text(digits(n), Style::Auto)
        };
        assert_eq!(shown("1", "1024"), "0.0009765625");
        assert_eq!(shown("1234567890123", "1"), "1234567890123");
        assert_eq!(shown("1", "3"), "0.3333333333");
        // Lo que no es exacto, con dos decimales por muchos enteros que tenga.
        assert_eq!(shown("123456789012", "7"), "17636684144.57");
        assert_eq!(shown("1", "3e7"), "3.333333333e-8");
    }
}
