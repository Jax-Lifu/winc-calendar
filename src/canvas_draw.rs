//! Native macOS CoreGraphics + CoreText calendar canvas renderer.
//!
//! Renders the 6x7 monthly calendar grid into a straight-alpha RGBA buffer for Winc's
//! `canvas` node (`winc/canvasFrame`), enabling both left-click and right-click on dates
//! with Retina-sharp system typography.

use std::collections::HashMap;
use std::path::PathBuf;

use chrono::NaiveDate;

use crate::calendar::grid_dates;
use crate::config::{BadgeStyle, EffectiveConfig, WeekStart};

pub const CANVAS_LOGICAL_HEIGHT: u32 = 244;
pub const MAX_CANVAS_DIMENSION: u32 = 4096;
const HEADER_H: f64 = 28.0;
const ROWS: usize = 6;
const COLS: usize = 7;

#[derive(Debug, Clone, Copy)]
pub struct CanvasLayout {
    pub pad_x: f64,
    pub cell_w: f64,
    pub cell_h: f64,
}

impl CanvasLayout {
    pub fn compute(logical_w: f64, logical_h: f64) -> Self {
        let width = logical_w.max(140.0);
        let height = logical_h.max(140.0);
        let pad_x = 4.0;
        let usable_w = (width - pad_x * 2.0).max(70.0);
        let usable_h = (height - HEADER_H - 4.0).max(72.0);
        Self {
            pad_x,
            cell_w: usable_w / COLS as f64,
            cell_h: usable_h / ROWS as f64,
        }
    }

    pub fn hit_test(&self, x: f64, y: f64) -> Option<usize> {
        if y < HEADER_H || x < self.pad_x || x >= self.pad_x + self.cell_w * COLS as f64 {
            return None;
        }
        let col = ((x - self.pad_x) / self.cell_w).floor() as isize;
        let row = ((y - HEADER_H) / self.cell_h).floor() as isize;
        if (0..COLS as isize).contains(&col) && (0..ROWS as isize).contains(&row) {
            Some((row as usize) * COLS + (col as usize))
        } else {
            None
        }
    }
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub struct CanvasDrawParams<'a> {
    pub year: i32,
    pub month: u32,
    pub today: NaiveDate,
    pub active_date: Option<NaiveDate>,
    pub selected_date: Option<NaiveDate>,
    pub hovered_date: Option<NaiveDate>,
    pub pending_create: Option<NaiveDate>,
    pub badge_style: BadgeStyle,
    pub config: &'a EffectiveConfig,
    pub day_files: &'a HashMap<NaiveDate, Vec<PathBuf>>,
    pub zh: bool,
}

