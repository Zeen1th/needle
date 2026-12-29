//! Opt-in, bounded Unicode text history. Never persisted or included in launch history.
use super::*;
use windows_sys::Win32::System::{DataExchange::*, Memory::*};
const TEXT_FORMAT: u32 = 13;
const MAX: usize = 4096;

struct Open;
impl Open {
    fn try_open(hwnd: HWND) -> Option<Self> {
        (unsafe { OpenClipboard(hwnd) } != 0)
            .then_some(())
            .map(|_| Self)
    }
}
impl Drop for Open {
    fn drop(&mut self) {
        unsafe {
            CloseClipboard();
        }
    }
}

pub fn copy(hwnd: HWND, text: &str) -> bool {
    let data = wide(text);
    let Some(_guard) = Open::try_open(hwnd) else {
        return false;
    };
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, data.len() * 2);
        if memory.is_null() {
            return false;
        }
        let ptr = GlobalLock(memory).cast::<u16>();
        if !ptr.is_null() {
            std::ptr::copy_nonoverlapping(data.as_ptr(), ptr, data.len());
            GlobalUnlock(memory);
            if EmptyClipboard() != 0 && !SetClipboardData(TEXT_FORMAT, memory).is_null() {
                return true;
            }
        }
        GlobalFree(memory);
        false
    }
}

#[derive(Default)]
pub struct Clips {
    active: bool,
    pub items: Vec<String>,
}
impl Clips {
    pub fn listen(&mut self, hwnd: HWND, enabled: bool) -> bool {
        if enabled == self.active {
            return true;
        }
        if enabled {
            self.active = unsafe { AddClipboardFormatListener(hwnd) } != 0;
            return self.active;
        }
        unsafe {
            RemoveClipboardFormatListener(hwnd);
        }
        self.active = false;
        self.items.clear();
        true
    }
    fn push(&mut self, s: String) {
        if s.trim().is_empty() || s.encode_utf16().count() > MAX {
            return;
        }
        self.items.retain(|old| old != &s);
        self.items.insert(0, s);
        self.items.truncate(20);
    }
    pub fn update(&mut self, hwnd: HWND) {
        if !self.active {
            return;
        }
        let Some(_guard) = Open::try_open(hwnd) else {
            return;
        };
        // Skip protected copies, including requests to keep text out of Windows history.
        unsafe {
            for label in [
                w!("ExcludeClipboardContentFromMonitorProcessing"),
                w!("CanIncludeInClipboardHistory"),
                w!("Clipboard Viewer Ignore"),
                w!("CanUploadToCloudClipboard"),
            ] {
                if IsClipboardFormatAvailable(RegisterClipboardFormatW(label)) != 0 {
                    return;
                }
            }
            if IsClipboardFormatAvailable(TEXT_FORMAT) == 0 {
                return;
            }
            let handle = GetClipboardData(TEXT_FORMAT);
            if handle.is_null() {
                return;
            }
            let size = GlobalSize(handle) / 2;
            let data = GlobalLock(handle).cast::<u16>();
            if data.is_null() {
                return;
            }
            let values = std::slice::from_raw_parts(data, size.min(MAX + 1));
            let text = values
                .iter()
                .position(|c| *c == 0)
                .and_then(|n| String::from_utf16(&values[..n]).ok());
            GlobalUnlock(handle);
            if let Some(s) = text {
                self.push(s);
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_is_bounded_and_deduplicated() {
        let mut clips = Clips::default();
        for i in 0..25 {
            clips.push(i.to_string());
        }
        clips.push("12".into());
        clips.push("X".repeat(MAX + 1));
        assert_eq!(clips.items.len(), 20);
        assert_eq!(clips.items[0], "12");
        assert_eq!(clips.items.last().unwrap(), "5");
        assert!(!clips.active);
    }
}
