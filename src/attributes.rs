//! Fixed-width side table in hit order. Ordinary name searches never read these pages.
use std::{fs::Metadata, os::windows::fs::MetadataExt};
use windows_sys::Win32::{
    Foundation::{FILETIME, SYSTEMTIME},
    System::{
        SystemInformation::GetLocalTime,
        Time::{
            FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime,
            TzSpecificLocalTimeToSystemTime,
        },
    },
};

pub const WIDTH: usize = 12;
pub type Packed = [u8; WIDTH];
const EPOCH: u64 = 11_644_473_600;
fn seconds(t: u64) -> u32 {
    (t / 10_000_000).saturating_sub(EPOCH).min(u32::MAX as u64) as u32
}
pub fn pack(meta: &Metadata) -> Packed {
    let mut bytes = [0; WIDTH];
    let len = if meta.is_dir() { u64::MAX } else { meta.len() };
    bytes[..8].copy_from_slice(&len.to_le_bytes());
    bytes[8..].copy_from_slice(&seconds(meta.last_write_time()).to_le_bytes());
    bytes
}
pub fn local_date(meta: &Metadata) -> String {
    let stamp = meta.last_write_time();
    let ft = FILETIME {
        dwLowDateTime: stamp as u32,
        dwHighDateTime: (stamp >> 32) as u32,
    };
    let mut utc = SYSTEMTIME::default();
    let mut local = SYSTEMTIME::default();
    unsafe {
        if FileTimeToSystemTime(&ft, &mut utc) == 0
            || SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) == 0
        {
            return String::from("Unavailable");
        }
    }
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        local.wYear, local.wMonth, local.wDay, local.wHour, local.wMinute
    )
}
fn midnight(local: SYSTEMTIME) -> Option<u32> {
    let mut utc = SYSTEMTIME::default();
    let mut ft = FILETIME::default();
    unsafe {
        if TzSpecificLocalTimeToSystemTime(std::ptr::null(), &local, &mut utc) == 0
            || SystemTimeToFileTime(&utc, &mut ft) == 0
        {
            return None;
        }
    }
    Some(seconds(
        (ft.dwHighDateTime as u64) << 32 | ft.dwLowDateTime as u64,
    ))
}
fn day(local: SYSTEMTIME, offset: i64) -> Option<u32> {
    // Shift calendar days first so both midnights use their own daylight offset.
    let mut ft = FILETIME::default();
    let mut date = SYSTEMTIME::default();
    unsafe {
        if SystemTimeToFileTime(&local, &mut ft) == 0 {
            return None;
        }
        let ticks = ((ft.dwHighDateTime as i64) << 32 | ft.dwLowDateTime as i64)
            .checked_add(offset * 864_000_000_000)?;
        ft.dwLowDateTime = ticks as u32;
        ft.dwHighDateTime = (ticks >> 32) as u32;
        if FileTimeToSystemTime(&ft, &mut date) == 0 {
            return None;
        }
    }
    midnight(date)
}

#[derive(Default, Debug)]
pub struct Conditions {
    size: Option<(u64, u64)>,
    date: Option<(u32, u32)>,
}
impl Conditions {
    pub fn active(&self) -> bool {
        self.size.is_some() || self.date.is_some()
    }
    pub fn size(&mut self, value: &str) -> Option<()> {
        let op = [">=", "<=", ">", "<", "="]
            .into_iter()
            .find(|s| value.starts_with(s))
            .unwrap_or("");
        let val = &value[op.len()..];
        let end = val
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(val.len());
        let number = val[..end].parse::<f64>().ok()?;
        let scale = match &val[end..] {
            "" | "b" => 1,
            "k" | "kb" | "kib" => 1 << 10,
            "m" | "mb" | "mib" => 1 << 20,
            "g" | "gb" | "gib" => 1u64 << 30,
            "t" | "tb" | "tib" => 1u64 << 40,
            _ => return None,
        };
        let bytes = number * scale as f64;
        if !bytes.is_finite() || bytes >= u64::MAX as f64 {
            return None;
        }
        let n = bytes.round() as u64;
        let (lo, hi) = self.size.unwrap_or((0, u64::MAX - 1));
        self.size = Some(match op {
            ">" => (lo.max(n.checked_add(1)?), hi),
            ">=" => (lo.max(n), hi),
            "<" => (lo, hi.min(n.checked_sub(1)?)),
            "<=" => (lo, hi.min(n)),
            _ => (lo.max(n), hi.min(n)),
        });
        Some(())
    }
    pub fn modified(&mut self, value: &str) -> Option<()> {
        let mut now = SYSTEMTIME::default();
        unsafe { GetLocalTime(&mut now) };
        let mut local = SYSTEMTIME {
            wYear: now.wYear,
            wMonth: now.wMonth,
            wDay: now.wDay,
            ..Default::default()
        };
        let (first, last) = match value {
            "today" => (0, 1),
            "yesterday" => (-1, 0),
            "week" => (-6, 1),
            s if s.ends_with('d') => {
                let n = s.strip_suffix('d')?.parse::<u16>().ok()?;
                if !(1..=36500).contains(&n) {
                    return None;
                }
                (1 - i64::from(n), 1)
            }
            s => {
                let mut parts = s.split('-');
                local.wYear = parts.next()?.parse().ok()?;
                local.wMonth = parts.next()?.parse().ok()?;
                local.wDay = parts.next()?.parse().ok()?;
                if parts.next().is_some() || !(1970..=2105).contains(&local.wYear) {
                    return None;
                }
                (0, 1)
            }
        };
        let (lo, hi) = self.date.unwrap_or((0, u32::MAX));
        self.date = Some((lo.max(day(local, first)?), hi.min(day(local, last)?)));
        Some(())
    }
    pub fn matches(&self, data: &[u8]) -> bool {
        if let Some((lo, hi)) = self.size {
            let n = u64::from_le_bytes(data[..8].try_into().unwrap());
            if n < lo || n > hi {
                return false;
            }
        }
        if let Some((lo, hi)) = self.date {
            let date = u32::from_le_bytes(data[8..12].try_into().unwrap());
            if date < lo || date >= hi {
                return false;
            }
        }
        true
    }
}