#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::{CStr, CString, c_char, c_void};
    use std::ptr;

    use chrono::{Datelike, NaiveDate};

    use super::{COLS, CanvasDrawParams, CanvasLayout, HEADER_H, MAX_CANVAS_DIMENSION};
    use crate::calendar::grid_dates;
    use crate::config::{BadgeStyle, WeekStart};

    type CFTypeRef = *const c_void;
    type CFStringRef = *const c_void;
    type CFAllocatorRef = *const c_void;
    type CFDictionaryRef = *const c_void;
    type CFAttributedStringRef = *const c_void;
    type CGColorSpaceRef = *mut c_void;
    type CGContextRef = *mut c_void;
    type CGColorRef = *mut c_void;
    type CTFontRef = *const c_void;
    type CTLineRef = *const c_void;

    const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
    const K_CG_IMAGE_ALPHA_PREMULTIPLIED_LAST: u32 = 1;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGPoint {
        x: f64,
        y: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGSize {
        width: f64,
        height: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGRect {
        origin: CGPoint,
        size: CGSize,
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFTypeDictionaryKeyCallBacks: c_void;
        static kCFTypeDictionaryValueCallBacks: c_void;
        static kCFPreferencesAnyApplication: CFStringRef;
        fn CFStringCreateWithCString(
            alloc: CFAllocatorRef,
            c_str: *const c_char,
            encoding: u32,
        ) -> CFStringRef;
        fn CFStringGetCStringPtr(the_string: CFStringRef, encoding: u32) -> *const c_char;
        fn CFStringGetCString(
            the_string: CFStringRef,
            buffer: *mut c_char,
            buffer_size: isize,
            encoding: u32,
        ) -> u8;
        fn CFPreferencesCopyAppValue(key: CFStringRef, application_id: CFStringRef) -> CFTypeRef;
        fn CFDictionaryCreate(
            allocator: CFAllocatorRef,
            keys: *const *const c_void,
            values: *const *const c_void,
            num_values: isize,
            key_callbacks: *const c_void,
            value_callbacks: *const c_void,
        ) -> CFDictionaryRef;
        fn CFAttributedStringCreate(
            alloc: CFAllocatorRef,
            str_ref: CFStringRef,
            attributes: CFDictionaryRef,
        ) -> CFAttributedStringRef;
        fn CFRelease(cf: CFTypeRef);
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGColorSpaceCreateDeviceRGB() -> CGColorSpaceRef;
        fn CGColorSpaceRelease(space: CGColorSpaceRef);
        fn CGColorCreate(space: CGColorSpaceRef, components: *const f64) -> CGColorRef;
        fn CGColorRelease(color: CGColorRef);
        fn CGBitmapContextCreate(
            data: *mut c_void,
            width: usize,
            height: usize,
            bits_per_component: usize,
            bytes_per_row: usize,
            space: CGColorSpaceRef,
            bitmap_info: u32,
        ) -> CGContextRef;
        fn CGContextRelease(c: CGContextRef);
        fn CGContextScaleCTM(c: CGContextRef, sx: f64, sy: f64);
        fn CGContextSetAllowsAntialiasing(c: CGContextRef, allows: bool);
        fn CGContextSetShouldAntialias(c: CGContextRef, should: bool);
        fn CGContextSetAllowsFontSmoothing(c: CGContextRef, allows: bool);
        fn CGContextSetShouldSmoothFonts(c: CGContextRef, should: bool);
        fn CGContextSetRGBFillColor(c: CGContextRef, r: f64, g: f64, b: f64, a: f64);
        fn CGContextSetRGBStrokeColor(c: CGContextRef, r: f64, g: f64, b: f64, a: f64);
        fn CGContextSetLineWidth(c: CGContextRef, width: f64);
        fn CGContextBeginPath(c: CGContextRef);
        fn CGContextMoveToPoint(c: CGContextRef, x: f64, y: f64);
        fn CGContextAddLineToPoint(c: CGContextRef, x: f64, y: f64);
        fn CGContextAddArcToPoint(c: CGContextRef, x1: f64, y1: f64, x2: f64, y2: f64, radius: f64);
        fn CGContextClosePath(c: CGContextRef);
        fn CGContextFillPath(c: CGContextRef);
        fn CGContextStrokePath(c: CGContextRef);
        fn CGContextFillEllipseInRect(c: CGContextRef, rect: CGRect);
        fn CGContextSetTextPosition(c: CGContextRef, x: f64, y: f64);
    }

    #[link(name = "CoreText", kind = "framework")]
    unsafe extern "C" {
        static kCTFontAttributeName: CFStringRef;
        static kCTForegroundColorAttributeName: CFStringRef;
        fn CTFontCreateWithName(name: CFStringRef, size: f64, matrix: *const c_void) -> CTFontRef;
        fn CTLineCreateWithAttributedString(attr_string: CFAttributedStringRef) -> CTLineRef;
        fn CTLineGetTypographicBounds(
            line: CTLineRef,
            ascent: *mut f64,
            descent: *mut f64,
            leading: *mut f64,
        ) -> f64;
        fn CTLineDraw(line: CTLineRef, context: CGContextRef);
    }

    struct CfGuard(CFTypeRef);
    impl Drop for CfGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { CFRelease(self.0) };
            }
        }
    }

    fn cf_string(s: &str) -> Option<CfGuard> {
        let c = CString::new(s).ok()?;
        let ptr = unsafe {
            CFStringCreateWithCString(ptr::null(), c.as_ptr(), K_CF_STRING_ENCODING_UTF8)
        };
        if ptr.is_null() {
            None
        } else {
            Some(CfGuard(ptr))
        }
    }

    pub fn is_dark_mode() -> bool {
        let Some(key) = cf_string("AppleInterfaceStyle") else {
            return true;
        };
        let val = unsafe { CFPreferencesCopyAppValue(key.0, kCFPreferencesAnyApplication) };
        if val.is_null() {
            return false;
        }
        let _guard = CfGuard(val);
        let ptr = unsafe { CFStringGetCStringPtr(val, K_CF_STRING_ENCODING_UTF8) };
        if !ptr.is_null()
            && let Ok(s) = unsafe { CStr::from_ptr(ptr) }.to_str()
        {
            return s.eq_ignore_ascii_case("dark");
        }
        let mut buf = [0u8; 32];
        let ok = unsafe {
            CFStringGetCString(
                val,
                buf.as_mut_ptr() as *mut c_char,
                buf.len() as isize,
                K_CF_STRING_ENCODING_UTF8,
            )
        };
        if ok != 0 {
            let s = CStr::from_bytes_until_nul(&buf)
                .ok()
                .and_then(|c| c.to_str().ok())
                .unwrap_or("");
            s.eq_ignore_ascii_case("dark")
        } else {
            false
        }
    }

    fn add_rounded_rect(ctx: CGContextRef, x: f64, y: f64, w: f64, h: f64, r: f64) {
        let r = r.min(w * 0.5).min(h * 0.5);
        unsafe {
            CGContextBeginPath(ctx);
            CGContextMoveToPoint(ctx, x + r, y);
            CGContextAddArcToPoint(ctx, x + w, y, x + w, y + h, r);
            CGContextAddArcToPoint(ctx, x + w, y + h, x, y + h, r);
            CGContextAddArcToPoint(ctx, x, y + h, x, y, r);
            CGContextAddArcToPoint(ctx, x, y, x + w, y, r);
            CGContextClosePath(ctx);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_centered_text(
        ctx: CGContextRef,
        space: CGColorSpaceRef,
        font: CTFontRef,
        text: &str,
        cx: f64,
        baseline_y: f64,
        rgba: [f64; 4],
    ) {
        let Some(cf_text) = cf_string(text) else {
            return;
        };
        let color = unsafe { CGColorCreate(space, rgba.as_ptr()) };
        if color.is_null() {
            return;
        }
        let keys = unsafe { [kCTFontAttributeName, kCTForegroundColorAttributeName] };
        let vals = [font, color as *const c_void];
        let attrs = unsafe {
            CFDictionaryCreate(
                ptr::null(),
                keys.as_ptr(),
                vals.as_ptr(),
                2,
                &kCFTypeDictionaryKeyCallBacks,
                &kCFTypeDictionaryValueCallBacks,
            )
        };
        if !attrs.is_null() {
            let _attrs_guard = CfGuard(attrs);
            let attr_str = unsafe { CFAttributedStringCreate(ptr::null(), cf_text.0, attrs) };
            if !attr_str.is_null() {
                let _attr_guard = CfGuard(attr_str);
                let line = unsafe { CTLineCreateWithAttributedString(attr_str) };
                if !line.is_null() {
                    let _line_guard = CfGuard(line);
                    let mut ascent = 0.0;
                    let mut descent = 0.0;
                    let mut leading = 0.0;
                    let width = unsafe {
                        CTLineGetTypographicBounds(line, &mut ascent, &mut descent, &mut leading)
                    };
                    unsafe {
                        CGContextSetTextPosition(ctx, cx - width * 0.5, baseline_y);
                        CTLineDraw(line, ctx);
                    }
                }
            }
        }
        unsafe { CGColorRelease(color) };
    }

    fn make_font(name: &str, size: f64) -> Option<CfGuard> {
        let cf_name = cf_string(name)?;
        let f = unsafe { CTFontCreateWithName(cf_name.0, size, ptr::null()) };
        if f.is_null() { None } else { Some(CfGuard(f)) }
    }

    pub fn render_rgba(
        width_px: u32,
        height_px: u32,
        scale: f64,
        params: &CanvasDrawParams<'_>,
    ) -> Vec<u8> {
        let w = width_px.clamp(1, MAX_CANVAS_DIMENSION) as usize;
        let h = height_px.clamp(1, MAX_CANVAS_DIMENSION) as usize;
        let Some(byte_len) = w.checked_mul(h).and_then(|px| px.checked_mul(4)) else {
            return Vec::new();
        };
        let mut pixels = vec![0u8; byte_len];
        let scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        let logical_w = w as f64 / scale;
        let logical_h = h as f64 / scale;
        let layout = CanvasLayout::compute(logical_w, logical_h);

        let dark = is_dark_mode();
        let (fg_r, fg_g, fg_b) = if dark {
            (0.92, 0.94, 0.97)
        } else {
            (0.11, 0.13, 0.16)
        };
        let (accent_r, accent_g, accent_b) = (0.231, 0.510, 0.965); // #3b82f6
        let (green_r, green_g, green_b) = (0.133, 0.773, 0.369); // #22c55e
        let (amber_r, amber_g, amber_b) = (0.961, 0.620, 0.043); // #f59e0b

        // Top-down logical Y -> CG bottom-up logical Y
        let flip_y = |top_y: f64| logical_h - top_y;

        let space = unsafe { CGColorSpaceCreateDeviceRGB() };
        if space.is_null() {
            return pixels;
        }
        let ctx = unsafe {
            CGBitmapContextCreate(
                pixels.as_mut_ptr() as *mut c_void,
                w,
                h,
                8,
                w * 4,
                space,
                K_CG_IMAGE_ALPHA_PREMULTIPLIED_LAST,
            )
        };
        if ctx.is_null() {
            unsafe { CGColorSpaceRelease(space) };
            return pixels;
        }

        unsafe {
            CGContextScaleCTM(ctx, scale, scale);
            CGContextSetAllowsAntialiasing(ctx, true);
            CGContextSetShouldAntialias(ctx, true);
            CGContextSetAllowsFontSmoothing(ctx, false);
            CGContextSetShouldSmoothFonts(ctx, false);
        }

        let font_header =
            make_font("PingFangSC-Regular", 11.0).or_else(|| make_font("HelveticaNeue", 11.0));
        let font_day =
            make_font("PingFangSC-Regular", 12.0).or_else(|| make_font("HelveticaNeue", 12.0));
        let font_day_bold = make_font("PingFangSC-Semibold", 12.0)
            .or_else(|| make_font("HelveticaNeue-Medium", 12.0));
        let font_badge = make_font("PingFangSC-Semibold", 8.5)
            .or_else(|| make_font("HelveticaNeue-Medium", 8.5));

        // Weekday headers
        let headers: [&str; 7] = match (params.config.week_starts_on, params.zh) {
            (WeekStart::Monday, true) => ["一", "二", "三", "四", "五", "六", "日"],
            (WeekStart::Sunday, true) => ["日", "一", "二", "三", "四", "五", "六"],
            (WeekStart::Monday, false) => ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"],
            (WeekStart::Sunday, false) => ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"],
        };
        if let Some(ref f) = font_header {
            for (col, label) in headers.iter().enumerate() {
                let cx = layout.pad_x + (col as f64 + 0.5) * layout.cell_w;
                draw_centered_text(
                    ctx,
                    space,
                    f.0,
                    label,
                    cx,
                    flip_y(17.5),
                    [fg_r, fg_g, fg_b, 0.55],
                );
            }
        }

        // Divider line under weekday headers
        unsafe {
            let line_y = flip_y(HEADER_H - 2.0);
            CGContextSetRGBStrokeColor(ctx, fg_r, fg_g, fg_b, 0.14);
            CGContextSetLineWidth(ctx, 1.0);
            CGContextBeginPath(ctx);
            CGContextMoveToPoint(ctx, layout.pad_x + 2.0, line_y);
            CGContextAddLineToPoint(ctx, logical_w - layout.pad_x - 2.0, line_y);
            CGContextStrokePath(ctx);
        }

        // 6x7 day cells
        let dates: Vec<NaiveDate> =
            grid_dates(params.year, params.month, params.config.week_starts_on);
        for (idx, &date) in dates.iter().enumerate() {
            let row = idx / COLS;
            let col = idx % COLS;
            let x = layout.pad_x + (col as f64) * layout.cell_w;
            let y = HEADER_H + (row as f64) * layout.cell_h;
            let cx = x + layout.cell_w * 0.5;

            let in_month = date.year() == params.year && date.month() == params.month;
            let is_future = date > params.today && !params.config.allow_future_dates;
            let is_today = date == params.today;
            let is_active = params.active_date == Some(date);
            let is_selected = params.selected_date == Some(date);
            let is_hovered = !is_future && params.hovered_date == Some(date);
            let is_pending = params.pending_create == Some(date);
            let file_count = params.day_files.get(&date).map_or(0, Vec::len);

            let rect_w = (layout.cell_w - 6.0).max(16.0);
            let rect_h = (layout.cell_h - 4.0).max(18.0);
            let rx = x + (layout.cell_w - rect_w) * 0.5;
            let ry_top = y + (layout.cell_h - rect_h) * 0.5;
            let ry_cg = flip_y(ry_top + rect_h);

            // Hover subtle surface
            if is_hovered && !is_today && !is_pending {
                unsafe {
                    CGContextSetRGBFillColor(ctx, fg_r, fg_g, fg_b, 0.08);
                    add_rounded_rect(ctx, rx, ry_cg, rect_w, rect_h, 7.0);
                    CGContextFillPath(ctx);
                }
            }

            // Today fill pill
            if is_today {
                unsafe {
                    CGContextSetRGBFillColor(ctx, accent_r, accent_g, accent_b, 0.20);
                    add_rounded_rect(ctx, rx, ry_cg, rect_w, rect_h, 7.0);
                    CGContextFillPath(ctx);
                }
            }

            // Pending confirmation / Active or selected border
            if is_pending {
                unsafe {
                    CGContextSetRGBFillColor(ctx, amber_r, amber_g, amber_b, 0.16);
                    add_rounded_rect(ctx, rx, ry_cg, rect_w, rect_h, 7.0);
                    CGContextFillPath(ctx);
                    CGContextSetRGBStrokeColor(ctx, amber_r, amber_g, amber_b, 0.95);
                    CGContextSetLineWidth(ctx, 1.3);
                    add_rounded_rect(ctx, rx, ry_cg, rect_w, rect_h, 7.0);
                    CGContextStrokePath(ctx);
                }
            } else if is_active || is_selected {
                unsafe {
                    CGContextSetRGBStrokeColor(ctx, accent_r, accent_g, accent_b, 0.95);
                    CGContextSetLineWidth(ctx, 1.5);
                    add_rounded_rect(ctx, rx, ry_cg, rect_w, rect_h, 7.0);
                    CGContextStrokePath(ctx);
                }
            }

            // Day number text
            let day_str = date.day().to_string();
            let (text_color, use_bold) = if is_future {
                ([fg_r, fg_g, fg_b, 0.22], false)
            } else if is_today {
                ([accent_r, accent_g, accent_b, 1.0], true)
            } else if in_month {
                ([fg_r, fg_g, fg_b, 0.92], is_active || is_selected)
            } else {
                ([fg_r, fg_g, fg_b, 0.36], false)
            };
            let chosen_font = if use_bold {
                font_day_bold.as_ref().or(font_day.as_ref())
            } else {
                font_day.as_ref()
            };
            if let Some(f) = chosen_font {
                let text_baseline_top = y + layout.cell_h * 0.54;
                draw_centered_text(
                    ctx,
                    space,
                    f.0,
                    &day_str,
                    cx,
                    flip_y(text_baseline_top),
                    text_color,
                );
            }

            // Day file badge: green dot or small count number
            if file_count > 0 {
                let badge_alpha = if is_future {
                    0.30
                } else if in_month || is_today {
                    0.95
                } else {
                    0.45
                };
                match params.badge_style {
                    BadgeStyle::Dot => {
                        let r = 2.4;
                        let dot_cy_cg = flip_y(y + layout.cell_h - 6.5);
                        unsafe {
                            CGContextSetRGBFillColor(ctx, green_r, green_g, green_b, badge_alpha);
                            CGContextFillEllipseInRect(
                                ctx,
                                CGRect {
                                    origin: CGPoint {
                                        x: cx - r,
                                        y: dot_cy_cg - r,
                                    },
                                    size: CGSize {
                                        width: r * 2.0,
                                        height: r * 2.0,
                                    },
                                },
                            );
                        }
                    }
                    BadgeStyle::Count => {
                        if let Some(ref f) = font_badge {
                            let label = if file_count > 99 {
                                "99+".to_string()
                            } else {
                                file_count.to_string()
                            };
                            draw_centered_text(
                                ctx,
                                space,
                                f.0,
                                &label,
                                cx,
                                flip_y(y + layout.cell_h - 4.0),
                                [green_r, green_g, green_b, badge_alpha],
                            );
                        }
                    }
                }
            }
        }

        unsafe {
            CGContextRelease(ctx);
            CGColorSpaceRelease(space);
        }

        // Convert premultiplied RGBA -> straight RGBA required by Winc canvas protocol.
        for px in pixels.as_chunks_mut::<4>().0 {
            let a = px[3];
            if a > 0 && a < 255 {
                let a16 = a as u16;
                let half = a16 / 2;
                px[0] = (((px[0] as u16) * 255 + half) / a16).min(255) as u8;
                px[1] = (((px[1] as u16) * 255 + half) / a16).min(255) as u8;
                px[2] = (((px[2] as u16) * 255 + half) / a16).min(255) as u8;
            }
        }

        pixels
    }
}

pub fn render_canvas_rgba(
    width_px: u32,
    height_px: u32,
    scale: f64,
    params: &CanvasDrawParams<'_>,
) -> Vec<u8> {
    #[cfg(target_os = "macos")]
    {
        mac::render_rgba(width_px, height_px, scale, params)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (scale, params);
        let w = width_px.clamp(1, MAX_CANVAS_DIMENSION) as usize;
        let h = height_px.clamp(1, MAX_CANVAS_DIMENSION) as usize;
        let byte_len = w
            .checked_mul(h)
            .and_then(|px| px.checked_mul(4))
            .unwrap_or(0);
        vec![0u8; byte_len]
    }
}

pub fn hit_test_date(
    logical_w: f64,
    logical_h: f64,
    x: f64,
    y: f64,
    year: i32,
    month: u32,
    week_starts_on: WeekStart,
) -> Option<NaiveDate> {
    let layout = CanvasLayout::compute(logical_w, logical_h);
    let idx = layout.hit_test(x, y)?;
    let dates = grid_dates(year, month, week_starts_on);
    dates.get(idx).copied()
}

pub fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::PluginSettings;

    #[test]
    fn hit_test_maps_grid_coordinates_to_dates() {
        // 2026-12-01 is Tuesday -> Monday start grid[0] = 2026-11-30, grid[1] = 2026-12-01
        let d0 = hit_test_date(280.0, 244.0, 24.0, 44.0, 2026, 12, WeekStart::Monday);
        assert_eq!(d0, NaiveDate::from_ymd_opt(2026, 11, 30));

        let d1 = hit_test_date(280.0, 244.0, 62.0, 44.0, 2026, 12, WeekStart::Monday);
        assert_eq!(d1, NaiveDate::from_ymd_opt(2026, 12, 1));

        // Header area returns None
        assert_eq!(
            hit_test_date(280.0, 244.0, 62.0, 12.0, 2026, 12, WeekStart::Monday),
            None
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn renders_non_empty_retina_rgba_calendar() {
        let cfg = EffectiveConfig::resolve(&PluginSettings::default(), None, true);
        let today = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        let mut day_files = HashMap::new();
        day_files.insert(today, vec![PathBuf::from("/ws/calendar/2026-12-28.md")]);
        let params = CanvasDrawParams {
            year: 2026,
            month: 12,
            today,
            active_date: Some(today),
            selected_date: Some(today),
            hovered_date: Some(NaiveDate::from_ymd_opt(2026, 12, 27).unwrap()),
            pending_create: None,
            badge_style: BadgeStyle::Count,
            config: &cfg,
            day_files: &day_files,
            zh: true,
        };
        let bytes = render_canvas_rgba(560, 488, 2.0, &params);
        assert_eq!(bytes.len(), 560 * 488 * 4);
        let non_zero_alpha = bytes.as_chunks::<4>().0.iter().filter(|p| p[3] > 0).count();
        assert!(non_zero_alpha > 1000);
    }

    #[test]
    fn render_clamps_zero_and_oversized_dimensions() {
        let cfg = EffectiveConfig::resolve(&PluginSettings::default(), None, true);
        let today = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        let day_files = HashMap::new();
        let params = CanvasDrawParams {
            year: 2026,
            month: 12,
            today,
            active_date: None,
            selected_date: None,
            hovered_date: None,
            pending_create: None,
            badge_style: BadgeStyle::Dot,
            config: &cfg,
            day_files: &day_files,
            zh: true,
        };
        assert_eq!(render_canvas_rgba(0, 0, 1.0, &params).len(), 4);
        assert_eq!(
            render_canvas_rgba(u32::MAX, 1, 1.0, &params).len(),
            (MAX_CANVAS_DIMENSION as usize) * 4
        );
    }
}
