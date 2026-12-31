//! Los contadores de las tarjetas gráficas. Se leen con las funciones de Windows y no con su biblioteca de siempre, PDH,
//! que solo en abrirlos tarda 200 ms y ocupa 9 MB; así son 7 ms.

use crate::performance::card_names;
use crate::processes::NEAR;
use tessera_core::cpu::{Past, SETTLES_MS};
use tessera_core::engines::{Engines, Sample};
use windows::Win32::Foundation::*;
use windows::Win32::System::Performance::*;
use windows::core::{GUID, PCWSTR};

/// «GPU Engine», y de cada motor, lo que lleva usado («Running Time»).
const ENGINES: GUID = GUID::from_u128(0x978c167d_4764_4d9c_9824_14747351dc81);
const USED: u32 = 1;

pub struct Cards {
    query: HANDLE,
    room: Vec<u64>,
    /// Las que hay de verdad.
    real: Vec<u64>,
    past: Past<Sample>,
    last: Option<Engines>,
}

impl Cards {
    /// Si no se puede, el número del error.
    pub fn open() -> Result<Cards, u32> {
        /// Detrás de lo que se pide, de quién: de todos.
        #[repr(C, align(8))]
        struct Ask(PERF_COUNTER_IDENTIFIER, [u16; 4]);
        let real = card_names().into_iter().map(|(luid, _)| luid).collect();
        let past = Past::new(SETTLES_MS, NEAR);
        let mut out = Cards { query: HANDLE::default(), room: vec![], real, past, last: None };
        let good = |code: u32| if code == ERROR_SUCCESS.0 { Ok(()) } else { Err(code) };
        good(unsafe { PerfOpenQueryHandle(PCWSTR::null(), &mut out.query) })?;
        let size = size_of::<Ask>() as u32;
        let what = PERF_COUNTER_IDENTIFIER {
            CounterSetGuid: ENGINES,
            Size: size,
            CounterId: USED,
            InstanceId: u32::MAX,
            ..Default::default()
        };
        let mut ask = Ask(what, [b'*'.into(), 0, 0, 0]);
        good(unsafe { PerfAddCounters(out.query, (&raw mut ask).cast(), size) })?;
        good(ask.0.Status)?;
        Ok(out)
    }

    /// Lo que se ha usado desde hace un momento. Si no hay con qué comparar, lo último que se supo.
    pub fn read(&mut self, at: u64) -> Option<Engines> {
        let now = self.ask()?;
        if let Some(before) = self.past.base(at) {
            self.last = Some(Engines::between(before, &now, &self.real));
        }
        self.past.note(at, now);
        self.last.clone()
    }

    fn ask(&mut self) -> Option<Sample> {
        // Entre decir cuánto ocupa y pedirlo pueden salir más.
        for _ in 0..5 {
            let (mut need, room) = (0, size_of_val(&self.room[..]));
            let to = Some(self.room.as_mut_ptr().cast());
            let code = unsafe { PerfQueryCounterData(self.query, to, room as u32, &mut need) };
            let need = need as usize;
            if code == ERROR_SUCCESS.0 {
                // SAFETY: Windows lo acaba de escribir, y cualquier byte vale.
                let all = unsafe { std::slice::from_raw_parts(self.room.as_ptr().cast::<u8>(), need.min(room)) };
                return Sample::read(all);
            }
            if need <= room {
                return None;
            }
            self.room = vec![0; (need + need / 4).div_ceil(8)];
        }
        None
    }
}

impl Drop for Cards {
    fn drop(&mut self) {
        unsafe { PerfCloseQueryHandle(self.query) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// La CI tiene la tarjeta que se inventa Windows, y alguien la usa siempre: quien compone la pantalla.
    #[test]
    fn se_leen() {
        let mut c = Cards::open().unwrap_or_else(|e| panic!("{e:#x}"));
        assert_eq!(c.read(1000), None);
        std::thread::sleep(std::time::Duration::from_millis(500));
        let e = c.read(1500).unwrap();
        println!("{:?} {} {e:?}", c.real, e.whole());
        assert!((0.0..=100.0).contains(&e.whole()));
        // Tras un rato sin leer no hay con qué comparar: lo último que se supo.
        assert_eq!(c.read(60_000), Some(e));
    }
}
