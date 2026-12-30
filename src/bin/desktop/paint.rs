use super::*;
use std::cell::RefCell;
use windows_sys::Win32::UI::Controls::EM_GETSEL;
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};

pub const BG: u32 = 0x1B2030;
pub const TEXT: u32 = 0xF3F5FA;
const MUTED: u32 = 0xA6ADBD;
const ACTIVE: u32 = 0x2B3140;
const ACCENT: u32 = 0x4CC2FF;
const LINE: u32 = 0x313747;

thread_local! {
    static HINT:RefCell<String>=const {RefCell::new(String::new())};
}

pub fn hint(edit: HWND, view: &View) {
    let (scope, body) = Scope::split(&view.input);
    let text = if let Some(mode) = &view.mode
        && view.body().is_empty()
    {
        mode.hint()
    } else if view.input.is_empty() {
        "Search files and apps   ·   F1 filters   ·   ? tools".to_owned()
    } else if scope != Scope::All && body.is_empty() {
        if scope == Scope::Favorites {
            "  ·  Favorites".to_owned()
        } else {
            "  ·  Recent items".to_owned()
        }
    } else if !view.literal_bang()
        && let Some((filter, rest)) = filters::split(body)
        && rest.is_empty()
    {
        if filter.kind == filters::Kind::Extension {
            "pdf;docx report".to_owned()
        } else {
            format!("  ·  {} only", filter.label)
        }
    } else {
        view.completion()
            .and_then(|name| name.get(view.input.trim_start().len()..).map(String::from))
            .unwrap_or_default()
    };
    HINT.with(|s| {
        *s.borrow_mut() = text;
    });
    unsafe {
        InvalidateRect(edit, null(), 1);
    }
}

pub fn install(edit: HWND) {
    unsafe {
        SetWindowSubclass(edit, Some(edit_proc), 1, 0);
    }
}

// Draw a suggestion after the native caret. Its text never enters the query until Tab.
unsafe extern "system" fn edit_proc(
    edit: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    unsafe {
        if msg == WM_SETTEXT && !NORMALIZING.get() {
            REPLACED.set(true);
        }
        let result = DefSubclassProc(edit, msg, wp, lp);
        if msg != WM_PAINT && msg != WM_PRINTCLIENT {
            return result;
        }
        HINT.with(|cell| {
            let text = cell.borrow();
            if text.is_empty() {
                return;
            }
            let length = GetWindowTextLengthW(edit);
            let selection = SendMessageW(edit, EM_GETSEL, 0, 0) as u32;
            if length > 0
                && ((selection & 65535) as i32 != length || (selection >> 16) as i32 != length)
            {
                return;
            }
            let dc = if msg == WM_PRINTCLIENT {
                wp as HDC
            } else {
                GetDC(edit)
            };
            if dc.is_null() {
                return;
            }
            let saved = SaveDC(dc);
            SelectObject(dc, SendMessageW(edit, WM_GETFONT, 0, 0) as HFONT);
            let mut rect = RECT::default();
            GetClientRect(edit, &mut rect);
            let mut size = SIZE::default();
            let mut entered = vec![0u16; length as usize + 1];
            GetWindowTextW(edit, entered.as_mut_ptr(), length + 1);
            GetTextExtentPoint32W(dc, entered.as_ptr(), length, &mut size);
            rect.left = size.cx + 2;
            if rect.left < rect.right {
                SetBkMode(dc, TRANSPARENT as i32);
                SetTextColor(dc, rgb(if length == 0 { 0x9CA7BA } else { 0x969EAF }));
                DrawTextW(
                    dc,
                    wide(&text).as_ptr(),
                    -1,
                    &mut rect,
                    DT_LEFT | DT_SINGLELINE | DT_TOP | DT_NOPREFIX | DT_END_ELLIPSIS,
                );
            }
            RestoreDC(dc, saved);
            if msg == WM_PAINT {
                ReleaseDC(edit, dc);
            }
        });
        result
    }
}

fn subtitle(hit: &Hit) -> String {
    let (path, directory) = hit;
    if !directory && is_link(path) {
        return if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("url"))
        {
            "Internet shortcut".into()
        } else {
            "Application shortcut".into()
        };
    }
    path.parent().unwrap_or(path).to_string_lossy().into_owned()
}

