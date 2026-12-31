//! Lo que usa cada proceso de las tarjetas gráficas: de dos lecturas de los contadores de Windows, cuánto se ha usado
//! cada motor y quién.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::tasks::tenths;

/// Un motor: el número que le da Windows a su tarjeta, en qué parte de ella está y cuál es.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct Spot {
    card: u64,
    part: u32,
    number: u32,
}

/// Una lectura de los contadores.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sample {
    /// Cuándo, en unidades de 100 ns.
    at: u64,
    /// Lo que lleva cada proceso en cada motor, en las mismas unidades.
    used: HashMap<(u32, Spot), u64>,
    /// Qué hace cada motor.
    kinds: BTreeMap<Spot, String>,
}

fn word(from: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*from.get(at..)?.first_chunk()?))
}

fn quad(from: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(*from.get(at..)?.first_chunk()?))
}

impl Sample {
    /// Lo que contesta Windows cuando se le pregunta por un contador y por todos los que lo llevan: primero la hora y
    /// después, de cada uno, su nombre y su cuenta.
    pub fn read(from: &[u8]) -> Option<Sample> {
        const START: usize = 48;
        const MANY: u32 = 4;
        if word(from, START + 4)? != MANY {
            return None;
        }
        let mut out = Sample { at: quad(from, 16)?, ..Sample::default() };
        let mut at = START + 24;
        for _ in 0..word(from, START + 20)? {
            let name = from.get(at + 8..at + word(from, at)? as usize)?;
            at += 8 + name.len();
            let (long, next) = (word(from, at)?, word(from, at + 4)? as usize);
            let name: Vec<u16> = name.as_chunks().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
            let name = String::from_utf16_lossy(&name);
            if let (Some((pid, spot, kind)), 8) = (parts(name.trim_end_matches('\0')), long) {
                *out.used.entry((pid, spot)).or_default() += quad(from, at + 8)?;
                out.kinds.entry(spot).or_insert_with(|| kind.into());
            }
            at += next;
        }
        Some(out)
    }
}

/// De quién es, qué motor y qué hace: «pid_1344_luid_0x00000000_0x00005C36_phys_0_eng_4_engtype_3D».
fn parts(name: &str) -> Option<(u32, Spot, &str)> {
    let (pid, rest) = name.strip_prefix("pid_")?.split_once("_luid_0x")?;
    let (high, rest) = rest.split_once("_0x")?;
    let (low, rest) = rest.split_once("_phys_")?;
    let (part, rest) = rest.split_once("_eng_")?;
    let (number, kind) = rest.split_once("_engtype_")?;
    let half = |t: &str| u32::from_str_radix(t, 16).ok().map(u64::from);
    let card = half(high)? << 32 | half(low)?;
    Some((pid.parse().ok()?, Spot { card, part: part.parse().ok()?, number: number.parse().ok()? }, kind))
}

/// Lo que se han usado los motores entre dos lecturas.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Engines {
    /// Los que hay: en qué tarjeta está cada uno, su número y qué hace.
    all: Vec<(usize, u32, String)>,
    cards: usize,
    /// Los que ha usado cada proceso: cuál, cuánto, en %, y lo que lleva.
    by: HashMap<u32, Vec<(usize, f32, u64)>>,
}

impl Engines {
    /// `real` son las tarjetas que hay de verdad. Windows se inventa otra, que hace el trabajo con el procesador: si no
    /// hay ninguna más, cuenta esa.
    pub fn between(before: &Sample, now: &Sample, real: &[u64]) -> Engines {
        let mut cards: BTreeSet<u64> = now.kinds.keys().map(|s| s.card).collect();
        if cards.iter().any(|c| real.contains(c)) {
            cards.retain(|c| real.contains(c));
        }
        let span = now.at.saturating_sub(before.at).max(1) as f64;
        let mut out = Engines { cards: cards.len(), ..Engines::default() };
        let mut places = HashMap::new();
        for (spot, kind) in &now.kinds {
            if let Some(card) = cards.iter().position(|c| *c == spot.card) {
                places.insert(*spot, out.all.len());
                out.all.push((card, spot.number, kind.clone()));
            }
        }
        for ((pid, spot), total) in &now.used {
            if let Some(place) = places.get(spot) {
                // El que no estaba ha empezado a usarlo entre las dos: cuenta entero.
                let new = total.saturating_sub(before.used.get(&(*pid, *spot)).copied().unwrap_or(0));
                out.by.entry(*pid).or_default().push((*place, (new as f64 / span * 100.0) as f32, *total));
            }
        }
        out
    }

    /// Lo que usan unos procesos entre todos, en %: lo que el motor que más usan, y cuál es. Si ahora no usan ninguno,
    /// el que más han usado.
    pub fn of(&self, pids: impl Iterator<Item = u32>) -> (f32, Option<usize>) {
        let mut sums = vec![(0.0, 0); self.all.len()];
        for (engine, load, total) in pids.filter_map(|p| self.by.get(&p)).flatten() {
            sums[*engine].0 += load;
            sums[*engine].1 += total;
        }
        let most = (0..sums.len()).max_by_key(|i| (tenths(sums[*i].0 as f64), sums[*i].1, Reverse(*i)));
        let most = most.filter(|i| sums[*i].1 > 0);
        (most.map_or(0.0, |i| sums[i].0.min(100.0)), most)
    }

