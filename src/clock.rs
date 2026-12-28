//! L'ora di qui, per dire quando un file è cambiato.

use crate::lang::tr;
use crate::tf;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Local {
    pub day: (i32, u32, u32),
    pub hour: u32,
    pub minute: u32,
}

#[cfg(unix)]
pub fn local(secs: i64) -> Option<Local> {
    let t: libc::time_t = secs as _;
    // SAFETY: `tm` è una struttura di soli numeri, e i due puntatori valgono per tutta la chiamata.
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        (!libc::localtime_r(&t, &mut tm).is_null()).then_some(tm)
    }?;
    Some(Local { day: (tm.tm_year + 1900, tm.tm_mon as u32 + 1, tm.tm_mday as u32), hour: tm.tm_hour as u32, minute: tm.tm_min as u32 })
}

#[cfg(windows)]
pub fn local(secs: i64) -> Option<Local> {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    let ticks = u64::try_from(secs.checked_add(11_644_473_600)?.checked_mul(10_000_000)?).ok()?;
    let f = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let (mut utc, mut here) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    // SAFETY: tutti i puntatori sono di variabili qui sopra.
    unsafe {
        FileTimeToSystemTime(&f, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &utc, &mut here).ok()?;
    }
    Some(Local { day: (here.wYear.into(), here.wMonth.into(), here.wDay.into()), hour: here.wHour.into(), minute: here.wMinute.into() })
}

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// `2026-12-28`, che si ordina anche come testo.
pub fn date(secs: i64) -> String {
    local(secs).map_or_else(String::new, |l| format!("{:04}-{:02}-{:02}", l.day.0, l.day.1, l.day.2))
}

/// Di oggi e di ieri conta l'ora, di quest'anno il giorno, degli altri il mese.
pub fn ago(secs: i64, now: i64) -> String {
    let (Some(l), Some(n), Some(y)) = (local(secs), local(now), local(now - 86_400)) else { return String::new() };
    let hour = format!("{:02}:{:02}", l.hour, l.minute);
    let month = tr("gen feb mar apr mag giu lug ago set ott nov dic").split(' ').nth(l.day.1 as usize - 1).unwrap_or_default();
    if l.day == n.day {
        tf!("oggi {}", hour)
    } else if l.day == y.day {
        tf!("ieri {}", hour)
    } else if l.day.0 == n.day.0 {
        format!("{} {month}", l.day.2)
    } else {
        format!("{month} {}", l.day.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn near_days_say_the_hour() {
        // Mezzogiorno di qui, qualunque sia il fuso.
        let noon = {
            let t = 1_798_459_200;
            let l = local(t).unwrap();
            t - (i64::from(l.hour) - 12) * 3600 - i64::from(l.minute) * 60
        };
        let hour = |t| format!("{:02}:00", local(t).unwrap().hour);
        assert!(ago(noon - 3600, noon).ends_with(&hour(noon - 3600)) && ago(noon - 86_400, noon).ends_with("12:00"));
        assert_ne!(ago(noon - 3600, noon), ago(noon - 3600 - 86_400, noon));
        let old = ago(noon - 400 * 86_400, noon);
        assert!(old.ends_with(&local(noon - 400 * 86_400).unwrap().day.0.to_string()), "{old}");
        assert_eq!(date(noon).len(), 10);
    }
}