// Double-buffer the list in a memory DC. Only the search box is a child control.
pub struct Canvas {
    pub dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    pub fonts: [HFONT; 10],
    dpi: i32,
}
impl Canvas {
    pub fn s(&self, n: i32) -> i32 {
        scale(n, self.dpi)
    }
    pub fn new(hwnd: HWND, dpi: i32) -> Self {
        Self::sized(hwnd, dpi, W, H)
    }
    pub fn sized(hwnd: HWND, dpi: i32, width: i32, height: i32) -> Self {
        // SAFETY: every created GDI object is owned until the matching Drop below.
        unsafe {
            let screen = GetDC(hwnd);
            let dc = CreateCompatibleDC(screen);
            let bitmap = CreateCompatibleBitmap(screen, scale(width, dpi), scale(height, dpi));
            ReleaseDC(hwnd, screen);
            let previous = SelectObject(dc, bitmap);
            SetBkMode(dc, TRANSPARENT as i32);
            let fonts = [
                (13, 400),
                (14, 600),
                (16, 600),
                (18, 400),
                (19, 400),
                (16, 400),
                (25, 600),
                (14, 400),
                (18, 600),
                (15, 500),
            ]
            .map(|(size, weight)| {
                let face = if size == 19 || size == 15 {
                    w!("Segoe Fluent Icons")
                } else {
                    w!("Segoe UI")
                };
                CreateFontW(
                    -scale(size, dpi),
                    0,
                    0,
                    0,
                    weight,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET as u32,
                    0,
                    0,
                    CLEARTYPE_QUALITY as u32,
                    0,
                    face,
                )
            });
            Self {
                dc,
                bitmap,
                previous,
                fonts,
                dpi,
            }
        }
    }
    fn rect(&self, x: i32, y: i32, r: i32, b: i32) -> RECT {
        RECT {
            left: self.s(x),
            top: self.s(y),
            right: self.s(r),
            bottom: self.s(b),
        }
    }
    pub fn fill(&self, coords: [i32; 4], color: u32) {
        let [x, y, r, b] = coords;
        // SAFETY: DC and stock brush are valid for the duration of the draw.
        unsafe {
            SetDCBrushColor(self.dc, rgb(color));
            FillRect(self.dc, &self.rect(x, y, r, b), GetStockObject(DC_BRUSH));
        }
    }
    pub fn text(&self, coords: [i32; 4], content: &str, font: usize, color: u32, flags: u32) {
        let [x, y, r, b] = coords;
        let mut rect = self.rect(x, y, r, b);
        let mut buf = wide(content);
        let len = (buf.len() - 1) as i32;
        buf.extend([0; 4]);
        // SAFETY: text and rectangle are local. Fonts belong to this canvas.
        unsafe {
            let prior = SelectObject(self.dc, self.fonts[font]);
            SetTextColor(self.dc, rgb(color));
            DrawTextW(
                self.dc,
                buf.as_ptr(),
                len,
                &mut rect,
                DT_NOPREFIX
                    | flags
                    | if flags & DT_WORDBREAK != 0 {
                        0
                    } else {
                        DT_SINGLELINE | DT_VCENTER
                    },
            );
            SelectObject(self.dc, prior);
        }
    }

    pub fn rounded(&self, rect: [i32; 4], radius: i32, color: u32) {
        let [x, y, r, b] = rect;
        unsafe {
            let old = SelectObject(self.dc, GetStockObject(DC_BRUSH));
            let pen = SelectObject(self.dc, GetStockObject(NULL_PEN));
            SetDCBrushColor(self.dc, rgb(color));
            RoundRect(
                self.dc,
                self.s(x),
                self.s(y),
                self.s(r),
                self.s(b),
                self.s(radius),
                self.s(radius),
            );
            SelectObject(self.dc, old);
            SelectObject(self.dc, pen);
        }
    }

    pub fn chip_end(&self, title: &str) -> i32 {
        let mut size = SIZE::default();
        unsafe {
            let prior = SelectObject(self.dc, self.fonts[1]);
            GetTextExtentPoint32W(
                self.dc,
                wide(title).as_ptr(),
                title.encode_utf16().count() as i32,
                &mut size,
            );
            SelectObject(self.dc, prior);
        }
        124 + (size.cx * 96 / self.dpi).min(190)
    }
    fn toolbar(&self, view: &View) {
        let hot = view.pointer.and_then(header_button);
        let (base, hover, pressed) = if LIGHT.get() {
            (0xF0F3F8, 0xDEE8F4, 0xC4DDF5)
        } else {
            (0x262D3E, 0x343D51, 0x204761)
        };
        self.rounded([BUTTON_LEFT, 11, BUTTON_RIGHT, 45], 16, base);
        for (command, l, r, icon, font) in [
            (CONFIGURE, BUTTON_LEFT, BUTTON_SPLIT, "\u{E713}", 4),
            (MENU, BUTTON_SPLIT, BUTTON_RIGHT, "\u{E70D}", 9),
        ] {
            let active = hot == Some(command);
            if active {
                self.rounded(
                    [l + 1, 12, r - 1, 44],
                    14,
                    if view.pressed == hot { pressed } else { hover },
                );
            }
            self.text(
                [l, 10, r, 45],
                icon,
                font,
                if active { ACCENT } else { 0xD1D8E6 },
                DT_CENTER,
            );
        }
        self.fill(
            [BUTTON_SPLIT, 18, BUTTON_SPLIT + 1, 38],
            if LIGHT.get() { 0xCFD7E2 } else { 0x424B5F },
        );
    }

