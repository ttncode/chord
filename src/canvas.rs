//! A 32-bit premultiplied-alpha bitmap for layered windows: antialiased rounded shapes and soft shadows,
//! which plain GDI can't draw, plus GDI text with the alpha channel GDI destroys put back.

use std::ops::Range;

use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CreateBitmap,
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DIB_RGB_COLORS, DT_NOPREFIX,
    DT_SINGLELINE, DeleteDC, DeleteObject, DRAW_TEXT_FORMAT, DrawTextW, GdiFlush, GetTextExtentPoint32W, GetTextFaceW, HBITMAP, HDC, HFONT,
    HGDIOBJ, SelectObject, SetBkMode, SetTextColor, TRANSPARENT, TextOutW,
};
use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, HICON, ICONINFO, ULW_ALPHA, UpdateLayeredWindow};
use windows::core::HSTRING;

use crate::style::{self, Rgb};

const CLEARTYPE_QUALITY: u32 = 5;
const ANTIALIASED_QUALITY: u32 = 4;

pub struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    pub width: i32,
    pub height: i32,
}

impl Canvas {
    /// A fully transparent canvas.
    pub fn new(width: i32, height: i32) -> Option<Self> {
        let (width, height) = (width.max(1), height.max(1));
        unsafe {
            let dc = CreateCompatibleDC(None);
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height, // top-down rows
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            // DIB section memory starts zeroed: transparent black.
            let Ok(bitmap) = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
                let _ = DeleteDC(dc);
                return None;
            };
            let old = SelectObject(dc, bitmap);
            Some(Self { dc, bitmap, old, bits: bits.cast(), width, height })
        }
    }

    fn pixels(&mut self) -> &mut [u32] {
        unsafe { std::slice::from_raw_parts_mut(self.bits, (self.width * self.height) as usize) }
    }

    fn row(&mut self, y: i32, columns: Range<i32>) -> &mut [u32] {
        if y < 0 || y >= self.height {
            return &mut [];
        }
        let (left, right) = (columns.start.clamp(0, self.width), columns.end.clamp(0, self.width));
        let start = (y * self.width) as usize;
        &mut self.pixels()[start + left as usize..start + right.max(left) as usize]
    }

    /// Paints `color` over each pixel of `area` as much as `cover` (0–1) says, leaving out the `skip` columns of each row.
    fn blend(&mut self, area: RECT, skip: impl Fn(i32) -> Range<i32>, color: impl Fn(i32, i32) -> Rgb, cover: impl Fn(i32, i32) -> f32) {
        for y in area.top.max(0)..area.bottom.min(self.height) {
            let skip = skip(y);
            let sides = if skip.is_empty() { [area.left..area.right, 0..0] } else { [area.left..skip.start, skip.end..area.right] };
            for side in sides {
                let left = side.start.max(0);
                for (x, p) in (left..).zip(self.row(y, left..side.end)) {
                    let a = cover(x, y);
                    if a <= 0.0 {
                        continue;
                    }
                    let color = color(x, y);
                    let mix = |src: u8, shift: u32| -> u32 {
                        let dst = ((*p >> shift) & 0xFF) as f32;
                        ((src as f32 * a + dst * (1.0 - a) + 0.5) as u32) << shift
                    };
                    *p = mix(255, 24) | mix(color.0, 16) | mix(color.1, 8) | mix(color.2, 0);
                }
            }
        }
    }

    pub fn round_rect(&mut self, r: RECT, radius: i32, color: Rgb) {
        let solid = |y| style::solid_columns(y, r.left, r.top, r.right, r.bottom, radius);
        let argb = 0xFF00_0000 | (color.0 as u32) << 16 | (color.1 as u32) << 8 | color.2 as u32;
        for y in r.top..r.bottom {
            self.row(y, solid(y)).fill(argb);
        }
        self.blend(r, solid, |_, _| color, |x, y| {
            style::coverage(style::distance(x, y, r.left, r.top, r.right, r.bottom, radius))
        });
    }

    /// A soft black shadow around the rounded rectangle `r`, dropped by `drop` pixels. Paint `r` itself
    /// afterwards: the shadow is left out where `r` hides it.
    pub fn shadow(&mut self, r: RECT, radius: i32, blur: i32, drop: i32, strength: f32) {
        let area = RECT { left: r.left - blur, top: r.top - blur + drop, right: r.right + blur, bottom: r.bottom + blur + drop };
        let hidden = |y| style::solid_columns(y, r.left, r.top, r.right, r.bottom, radius);
        self.blend(area, hidden, |_, _| Rgb(0, 0, 0), |x, y| {
            let d = style::distance(x, y, r.left, r.top + drop, r.right, r.bottom + drop, radius);
            style::shadow(d, blur as f32, strength)
        });
    }

    /// Shows the opaque `card`, its top-left corner at `at`, through the rounded rectangle `hole`; nothing
    /// is painted outside `bounds`.
    pub fn paste(&mut self, card: &Canvas, at: POINT, hole: RECT, radius: i32, bounds: RECT) {
        let area = RECT {
            left: hole.left.max(bounds.left).max(at.x).max(0),
            top: hole.top.max(bounds.top).max(at.y).max(0),
            right: hole.right.min(bounds.right).min(at.x + card.width).min(self.width),
            bottom: hole.bottom.min(bounds.bottom).min(at.y + card.height).min(self.height),
        };
        let solid = |y| {
            let columns = style::solid_columns(y, hole.left, hole.top, hole.right, hole.bottom, radius);
            columns.start.max(area.left)..columns.end.min(area.right)
        };
        let card_pixels = unsafe { std::slice::from_raw_parts(card.bits, (card.width * card.height) as usize) };
        let index = |x: i32, y: i32| ((y - at.y) * card.width + x - at.x) as usize;

        for y in area.top..area.bottom {
            let columns = solid(y);
            if !columns.is_empty() {
                let from = index(columns.start, y);
                let count = columns.len();
                self.row(y, columns).copy_from_slice(&card_pixels[from..from + count]);
            }
        }
        let color = |x, y| {
            let p = card_pixels[index(x, y)];
            Rgb((p >> 16) as u8, (p >> 8) as u8, p as u8)
        };
        self.blend(area, solid, color, |x, y| {
            style::coverage(style::distance(x, y, hole.left, hole.top, hole.right, hole.bottom, radius))
        });
    }

    /// Text over an already opaque area of the canvas.
    pub fn text(&mut self, r: RECT, text: &str, font: HFONT, color: Rgb, flags: DRAW_TEXT_FORMAT) {
        self.draw_text(r, text, font, color, flags);
        self.make_opaque(r);
    }

    /// Text that fits `r` exactly, over an already opaque area: a third of the time `text` takes, for hundreds of labels.
    pub fn letters(&mut self, r: RECT, text: &str, font: HFONT, color: Rgb) {
        if text.is_empty() {
            return;
        }
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let previous = SelectObject(self.dc, font);
            SetBkMode(self.dc, TRANSPARENT);
            SetTextColor(self.dc, COLORREF(color.0 as u32 | (color.1 as u32) << 8 | (color.2 as u32) << 16));
            let mut size = SIZE::default();
            let _ = GetTextExtentPoint32W(self.dc, &wide, &mut size);
            let _ = TextOutW(self.dc, r.left, r.top + (r.bottom - r.top - size.cy) / 2, &wide);
            SelectObject(self.dc, previous);
            let _ = GdiFlush();
        }
        self.make_opaque(r);
    }

    /// Puts back the alpha GDI zeroes in every pixel it writes.
    fn make_opaque(&mut self, r: RECT) {
        for y in r.top..r.bottom {
            for p in self.row(y, r.left..r.right) {
                *p |= 0xFF00_0000;
            }
        }
    }

    /// Text alone on a transparent area (an icon glyph): its greyscale edges become alpha.
    /// `font` must be made with `antialias_only`, since ClearType's coloured edges would tint it.
    pub fn glyph(&mut self, r: RECT, text: &str, font: HFONT, color: Rgb, flags: DRAW_TEXT_FORMAT) {
        self.draw_text(r, text, font, Rgb(255, 255, 255), flags);
        for y in r.top..r.bottom {
            for p in self.row(y, r.left..r.right) {
                let a = *p >> 8 & 0xFF;
                let pre = |c: u8| c as u32 * a / 255;
                *p = a << 24 | pre(color.0) << 16 | pre(color.1) << 8 | pre(color.2);
            }
        }
    }

    fn draw_text(&mut self, r: RECT, text: &str, font: HFONT, color: Rgb, flags: DRAW_TEXT_FORMAT) {
        // An empty slice's pointer is dangling, and DrawTextW reads it anyway: access violation.
        if text.is_empty() {
            return;
        }
        unsafe {
            let previous = SelectObject(self.dc, font);
            SetBkMode(self.dc, TRANSPARENT);
            SetTextColor(self.dc, COLORREF(color.0 as u32 | (color.1 as u32) << 8 | (color.2 as u32) << 16));
            let mut wide: Vec<u16> = text.encode_utf16().collect();
            let mut rect = r;
            DrawTextW(self.dc, &mut wide, &mut rect, flags | DT_SINGLELINE | DT_NOPREFIX);
            SelectObject(self.dc, previous);
            // GDI may batch calls; the pixels are read next.
            let _ = GdiFlush();
        }
    }

    /// Width in pixels of `text` in `font`.
    pub fn measure(&self, text: &str, font: HFONT) -> i32 {
        if text.is_empty() {
            return 0;
        }
        let wide: Vec<u16> = text.encode_utf16().collect();
        let mut size = SIZE::default();
        unsafe {
            let previous = SelectObject(self.dc, font);
            let _ = GetTextExtentPoint32W(self.dc, &wide, &mut size);
            SelectObject(self.dc, previous);
        }
        size.cx
    }

    /// Puts the canvas on screen as `hwnd`'s whole content, top-left at `at`, faded to `opacity` (0–1).
    pub fn present(&self, hwnd: HWND, at: POINT, opacity: f32) {
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: (opacity * 255.0).round() as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let size = SIZE { cx: self.width, cy: self.height };
        unsafe {
            let _ = UpdateLayeredWindow(
                hwnd,
                None,
                Some(&at),
                Some(&size),
                self.dc,
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
    }

    /// Turns the canvas into an icon (icons want straight, not premultiplied, alpha).
    pub fn into_icon(mut self) -> Option<HICON> {
        for p in self.pixels() {
            let a = *p >> 24;
            if a > 0 {
                let straight = |shift: u32| ((*p >> shift & 0xFF) * 255 / a).min(255) << shift;
                *p = a << 24 | straight(16) | straight(8) | straight(0);
            }
        }
        unsafe {
            SelectObject(self.dc, self.old);
            let mask = CreateBitmap(self.width, self.height, 1, 1, None);
            let info = ICONINFO { fIcon: true.into(), hbmMask: mask, hbmColor: self.bitmap, ..Default::default() };
            let icon = CreateIconIndirect(&info).ok();
            let _ = DeleteObject(mask);
            self.old = SelectObject(self.dc, self.bitmap);
            icon
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap);
            let _ = DeleteDC(self.dc);
        }
    }
}

/// The first installed face of `faces` (GDI otherwise silently substitutes an unrelated one).
pub fn font(faces: &[&str], size: i32, weight: i32, antialias_only: bool) -> HFONT {
    let quality = if antialias_only { ANTIALIASED_QUALITY } else { CLEARTYPE_QUALITY };
    let make = |face: &str| unsafe {
        CreateFontW(-size, 0, 0, 0, weight, 0, 0, 0, 0, 0, 0, quality, 0, &HSTRING::from(face))
    };
    for face in faces {
        let font = make(face);
        if has_face(font, face) {
            return font;
        }
        unsafe {
            let _ = DeleteObject(font);
        }
    }
    make(faces.last().copied().unwrap_or("Segoe UI"))
}

fn has_face(font: HFONT, face: &str) -> bool {
    unsafe {
        let dc = CreateCompatibleDC(None);
        let previous = SelectObject(dc, font);
        let mut name = [0u16; 64];
        GetTextFaceW(dc, Some(&mut name));
        SelectObject(dc, previous);
        let _ = DeleteDC(dc);
        let len = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        String::from_utf16_lossy(&name[..len]).eq_ignore_ascii_case(face)
    }
}