    /// Lo que se usa entre todos.
    pub fn whole(&self) -> f32 {
        self.of(self.by.keys().copied()).0
    }

    /// Cómo se llama un motor. Con varias tarjetas, también cuál es la suya.
    pub fn name(&self, engine: usize, spanish: bool) -> String {
        let (card, number, kind) = &self.all[engine];
        let tr = |es: &str, en: &str| if spanish { es.to_string() } else { en.to_string() };
        let name = match kind.as_str() {
            "" => format!("{} {number}", tr("Motor", "Engine")),
            "Copy" => tr("Copia", "Copy"),
            "VideoDecode" => tr("Descodificar vídeo", "Video decode"),
            "VideoEncode" => tr("Codificar vídeo", "Video encode"),
            "VideoProcessing" => tr("Procesar vídeo", "Video processing"),
            _ => kind.replace('_', " ").replace("Compute", &tr("Cálculo", "Compute")),
        };
        if self.cards > 1 { format!("GPU {card} · {name}") } else { name }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::text::tests::Dice;

    /// Como lo contesta Windows.
    fn answer(at: u64, all: &[(String, u64)]) -> Vec<u8> {
        let mut rows = vec![];
        for (name, v) in all {
            let mut name: Vec<u8> = name.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
            name.resize(name.len().next_multiple_of(8), 0);
            rows.extend([8 + name.len() as u32, 77].into_iter().flat_map(u32::to_le_bytes));
            rows.extend(name);
            rows.extend([8u32, 16].into_iter().flat_map(u32::to_le_bytes));
            rows.extend(v.to_le_bytes());
        }
        let whole = 72 + rows.len() as u32;
        let mut out: Vec<u8> = [whole, 1, 0, 0].into_iter().flat_map(u32::to_le_bytes).collect();
        out.extend([at, 5, 6, 7].into_iter().flat_map(u64::to_le_bytes));
        out.extend([0, 4, whole - 48, 0, whole - 64, all.len() as u32].into_iter().flat_map(u32::to_le_bytes));
        out.extend(rows);
        out
    }

    /// Lo que lleva un proceso en un motor: tarjeta, número, qué hace.
    fn used(pid: u32, (card, number, kind): (u32, u32, &str), v: u64) -> (String, u64) {
        (format!("pid_{pid}_luid_0x00000000_0x{card:08X}_phys_0_eng_{number}_engtype_{kind}"), v)
    }

    const DRAWS: (u32, u32, &str) = (0xE4F8, 0, "3D");
    const COPIES: (u32, u32, &str) = (0xE4F8, 4, "Copy");

    fn sample(at: u64, all: &[(String, u64)]) -> Sample {
        Sample::read(&answer(at, all)).unwrap()
    }

    /// Medio segundo de antes a ahora.
    fn after(before: &[(String, u64)], now: &[(String, u64)], real: &[u64]) -> Engines {
        Engines::between(&sample(1_000_000, before), &sample(6_000_000, now), real)
    }

    /// Lo que se ha usado, para las pruebas de quien lo enseña: de cada uno, en qué motor y cuánto, en %.
    pub fn engines(all: &[(u32, &str, u64)]) -> Engines {
        let kinds: BTreeSet<&str> = all.iter().map(|(_, kind, _)| *kind).collect();
        let number = |kind: &str| kinds.iter().position(|k| *k == kind).unwrap() as u32;
        let all: Vec<_> = all.iter().map(|(p, kind, v)| used(*p, (9, number(kind), kind), v * 50_000)).collect();
        after(&[], &all, &[])
    }

    /// Lo que usan entre todos, redondeado, y de qué.
    fn says(e: &Engines, pids: &[u32]) -> String {
        let (load, engine) = e.of(pids.iter().copied());
        format!("{load:.1} {}", engine.map_or(String::new(), |i| e.name(i, true)))
    }

    #[test]
    fn cada_uno_lo_que_ha_usado_entre_las_dos() {
        let before = [used(10, DRAWS, 7_000_000), used(10, COPIES, 100), used(11, DRAWS, 5)];
        let now = [used(10, DRAWS, 8_000_000), used(10, COPIES, 100), used(11, DRAWS, 5), used(12, COPIES, 500_000)];
        let e = after(&before, &now, &[]);
        assert_eq!(says(&e, &[10]), "20.0 3D");
        // El que ha empezado entre las dos cuenta entero.
        assert_eq!(says(&e, &[12]), "10.0 Copia");
        // Si ahora no usa ninguno, el que más ha usado. Y del que no ha usado nada no se dice ninguno.
        assert_eq!(says(&e, &[11]), "0.0 3D");
        assert_eq!(says(&e, &[13]), "0.0 ");
        assert_eq!(says(&after(&[], &[used(1, DRAWS, 0)], &[]), &[1]), "0.0 ");
        assert_eq!(e.whole(), 20.0);
    }

    #[test]
    fn varios_juntos_valen_lo_que_su_motor_mas_ocupado() {
        let now = [
            used(1, DRAWS, 1_000_000),
            used(2, DRAWS, 1_500_000),
            used(2, COPIES, 2_000_000),
            used(3, DRAWS, 4_000_000),
        ];
        let e = after(&[], &now, &[]);
        assert_eq!((says(&e, &[2]), says(&e, &[1, 2])), ("40.0 Copia".into(), "50.0 3D".into()));
        // Las cuentas de Windows a veces se pasan un poco.
        assert_eq!((says(&e, &[1, 2, 3]), e.whole()), ("100.0 3D".into(), 100.0));
        // Una diferencia que no se lee no cambia de motor.
        let near = [used(1, DRAWS, 1_000_100), used(1, COPIES, 1_000_000)];
        let far = [used(1, DRAWS, 1_000_000), used(1, COPIES, 1_000_100)];
        let old = [used(1, DRAWS, 0), used(1, COPIES, 0)];
        let more = |all: &[(String, u64)]| all.iter().map(|(n, v)| (n.clone(), v + 9)).collect::<Vec<_>>();
        assert_eq!(says(&after(&old, &near, &[]), &[1]), "20.0 3D");
        assert_eq!(says(&after(&more(&old), &far, &[]), &[1]), "20.0 Copia");
    }

    #[test]
    fn la_tarjeta_que_se_inventa_windows_solo_cuenta_si_no_hay_otra() {
        let made_up = (0x5C36, 0, "3D");
        let now = [used(1, made_up, 3_000_000), used(1, DRAWS, 1_000_000)];
        assert_eq!(says(&after(&[], &now, &[0xE4F8]), &[1]), "20.0 3D");
        assert_eq!(says(&after(&[], &now[..1], &[0xE4F8]), &[1]), "60.0 3D");
        assert_eq!(says(&after(&[], &now[..1], &[]), &[1]), "60.0 3D");
        assert_eq!(after(&[], &now, &[0xE4F8]).whole(), 20.0);
        // El número de una tarjeta son dos mitades.
        let high = ("pid_1_luid_0x00000002_0x0000E4F8_phys_0_eng_0_engtype_3D".into(), 1_000_000);
        assert_eq!(says(&after(&[], &[high, used(1, made_up, 3_000_000)], &[0x2_0000_E4F8]), &[1]), "20.0 3D");
    }

    #[test]
    fn como_se_llama_cada_motor() {
        let all = ["3D", "Copy", "VideoDecode", "VideoEncode", "VideoProcessing", "Compute_1", "High Priority 3D", ""];
        let now: Vec<_> = (0..).zip(all).map(|(n, kind)| used(n, (7, n, kind), 9)).collect();
        let names = |e: &Engines, spanish| -> Vec<String> {
            (0..8).map(|p| e.name(e.of([p].into_iter()).1.unwrap(), spanish)).collect()
        };
        let one = after(&[], &now, &[]);
        let spanish =
            ["3D", "Copia", "Descodificar vídeo", "Codificar vídeo", "Procesar vídeo", "Cálculo 1", "High Priority 3D"];
        assert_eq!(
            (&names(&one, true)[..7], names(&one, true)[7].as_str()),
            (&spanish.map(String::from)[..], "Motor 7")
        );
        assert_eq!(names(&one, false)[5..], ["Compute 1", "High Priority 3D", "Engine 7"]);
        // Con dos tarjetas, cada una con su número.
        let two = after(&[], &[now, vec![used(20, (3, 1, "Copy"), 9)]].concat(), &[]);
        assert_eq!((says(&two, &[20]), says(&two, &[1])), ("0.0 GPU 0 · Copia".into(), "0.0 GPU 1 · Copia".into()));
    }

    #[test]
    fn lo_que_no_se_entiende_no_hace_dano() {
        let all = [
            used(1, DRAWS, 500_000),
            ("_Total".into(), 9),
            ("".into(), 9),
            ("pid_1_luid_0x0_0xZ_phys_0_eng_0_engtype_3D".into(), 9),
            ("pid_1_luid_0x0_0x1_phys_0_eng__engtype_3D".into(), 9),
            used(2, COPIES, 1_000_000),
        ];
        let whole = answer(9, &all);
        assert_eq!(Sample::read(&whole).unwrap().used.len(), 2);
        // Cortado por cualquier sitio, de otra clase y con cualquier cosa dentro.
        assert!((0..whole.len()).all(|n| Sample::read(&whole[..n]).is_none()));
        let mut other = whole.clone();
        other[52] = 0;
        assert_eq!(Sample::read(&other), None);
        let mut dice = Dice::new(7);
        for _ in 0..20_000 {
            let mut bad = whole.clone();
            for _ in 0..=dice.below(4) {
                let at = dice.below(bad.len());
                bad[at] = dice.below(256) as u8;
            }
            let _ = Sample::read(&bad);
        }
    }
}
