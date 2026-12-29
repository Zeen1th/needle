use super::*;
use std::{fs, io::Read, path::Path};
use windows_sys::Win32::Graphics::GdiPlus::*;

struct Image(HBITMAP);
impl Drop for Image {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.0);
        }
    }
}
fn image(path: &Path, bounds: RECT) -> Option<Image> {
    let mut token = 0;
    let options = GdiplusStartupInput {
        GdiplusVersion: 1,
        SuppressExternalCodecs: 1,
        ..Default::default()
    };
    // Decode only on request. The native bitmap belongs to the dialog for its lifetime.
    unsafe {
        if GdiplusStartup(&mut token, &options, null_mut()) != 0 {
            return None;
        }
        let (mut raw, mut thumb, mut bitmap) = (null_mut(), null_mut(), null_mut());
        let (mut w, mut h) = (0, 0);
        if GdipLoadImageFromFile(wide(&path.to_string_lossy()).as_ptr(), &mut raw) == 0
            && GdipGetImageWidth(raw, &mut w) == 0
            && GdipGetImageHeight(raw, &mut h) == 0
            && w > 0
            && h > 0
            && w as u64 * h as u64 <= 24_000_000
        {
            let factor = 1f64
                .min(bounds.right as f64 / w as f64)
                .min(bounds.bottom as f64 / h as f64);
            if GdipGetImageThumbnail(
                raw,
                ((w as f64 * factor) as u32).max(1),
                ((h as f64 * factor) as u32).max(1),
                &mut thumb,
                0,
                null_mut(),
            ) == 0
            {
                GdipCreateHBITMAPFromBitmap(thumb.cast(), &mut bitmap, 0xffeeeeee);
            }
        }
        if !thumb.is_null() {
            GdipDisposeImage(thumb);
        }
        if !raw.is_null() {
            GdipDisposeImage(raw);
        }
        GdiplusShutdown(token);
        (!bitmap.is_null()).then(|| Image(bitmap))
    }
}
fn read(path: &Path, dir: bool) -> Option<String> {
    if dir {
        let mut names: Vec<_> = fs::read_dir(path)
            .ok()?
            .take(65)
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        if names.is_empty() {
            return Some("Empty folder".into());
        }
        let more = names.len() > 64;
        names.truncate(64);
        names.sort_unstable();
        if more {
            names.push("…".into());
        }
        return Some(names.join("\r\n"));
    }
    let mut bytes = vec![];
    fs::File::open(path)
        .ok()?
        .take(16384)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.contains(&0) {
        return None;
    }
    let text = String::from_utf8_lossy(&bytes);
    Some(
        text.trim_start_matches('\u{feff}')
            .replace("\r\n", "\n")
            .replace('\n', "\r\n"),
    )
}
struct Preview<'a> {
    hit: &'a Hit,
    bitmap: Option<Image>,
}
impl Preview<'_> {
    fn init(&mut self, hwnd: HWND) {
        let (path, dir) = self.hit;
        let label = |id, text: &str| unsafe { SetDlgItemTextW(hwnd, id, wide(text).as_ptr()) };
        label(181, &path.to_string_lossy());
        let image_control = unsafe { GetDlgItem(hwnd, 184) };
        unsafe {
            ShowWindow(image_control, SW_HIDE);
        }
        label(183, "No preview available.");
        let std::result::Result::Ok(meta) = path.symlink_metadata() else {
            return;
        };
        let detail = if *dir {
            "Folder".into()
        } else {
            format!("{} bytes", comma(meta.len()))
        };
        label(
            182,
            &format!(
                "{detail}     ·     Modified {}",
                needle::attributes::local_date(&meta)
            ),
        );
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_REPARSE_POINT,
        };
        if meta.file_attributes() & (FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            return;
        }
        let ext = path
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        if !*dir
            && matches!(
                ext.as_str(),
                "png" | "jpg" | "jpeg" | "gif" | "bmp" | "tif" | "tiff"
            )
            && meta.len() < 16 * 1024 * 1024
        {
            unsafe {
                let mut rect = RECT::default();
                GetClientRect(image_control, &mut rect);
                if let Some(bitmap) = image(path, rect) {
                    ShowWindow(GetDlgItem(hwnd, 183), SW_HIDE);
                    SendMessageW(
                        image_control,
                        STM_SETIMAGE,
                        IMAGE_BITMAP as usize,
                        bitmap.0 as isize,
                    );
                    ShowWindow(image_control, SW_SHOW);
                    self.bitmap = Some(bitmap);
                }
            }
        } else if let Some(text) = read(path, *dir) {
            label(183, &text);
        }
    }
}
unsafe extern "system" fn preview_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
    unsafe {
        if msg == WM_INITDIALOG {
            (*(lp as *mut Preview)).init(hwnd);
            return 1;
        }
        if msg == WM_CLOSE || (msg == WM_COMMAND && matches!((wp & 65535) as i32, IDOK | IDCANCEL))
        {
            EndDialog(hwnd, 0);
            return 1;
        }
    }
    0
}
pub fn show(hwnd: HWND, hit: &Hit) {
    let mut p = Preview { hit, bitmap: None };
    unsafe {
        DialogBoxParamW(
            GetModuleHandleW(null()),
            104usize as _,
            hwnd,
            Some(preview_proc),
            &mut p as *mut _ as isize,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn text_folder_and_bitmap_preview() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("notes");
        fs::write(&file, "one\ntwo").unwrap();
        assert_eq!(read(&file, false).unwrap(), "one\r\ntwo");
        assert_eq!(read(tmp.path(), true).unwrap(), "notes");
        let bounds = RECT {
            right: 96,
            bottom: 64,
            ..Default::default()
        };
        assert!(image(Path::new("assets/needle.png"), bounds).is_some());
    }
}