    // Draw identifiers locally. Showing the picker never requests a favicon.
    fn site_icon(&self, y: i32, site: &modes::Site) {
        let host = site.host().strip_prefix("www.").unwrap_or(site.host());
        let initial = site
            .name
            .chars()
            .next()
            .unwrap_or('?')
            .to_uppercase()
            .to_string();
        let (symbol, font, dark, light) = match host {
            "google.com" => ("G", 8, (0x213D61, 0x8ABEFD), (0xD6E9FF, 0x145AB7)),
            "youtube.com" => ("\u{E768}", 9, (0x492D41, 0xFF8A95), (0xFFE0E3, 0xB61F39)),
            "github.com" => ("\u{E943}", 4, (0x393254, 0xC8B1FF), (0xEDE3FF, 0x6537AA)),
            "duckduckgo.com" => ("D", 2, (0x493630, 0xFFAF78), (0xFFE7D6, 0x9D4311)),
            "en.wikipedia.org" => ("W", 2, (0x393F4D, 0xE4E8F3), (0xDDE4EF, 0x2B374B)),
            _ => (
                initial.as_str(),
                2,
                (0x1D414A, 0x82E3D4),
                (0xD2F3EC, 0x08665F),
            ),
        };
        let (bg, fg) = if LIGHT.get() { light } else { dark };
        self.rounded([24, y + 11, 56, y + 43], 16, bg);
        self.text([24, y + 9, 56, y + 43], symbol, font, fg, DT_CENTER);
    }

    fn website(&self, view: &View, i: usize, y: i32, tool: &tools::Tool, site: &modes::Site) {
        self.site_icon(y, site);
        let key = if i == 0 {
            "Default".to_owned()
        } else {
            modes::key_label(&site.key)
        };
        let w = (key.chars().count() as i32 * 8 + 16).clamp(36, 176);
        let r = W - 68;
        let left = r - w;
        let (bg, ink) = if i == 0 {
            if LIGHT.get() {
                (0xCFE6FB, 0x005D9D)
            } else {
                (0x233E58, 0x93D5FF)
            }
        } else if LIGHT.get() {
            (0xEBEFF5, 0x495A71)
        } else {
            (0x282F40, 0xC5CDDC)
        };
        self.rounded([left, y + 15, r, y + 39], 11, bg);
        self.text(
            [left + 2, y + 14, r - 2, y + 39],
            &key,
            0,
            ink,
            DT_CENTER | DT_END_ELLIPSIS,
        );
        self.text(
            [68, y + 5, left - 12, y + 30],
            &tool.title,
            2,
            TEXT,
            DT_END_ELLIPSIS,
        );
        let description;
        let detail = if view.selected == i && !view.body().trim().is_empty() {
            description = format!("Search for “{}”", view.body().trim());
            &description
        } else if view.selected == i && i > 0 {
            description = format!("Select to search {}", site.host());
            &description
        } else {
            &tool.detail
        };
        self.text(
            [68, y + 28, left - 12, y + 47],
            detail,
            0,
            MUTED,
            DT_END_ELLIPSIS,
        );
    }

