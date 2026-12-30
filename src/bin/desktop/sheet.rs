//! Painting for Settings. Buttons and edit fields remain native child windows.
//! A single backing bitmap and the vector drawing session live only for this dialog.
use super::*;
use windows_sys::Win32::{
    Graphics::GdiPlus::*,
    UI::{
        Controls::{DRAWITEMSTRUCT, ODS_FOCUS, ODS_SELECTED, WM_MOUSELEAVE},
        Shell::{DefSubclassProc, SetWindowSubclass},
    },
};

pub const WIDTH: i32 = 844;
pub const HEIGHT: i32 = 584;
pub const SIDEBAR: i32 = 222;
pub const LEFT: i32 = 258;
pub const RIGHT: i32 = 808;
pub const FOOT: i32 = 510;
pub type Bounds = [i32; 4];
pub fn inset([x, y, r, b]: Bounds, n: i32) -> Bounds {
    [x + n, y + n, r - n, b - n]
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub panel: u32,
    pub side: u32,
    pub rule: u32,
    pub ink: u32,
    pub secondary: u32,
    pub control: u32,
    pub stroke: u32,
    pub hover: u32,
    pub active: u32,
    pub accent: u32,
    pub contrast: u32,
    pub warning: u32,
    pub track: u32,
}
impl Palette {
    pub fn new(light: bool) -> Self {
        if light {
            Self {
                panel: 0xFFFFFF,
                side: 0xF5F6F8,
                rule: 0xE6E8EC,
                ink: 0x1C2027,
                secondary: 0x5A616C,
                control: 0xF9FAFB,
                stroke: 0xCDD2DA,
                hover: 0xEEF1F5,
                active: 0xE3E9F1,
                accent: 0x0067B5,
                contrast: 0xffffff,
                warning: 0xB3261E,
                track: 0x6B737F,
            }
        } else {
            Self {
                panel: 0x212225,
                side: 0x191A1D,
                rule: 0x37383D,
                ink: 0xF2F3F5,
                secondary: 0xAFB2BC,
                control: 0x2C2E32,
                stroke: 0x484B52,
                hover: 0x34363C,
                active: 0x303239,
                accent: 0x79C9FA,
                contrast: 0x0F2638,
                warning: 0xFFA5A5,
                track: 0x9297A2,
            }
        }
    }
}
pub enum Style {
    Nav(bool),
    Button,
    Primary,
    Quiet,
    Danger,
    Choice(bool),
    Toggle(bool),
    Drop,
    Close,
    Row {
        shortcut: String,
        detail: String,
        website: bool,
    },
    Remove,
    Field(String),
}
pub struct Item {
    pub id: i32,
    pub rect: Bounds,
    pub title: String,
    pub icon: &'static str,
    pub style: Style,
    pub enabled: bool,
}
impl Item {
    pub fn name(&self) -> String {
        match self.style {
            Style::Toggle(on) => format!("{} {}", self.title, if on { "on" } else { "off" }),
            Style::Nav(true) | Style::Choice(true) => format!("{} selected", self.title),
            Style::Row {
                ref shortcut,
                ref detail,
                ..
            } => format!("{}, {detail}, {shortcut}", self.title),
            _ => self.title.clone(),
        }
    }
}
pub struct Sheet {
    pub c: Canvas,
    pub p: Palette,
    pub items: Vec<Item>,
    token: usize,
}
impl Drop for Sheet {
    fn drop(&mut self) {
        if self.token != 0 {
            unsafe {
                GdiplusShutdown(self.token);
            }
        }
    }
}
impl Sheet {
    pub fn new(hwnd: HWND, light: bool) -> Self {
        let area = native::monitor();
        let dpi = (unsafe { GetDpiForSystem() } as i32)
            .min((area.bottom - area.top - 18) * 96 / HEIGHT)
            .min((area.right - area.left - 18) * 96 / WIDTH)
            .max(60);
        let c = Canvas::sized(hwnd, dpi, WIDTH, HEIGHT);
        let mut token = 0;
        let options = GdiplusStartupInput {
            GdiplusVersion: 1,
            SuppressExternalCodecs: 1,
            ..Default::default()
        };
        unsafe {
            if GdiplusStartup(&mut token, &options, null_mut()) != 0 {
                token = 0;
            }
            SetWindowPos(
                hwnd,
                null_mut(),
                area.left + (area.right - area.left - c.s(WIDTH)) / 2,
                area.top + (area.bottom - area.top - c.s(HEIGHT)) / 2,
                c.s(WIDTH),
                c.s(HEIGHT),
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            let corner = DWMWCP_ROUND;
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                (&corner as *const i32).cast(),
                4,
            );
        }
        Self {
            c,
            p: Palette::new(light),
            items: vec![],
            token,
        }
    }
    pub fn round(&self, rect: Bounds, radius: i32, ink: u32) {
        if self.token == 0 {
            self.c.rounded(rect, radius * 2, ink);
            return;
        }
        let [l, t, r, b] = rect.map(|v| self.c.s(v) as f32 - 0.5);
        let d = (2 * self.c.s(radius)) as f32;
        let d = d.min(b - t).min(r - l);
        unsafe {
            let (mut g, mut path, mut brush) = (null_mut(), null_mut(), null_mut());
            if GdipCreateFromHDC(self.c.dc, &mut g) == 0
                && GdipCreatePath(FillModeAlternate, &mut path) == 0
                && GdipCreateSolidFill(ink | 0xff000000, &mut brush) == 0
            {
                GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
                for (x, y, a) in [
                    (l, t, 180.),
                    (r - d, t, 270.),
                    (r - d, b - d, 0.),
                    (l, b - d, 90.),
                ] {
                    GdipAddPathArc(path, x, y, d, d, a, 90.);
                }
                GdipClosePathFigure(path);
                GdipFillPath(g, brush.cast(), path);
            }
            if !brush.is_null() {
                GdipDeleteBrush(brush.cast());
            }
            if !path.is_null() {
                GdipDeletePath(path);
            }
            if !g.is_null() {
                GdipDeleteGraphics(g);
            }
        }
    }
    pub fn text(&self, rect: Bounds, text: &str, font: usize, ink: u32) {
        self.c.text(rect, text, font, ink, DT_END_ELLIPSIS);
    }
    pub fn center(&self, rect: Bounds, text: &str, font: usize, ink: u32) {
        self.c
            .text(rect, text, font, ink, DT_CENTER | DT_END_ELLIPSIS);
    }
    pub fn rule(&self, y: i32) {
        self.c.fill([LEFT, y, RIGHT, y + 1], self.p.rule);
    }
    pub fn add(&mut self, id: i32, rect: Bounds, title: &str, icon: &'static str, style: Style) {
        self.items.push(Item {
            id,
            rect,
            title: title.into(),
            icon,
            style,
            enabled: true,
        });
    }
    pub fn button(&mut self, id: i32, rect: Bounds, title: &str, style: Style) {
        self.add(id, rect, title, "", style);
    }
    pub fn enable(&mut self, on: bool) {
        if let Some(last) = self.items.last_mut() {
            last.enabled = on;
        }
    }
    pub fn label(&self, y: i32, name: &str, detail: &str, right: i32) {
        self.text([LEFT, y, right, y + 23], name, 1, self.p.ink);
        self.text([LEFT, y + 24, right, y + 45], detail, 0, self.p.secondary);
    }
    pub fn toggle(&mut self, id: i32, y: i32, name: &str, detail: &str, on: bool) {
        self.label(y, name, detail, RIGHT - 65);
        self.button(id, [RIGHT - 56, y, RIGHT, y + 44], name, Style::Toggle(on));
    }
    pub fn field(&mut self, id: i32, rect: Bounds, title: &str, value: &str) {
        self.button(id, rect, title, Style::Field(value.into()));
    }
    fn paint_item(&self, item: &Item, hot: bool, pressed: bool, focused: bool) {
        use Style::*;
        let rect = item.rect;
        let [x, y, r, b] = rect;
        let p = self.p;
        let ink = if item.enabled { p.ink } else { p.track };
        let highlight = if pressed {
            p.stroke
        } else if hot {
            p.hover
        } else {
            p.control
        };
        let title = &item.title;
        self.c
            .fill(rect, if x < SIDEBAR { p.side } else { p.panel });
        match &item.style {
            Nav(current) => {
                if *current || hot {
                    self.round(rect, 8, if *current { p.active } else { p.hover });
                }
                if *current {
                    self.round([x + 1, y + 11, x + 4, b - 11], 2, p.accent);
                }
                self.center(
                    [x + 9, y, x + 45, b],
                    item.icon,
                    4,
                    if *current { p.accent } else { p.secondary },
                );
                self.text(
                    [x + 49, y, r - 8, b],
                    title,
                    if *current { 1 } else { 7 },
                    ink,
                );
            }
            Toggle(on) => {
                let outer = [x + 9, y + 11, r - 3, b - 11];
                let fill = if *on {
                    if item.enabled { p.accent } else { p.track }
                } else if hot {
                    ink
                } else {
                    p.track
                };
                self.round(outer, 12, fill);
                if !*on {
                    self.round(inset(outer, 1), 11, if hot { p.hover } else { p.panel });
                }
                let left = if *on { r - 21 } else { x + 13 };
                self.round(
                    [left, y + 15, left + 14, b - 15],
                    7,
                    if *on { p.contrast } else { fill },
                );
            }
            Row {
                shortcut,
                detail,
                website,
            } => {
                if hot || pressed {
                    self.round(rect, 8, highlight);
                }
                if *website {
                    site_icons::draw(&self.c, detail, x + 20, (y + b) / 2, 28);
                } else {
                    self.center([x + 2, y, x + 38, b], item.icon, 4, p.secondary);
                }
                let w = (shortcut.chars().count() as i32 * 8 + 19).clamp(42, 178);
                let end = r - 56 - w;
                self.text([x + 45, y + 3, end, y + 26], title, 1, ink);
                self.text([x + 45, y + 24, end, b - 3], detail, 0, p.secondary);
                if !shortcut.is_empty() {
                    self.round(
                        [r - 40 - w, y + 13, r - 40, b - 13],
                        6,
                        if hot { p.panel } else { p.control },
                    );
                    self.center([r - 39 - w, y, r - 41, b], shortcut, 0, p.ink);
                }
                self.center([r - 34, y, r, b], "\u{E76C}", 9, p.secondary);
            }
            Close | Remove => {
                if hot {
                    self.round(rect, 7, p.hover);
                }
                self.center(
                    rect,
                    if matches!(item.style, Close) {
                        "\u{E711}"
                    } else {
                        "\u{E74D}"
                    },
                    9,
                    if hot && matches!(item.style, Remove) {
                        p.warning
                    } else {
                        p.secondary
                    },
                );
            }
            Field(_) => {
                self.round(rect, 7, if focused { p.accent } else { p.stroke });
                self.round(inset(rect, 1), 6, p.control);
                if focused {
                    self.round([x + 4, b - 2, r - 4, b], 1, p.accent);
                }
            }
            Drop => {
                self.round(rect, 7, p.stroke);
                self.round(inset(rect, 1), 6, highlight);
                self.text([x + 13, y, r - 27, b], title, 7, ink);
                self.center([r - 31, y, r - 4, b], "\u{E70D}", 9, p.secondary);
            }
            Choice(active) => {
                self.round(rect, 7, if *active { p.accent } else { p.stroke });
                self.round(
                    inset(rect, 1),
                    6,
                    if *active { p.active } else { highlight },
                );
                self.center(
                    [x + 6, y, x + 36, b],
                    item.icon,
                    9,
                    if *active { p.accent } else { ink },
                );
                self.center(
                    [x + 28, y, r - 6, b],
                    title,
                    1,
                    if *active { p.accent } else { ink },
                );
            }
            Primary => {
                self.round(
                    rect,
                    8,
                    if !item.enabled {
                        p.track
                    } else if pressed {
                        p.secondary
                    } else if hot {
                        if p.panel == 0xffffff {
                            0x00589A
                        } else {
                            0x9BDBFF
                        }
                    } else {
                        p.accent
                    },
                );
                self.center(rect, title, 1, p.contrast);
            }
            Button | Quiet | Danger => {
                if matches!(item.style, Button) {
                    self.round(rect, 8, p.stroke);
                    self.round(inset(rect, 1), 7, highlight);
                } else if hot {
                    self.round(rect, 7, p.hover);
                }
                self.center(
                    rect,
                    title,
                    1,
                    if matches!(item.style, Danger) {
                        p.warning
                    } else if matches!(item.style, Quiet) {
                        p.accent
                    } else {
                        ink
                    },
                );
            }
        }
        if focused && !matches!(item.style, Field(_)) {
            let area = RECT {
                left: self.c.s(x + 3),
                top: self.c.s(y + 3),
                right: self.c.s(r - 3),
                bottom: self.c.s(b - 3),
            };
            unsafe {
                DrawFocusRect(self.c.dc, &area);
            }
        }
    }
    pub fn mount(&self, hwnd: HWND, focus: i32) {
        let s = |v| self.c.s(v);
        unsafe {
            let mut first: HWND = null_mut();
            for item in &self.items {
                let is_field = matches!(item.style, Style::Field(_));
                let mut bounds = item.rect;
                if is_field {
                    let [l, t, r, b] = bounds;
                    let mid = (b + t) / 2;
                    bounds = [l + 10, mid - 9, r - 10, mid + 11];
                }
                let [x, y, r, b] = bounds.map(s);
                let (class, style, value) = if let Style::Field(text) = &item.style {
                    (w!("EDIT"), ES_AUTOHSCROLL as u32, text.clone())
                } else {
                    (w!("BUTTON"), BS_OWNERDRAW as u32, item.name())
                };
                let child = CreateWindowExW(
                    0,
                    class,
                    wide(&value).as_ptr(),
                    style | WS_CHILD | WS_TABSTOP | WS_VISIBLE,
                    x,
                    y,
                    r - x,
                    b - y,
                    hwnd,
                    item.id as usize as HMENU,
                    GetModuleHandleW(null()),
                    null(),
                );
                if child.is_null() {
                    continue;
                }
                SendMessageW(child, WM_SETFONT, self.c.fonts[7] as usize, 0);
                if is_field {
                    SendMessageW(child, EM_LIMITTEXT, 4096, 0);
                    SendMessageW(
                        child,
                        EM_SETMARGINS,
                        (EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize,
                        0,
                    );
                }
                SetWindowSubclass(child, Some(child_proc), 1, is_field as usize);
                if !item.enabled {
                    EnableWindow(child, 0);
                }
                if first.is_null() && item.enabled {
                    first = child;
                }
            }
            let target = GetDlgItem(hwnd, focus);
            if !target.is_null() && IsWindowEnabled(target) != 0 {
                SetFocus(target);
            } else if !first.is_null() {
                SetFocus(first);
            }
            for item in &self.items {
                let control = GetDlgItem(hwnd, item.id);
                self.paint_item(
                    item,
                    false,
                    false,
                    control == GetFocus() && matches!(item.style, Style::Field(_)),
                );
                InvalidateRect(control, null(), 0);
            }
            InvalidateRect(hwnd, null(), 0);
        }
    }
    pub fn draw_child(&self, item: &DRAWITEMSTRUCT) {
        if let Some(node) = self.items.iter().find(|e| e.id == item.CtlID as i32) {
            unsafe {
                let mut cursor = POINT::default();
                GetCursorPos(&mut cursor);
                ScreenToClient(item.hwndItem, &mut cursor);
                let r = item.rcItem;
                let hot = node.enabled
                    && cursor.x >= 0
                    && cursor.x < r.right
                    && cursor.y >= 0
                    && cursor.y < r.bottom;
                self.paint_item(
                    node,
                    hot,
                    item.itemState & ODS_SELECTED != 0,
                    item.itemState & ODS_FOCUS != 0 && item.itemState & 0x200 == 0,
                );
                BitBlt(
                    item.hDC,
                    0,
                    0,
                    r.right,
                    r.bottom,
                    self.c.dc,
                    self.c.s(node.rect[0]),
                    self.c.s(node.rect[1]),
                    SRCCOPY,
                );
            }
        }
    }
    pub fn refresh_fields(&self, hwnd: HWND) {
        for node in &self.items {
            if matches!(node.style, Style::Field(_)) {
                self.paint_item(node, false, false, unsafe {
                    GetFocus() == GetDlgItem(hwnd, node.id)
                });
            }
        }
    }
}
unsafe extern "system" fn child_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _id: usize,
    field: usize,
) -> isize {
    unsafe {
        if field == 0 {
            if msg == WM_SETCURSOR {
                SetCursor(LoadCursorW(null_mut(), IDC_HAND));
                return 1;
            }
            if msg == WM_MOUSEMOVE {
                let mut t = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut t);
            }
            if matches!(msg, WM_MOUSEMOVE | WM_MOUSELEAVE) {
                InvalidateRect(hwnd, null(), 0);
            }
        }
        DefSubclassProc(hwnd, msg, wp, lp)
    }
}
