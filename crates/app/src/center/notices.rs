//! Los avisos que guarda Windows: leerlos, quitarlos y saber si queda alguno de los nuevos.

use super::{Part, Post, every};
use crate::arrivals::Arrivals;
use crate::index;
use std::collections::HashMap;
use std::time::Duration;
use tessera_core::center::{Ask, Tell};
use tessera_core::notices::{Notice, stamp};
use tessera_core::template::Time;
use windows::UI::Notifications::Management::{UserNotificationListener, UserNotificationListenerAccessStatus};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds, UserNotification};
use windows::Win32::Foundation::{E_ACCESSDENIED, FILETIME, SYSTEMTIME};
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
use windows::core::Result;

/// Lo que se enseña de lo que dice uno.
const LONG: usize = 400;

/// Los que ya se han leído, por su número. Lo que dice uno no cambia, y saber de quién es tarda.
struct Known(HashMap<u32, Notice>);

impl Known {
    fn new(all: Vec<Notice>) -> Self {
        Self(all.into_iter().map(|n| (n.id, n)).collect())
    }

    /// Los que hay ahora. `is` dice el número y la hora de uno, y `read` lee lo que falta.
    fn all<N>(
        &mut self,
        now: Vec<N>,
        is: impl Fn(&N) -> Option<(u32, i64)>,
        mut read: impl FnMut(&N) -> Option<Notice>,
    ) -> Vec<Notice> {
        let all: Vec<_> = now
            .iter()
            .filter_map(|n| {
                let (id, at) = is(n)?;
                self.0.remove(&id).filter(|k| k.at == at).or_else(|| read(n))
            })
            .collect();
        *self = Self::new(all.clone());
        all
    }
}

pub struct Listener {
    /// Ninguno si Windows no deja leerlos.
    own: Option<UserNotificationListener>,
    known: Known,
    /// Los programas que se pueden abrir, y los que no.
    opens: HashMap<String, bool>,
}

impl Listener {
    /// `known`, los que ya se sabían.
    pub fn open(post: Post, known: Vec<Notice>) -> Self {
        follow(post);
        Self { own: UserNotificationListener::Current().ok(), known: Known::new(known), opens: HashMap::new() }
    }

    fn all(&mut self) -> Result<Vec<Notice>> {
        let is = |n: &UserNotification| Some((n.Id().ok()?, came(n)));
        Ok(self.known.all(list(self.own.as_ref())?, is, |n| read(n, &mut self.opens).ok()))
    }
}

/// Los que hay ahora.
fn list(own: Option<&UserNotificationListener>) -> Result<Vec<UserNotification>> {
    // El permiso se puede dar y quitar mientras se mira.
    let own = own.filter(|o| o.GetAccessStatus() == Ok(UserNotificationListenerAccessStatus::Allowed));
    let all = own.ok_or(E_ACCESSDENIED)?.GetNotificationsAsync(NotificationKinds::Toast)?.join()?;
    Ok(all.into_iter().collect())
}

fn read(n: &UserNotification, opens: &mut HashMap<String, bool>) -> Result<Notice> {
    let info = n.AppInfo();
    let from = |i: &windows::ApplicationModel::AppInfo| {
        Result::Ok((i.AppUserModelId()?.to_string_lossy(), i.DisplayInfo()?.DisplayName()?.to_string_lossy()))
    };
    // Los que no son de ningún programa los pone Windows.
    let (aumid, app) = info.and_then(|i| from(&i)).unwrap_or_else(|_| (String::new(), "Windows".into()));
    let opens = !aumid.is_empty() && *opens.entry(aumid.clone()).or_insert_with_key(|id| index::named(id).is_some());
    let mut texts = texts(n)?.into_iter();
    let title = texts.next().unwrap_or_default();
    let body = texts.collect::<Vec<_>>().join("\n").chars().take(LONG).collect();
    Ok(Notice { id: n.Id()?, app, aumid, title, body, at: came(n), opens })
}

/// Cuándo llegó.
fn came(n: &UserNotification) -> i64 {
    n.CreationTime().and_then(|t| local(t.universal_time)).unwrap_or_default()
}

