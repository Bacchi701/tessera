//! Los avisos que guarda Windows: leerlos y quitarlos.

use super::{Part, every};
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

pub struct Listener {
    /// Ninguno si Windows no deja leerlos.
    own: Option<UserNotificationListener>,
    /// Los programas que se pueden abrir, y los que no.
    opens: HashMap<String, bool>,
}

impl Listener {
    pub fn open() -> Self {
        Self { own: UserNotificationListener::Current().ok(), opens: HashMap::new() }
    }

    fn all(&mut self) -> Result<Vec<Notice>> {
        // El permiso se puede dar y quitar mientras se mira.
        let own =
            self.own.as_ref().filter(|o| o.GetAccessStatus() == Ok(UserNotificationListenerAccessStatus::Allowed));
        let all = own.ok_or(E_ACCESSDENIED)?.GetNotificationsAsync(NotificationKinds::Toast)?.join()?;
        Ok(all.into_iter().filter_map(|n| self.read(&n).ok()).collect())
    }

    fn read(&mut self, n: &UserNotification) -> Result<Notice> {
        let info = n.AppInfo();
        let from = |i: &windows::ApplicationModel::AppInfo| {
            Result::Ok((i.AppUserModelId()?.to_string_lossy(), i.DisplayInfo()?.DisplayName()?.to_string_lossy()))
        };
        // Los que no son de ningún programa los pone Windows.
        let (aumid, app) = info.and_then(|i| from(&i)).unwrap_or_else(|_| (String::new(), "Windows".into()));
        let opens =
            !aumid.is_empty() && *self.opens.entry(aumid.clone()).or_insert_with_key(|id| index::named(id).is_some());
        let mut texts = texts(n)?.into_iter();
        let title = texts.next().unwrap_or_default();
        let body = texts.collect::<Vec<_>>().join("\n").chars().take(LONG).collect();
        let at = n.CreationTime().and_then(|t| local(t.universal_time)).unwrap_or_default();
        Ok(Notice { id: n.Id()?, app, aumid, title, body, at, opens })
    }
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

impl Part for Listener {
    /// A un programa sin empaquetar Windows no le avisa de los que llegan.
    const EVERY: Option<Duration> = Some(Duration::from_secs(2));

    fn look(&mut self, say: &mut dyn FnMut(Tell)) {
        say(Tell::Notices(self.all().ok()));
    }

    fn does(&mut self, a: &Ask) -> Result<()> {
        let (Ask::Dismiss(ids), Some(own)) = (a, &self.own) else { return Ok(()) };
        every(ids.iter().map(|id| own.RemoveNotification(*id)))
    }
}