    pub fn draw(&self, view: &View) {
        let page = &view.page;
        self.fill([0, 0, W, H], LINE);
        self.fill([1, 1, W - 1, view.height() - 1], BG);
        self.text([18, 0, 60, HEADER], "\u{E721}", 4, 0xD1D8E6, DT_CENTER);
        self.toolbar(view);
        if let Some(mode) = &view.mode {
            let r = view.chip_end;
            let (bg, ink) = if LIGHT.get() {
                (0xDFEEFF, 0x005B91)
            } else {
                (0x253D54, 0x86D4FF)
            };
            self.rounded([56, 11, r, 45], 16, bg);
            self.text([61, 10, 90, 45], mode.icon, 4, ink, DT_CENTER);
            self.text([94, 10, r - 26, 45], mode.label(), 1, ink, DT_END_ELLIPSIS);
            self.text([r - 27, 9, r - 3, 45], "×", 3, ink, DT_CENTER);
        } else if view.input.is_empty() {
            self.text(
                [W - 205, 0, BUTTON_LEFT - 12, HEADER],
                view.binding.as_deref().unwrap_or("Set shortcut"),
                0,
                MUTED,
                DT_RIGHT,
            );
        }
        if view.height() == HEADER {
            return;
        }
        self.fill([1, HEADER - 1, W - 1, HEADER], LINE);
        if let Some(label) = view.status() {
            self.text(
                [26, BODY, W - 20, BODY + ROW],
                label,
                5,
                MUTED,
                DT_END_ELLIPSIS,
            );
            return;
        }
        for (i, tool) in view.tools.iter().enumerate().skip(view.top).take(VISIBLE) {
            let y = BODY + (i - view.top) as i32 * ROW;
            if i == view.selected {
                self.rounded([12, y, W - 14, y + ROW - 1], 9, ACTIVE);
                self.rounded([13, y + 15, 17, y + ROW - 14], 4, ACCENT);
            }
            if let Some(site) = tool.provider.and_then(|id| view.prefs.web.get(id)) {
                self.website(view, i, y, tool, site);
            } else {
                self.text([22, y, 56, y + ROW], tool.icon, 4, ACCENT, DT_CENTER);
                self.text(
                    [65, y + 5, W - 70, y + 30],
                    &tool.title,
                    2,
                    TEXT,
                    DT_END_ELLIPSIS,
                );
                self.text(
                    [65, y + 28, W - 40, y + 47],
                    &tool.detail,
                    0,
                    MUTED,
                    DT_END_ELLIPSIS,
                );
            }
            if i == view.selected {
                self.text(
                    [W - 65, y, W - 22, y + ROW],
                    "\u{E751}",
                    4,
                    MUTED,
                    DT_CENTER,
                );
            }
        }
        for (i, hit) in page.hits.iter().enumerate().skip(view.top).take(VISIBLE) {
            let y = BODY + (i - view.top) as i32 * ROW;
            let active = i == view.selected;
            let (path, dir) = hit;
            if active {
                self.rounded([12, y, W - 14, y + ROW - 1], 9, ACTIVE);
                self.rounded([13, y + 15, 17, y + ROW - 14], 4, ACCENT);
            }
            let icon = view
                .icons
                .get(i - view.icon_range.start)
                .map(Icon::get)
                .unwrap_or(null_mut());
            if icon.is_null() {
                self.text(
                    [22, y, 56, y + ROW],
                    if *dir { "\u{E8B7}" } else { "\u{E7C3}" },
                    4,
                    if *dir { 0xF1CB71 } else { MUTED },
                    DT_CENTER,
                );
            } else {
                unsafe {
                    DrawIconEx(
                        self.dc,
                        self.s(28),
                        self.s(y + 16),
                        icon,
                        self.s(22),
                        self.s(22),
                        0,
                        null_mut(),
                        DI_NORMAL,
                    );
                }
            }
            let favorite = view.history.is_favorite(hit);
            let right = if active || favorite {
                STAR - 10
            } else {
                W - 32
            };
            self.text(
                [65, y + 5, right, y + 30],
                &display_name(path, *dir),
                if active { 2 } else { 5 },
                TEXT,
                DT_END_ELLIPSIS,
            );
            let mut detail = subtitle(hit);
            if page.similar
                && !display_name(path, *dir)
                    .to_lowercase()
                    .contains(&view.input.trim().to_lowercase())
            {
                detail.insert_str(0, "Similar name   ·   ");
            }
            if view.input.trim().is_empty() {
                detail.insert_str(
                    0,
                    if favorite {
                        "Favorite   ·   "
                    } else {
                        "Recent   ·   "
                    },
                );
            }
            self.text(
                [65, y + 28, right, y + 47],
                &detail,
                0,
                MUTED,
                DT_PATH_ELLIPSIS,
            );
            if active || favorite {
                self.text(
                    [STAR, y, STAR + 38, y + ROW],
                    if favorite { "\u{E735}" } else { "\u{E734}" },
                    4,
                    if favorite { 0xFFCE62 } else { TEXT },
                    DT_CENTER,
                );
            }
            if active {
                for (a, icon) in [(W - 105, "\u{E838}"), (W - 59, "\u{E756}")] {
                    self.text([a, y, a + 38, y + ROW], icon, 4, TEXT, DT_CENTER);
                }
            }
        }
        if view.len() > VISIBLE {
            let track = VISIBLE as i32 * ROW - 4;
            let height = (track * VISIBLE as i32 / view.len() as i32).max(12);
            let y = BODY + 1 + ((track - height) * view.top as i32) / (view.len() - VISIBLE) as i32;
            self.rounded([W - 8, y, W - 5, y + height], 3, 0x828DA3);
        }
    }
}
impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: the edit and parent windows have been destroyed, releasing the font and DC references.
        unsafe {
            SelectObject(self.dc, self.previous);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
            for f in self.fonts {
                DeleteObject(f);
            }
        }
    }
}