/// Lo que dice uno: lo primero, su título. Quién lo manda no viene aquí.
fn texts(n: &UserNotification) -> Result<Vec<String>> {
    let look = n.Notification()?.Visual()?;
    let usual = KnownNotificationBindings::ToastGeneric().and_then(|t| look.GetBinding(&t));
    let all = usual.or_else(|_| look.Bindings()?.GetAt(0))?.GetTextElements()?;
    let all = all.into_iter().filter_map(|t| t.Text().ok()).map(|t| t.to_string_lossy());
    Ok(all.filter(|t| !t.trim().is_empty()).collect())
}

/// Un momento contado como lo cuenta Windows, en la hora del equipo.
fn local(universal: i64) -> Result<i64> {
    let of = FILETIME { dwLowDateTime: universal as u32, dwHighDateTime: (universal >> 32) as u32 };
    let (mut there, mut here) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        FileTimeToSystemTime(&of, &mut there)?;
        SystemTimeToTzSpecificLocalTime(None, &there, &mut here)?;
    }
    Ok(stamp(&Time {
        year: here.wYear,
        month: here.wMonth,
        day: here.wDay,
        weekday: here.wDayOfWeek,
        hour: here.wHour,
        minute: here.wMinute,
        second: here.wSecond,
    }))
}

/// Avisa al momento cuando llega uno.
fn follow(post: Post) {
    std::thread::spawn(move || {
        let arrivals = Arrivals::open();
        while arrivals.as_ref().is_some_and(Arrivals::wait) {
            post.stir();
        }
    });
}

impl Part for Listener {
    /// De los que se quitan en otro sitio, y de si se deja leerlos, Windows no avisa.
    const EVERY: Option<Duration> = Some(Duration::from_secs(2));

    fn look(&mut self, say: &mut dyn FnMut(Tell)) {
        say(Tell::Notices(self.all().ok()));
    }

    fn does(&mut self, a: &Ask) -> Result<()> {
        let (Ask::Dismiss(ids), Some(own)) = (a, &self.own) else { return Ok(()) };
        every(ids.iter().map(|id| own.RemoveNotification(*id)))
    }
}

/// Si queda alguno de los que llegaron después de una hora, contada como lo hace Windows.
pub struct Newer(pub i64);

impl Part for Newer {
    fn look(&mut self, say: &mut dyn FnMut(Tell)) {
        let all = list(UserNotificationListener::Current().ok().as_ref()).unwrap_or_default();
        say(Tell::News(all.iter().any(|n| n.CreationTime().is_ok_and(|t| t.universal_time > self.0))));
    }

    fn does(&mut self, _: &Ask) -> Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Uno de los que da Windows: su número y cuándo llegó.
    type Raw = (u32, i64);

    #[test]
    fn solo_se_lee_lo_que_dicen_los_que_no_se_conocen() {
        let notice = |id, at, title: &str| Notice { id, at, title: title.into(), ..Default::default() };
        let mut known = Known::new(vec![notice(1, 10, "uno"), notice(2, 20, "dos"), notice(3, 30, "tres")]);
        let all = |known: &mut Known, now: &[Raw]| {
            let mut read = vec![];
            // El 9 no se deja leer.
            let list = known.all(
                now.to_vec(),
                |n| Some(*n).filter(|n| n.0 != 8),
                |n| {
                    read.push(n.0);
                    (n.0 != 9).then(|| notice(n.0, n.1, "leído"))
                },
            );
            (list, read)
        };
        // Como los da Windows, y lo que ya se sabía no se lee.
        let (list, read) = all(&mut known, &[(3, 30), (4, 40), (1, 10), (9, 90), (8, 80)]);
        assert_eq!(list, [notice(3, 30, "tres"), notice(4, 40, "leído"), notice(1, 10, "uno")]);
        assert_eq!(read, [4, 9]);
        // El que se fue se olvida, y uno con el mismo número y otra hora es otro.
        let (list, read) = all(&mut known, &[(2, 20), (1, 11), (4, 40)]);
        assert_eq!(list, [notice(2, 20, "leído"), notice(1, 11, "leído"), notice(4, 40, "leído")]);
        assert_eq!(read, [2, 1]);
        assert!(all(&mut known, &[(2, 20), (1, 11), (4, 40)]).1.is_empty());
    }
}
