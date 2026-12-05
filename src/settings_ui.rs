use windows::core::{w, HSTRING};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1SolidColorBrush,
    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_PRESENT_OPTIONS_NONE,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_LIGHT,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetCursorPos,
    GetWindowLongPtrW, GetWindowRect, LoadCursorW, PostMessageW, RegisterClassW, SendMessageW,
    SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow, GWLP_USERDATA, ICON_BIG,
    ICON_SMALL, IDC_ARROW, IDC_HAND, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_SHOW, WM_APP,
    WM_CLOSE, WM_CREATE, WM_DESTROY, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_PAINT, WM_SETCURSOR, WM_SETICON, WM_SIZE, WNDCLASSW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::config::{AppConfig, TextTheme};
use crate::icon::create_minimal_icon;

pub const WM_SETTINGS_CHANGED: u32 = WM_APP + 10;

const LOGICAL_W: f32 = 360.0;
const LOGICAL_H: f32 = 344.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum DragTarget {
    None,
    Window,
    BlurSlider,
    FontSlider,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HoverTarget {
    None,
    CloseBtn,
    BlurToggle,
    BlurSlider,
    FontSlider,
    ThemeFrost,
    ThemeInk,
    ThemeAmber,
    TopmostToggle,
}

struct SettingsState {
    main_hwnd: HWND,
    config: AppConfig,
    dpi: f32,
    d2d_factory: ID2D1Factory,
    rt: Option<ID2D1HwndRenderTarget>,
    fmt_title: IDWriteTextFormat,
    fmt_label: IDWriteTextFormat,
    fmt_val: IDWriteTextFormat,
    fmt_pill: IDWriteTextFormat,
    drag: DragTarget,
    drag_start_cursor: POINT,
    drag_start_win: POINT,
    hover: HoverTarget,
}

static mut SETTINGS_HWND: isize = 0;

pub fn open_settings_window(main_hwnd: HWND, config: AppConfig) {
    unsafe {
        if SETTINGS_HWND != 0 {
            let existing = HWND(SETTINGS_HWND as *mut _);
            let _ = ShowWindow(existing, SW_SHOW);
            let _ = SetForegroundWindow(existing);
            return;
        }

        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let class_name = w!("KeyflowSettingsWindow");

        let wc = WNDCLASSW {
            lpfnWndProc: Some(settings_wnd_proc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassW(&wc);

        let d2d_factory: ID2D1Factory =
            D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).expect("D2D factory");
        let dwrite_factory: IDWriteFactory =
            DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).expect("DWrite factory");

        let font_name = HSTRING::from("Segoe UI Variable Text");
        let locale = HSTRING::from("en-US");

        let fmt_title = dwrite_factory
            .CreateTextFormat(
                &font_name,
                None,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                14.0,
                &locale,
            )
            .unwrap();
        let _ = fmt_title.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        let _ = fmt_title.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        let _ = fmt_title.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);

        let fmt_label = dwrite_factory
            .CreateTextFormat(
                &font_name,
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                13.0,
                &locale,
            )
            .unwrap();
        let _ = fmt_label.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        let _ = fmt_label.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        let _ = fmt_label.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);

        let fmt_val = dwrite_factory
            .CreateTextFormat(
                &font_name,
                None,
                DWRITE_FONT_WEIGHT_LIGHT,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                13.0,
                &locale,
            )
            .unwrap();
        let _ = fmt_val.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        let _ = fmt_val.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        let _ = fmt_val.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING);

        let fmt_pill = dwrite_factory
            .CreateTextFormat(
                &font_name,
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                12.0,
                &locale,
            )
            .unwrap();
        let _ = fmt_pill.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        let _ = fmt_pill.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        let _ = fmt_pill.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);

        let state = Box::new(SettingsState {
            main_hwnd,
            config,
            dpi: 96.0,
            d2d_factory,
            rt: None,
            fmt_title,
            fmt_label,
            fmt_val,
            fmt_pill,
            drag: DragTarget::None,
            drag_start_cursor: POINT::default(),
            drag_start_win: POINT::default(),
            hover: HoverTarget::None,
        });

        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST,
            class_name,
            w!("Keyflow Settings"),
            WS_POPUP,
            240,
            200,
            LOGICAL_W as i32,
            LOGICAL_H as i32,
            None,
            None,
            hinst,
            Some(Box::into_raw(state) as *const _),
        )
        .unwrap_or_default();

        if !hwnd.0.is_null() {
            SETTINGS_HWND = hwnd.0 as isize;
            let corner = DWMWCP_ROUND.0 as u32;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner as *const _ as *const _,
                std::mem::size_of::<u32>() as u32,
            );

            let dpi = GetDpiForWindow(hwnd) as f32;
            let scale = if dpi > 0.0 { dpi / 96.0 } else { 1.0 };
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                (LOGICAL_W * scale).round() as i32,
                (LOGICAL_H * scale).round() as i32,
                SWP_NOMOVE | SWP_NOACTIVATE,
            );

            let icon = create_minimal_icon();
            if !icon.0.is_null() {
                SendMessageW(
                    hwnd,
                    WM_SETICON,
                    WPARAM(ICON_SMALL as usize),
                    LPARAM(icon.0 as isize),
                );
                SendMessageW(
                    hwnd,
                    WM_SETICON,
                    WPARAM(ICON_BIG as usize),
                    LPARAM(icon.0 as isize),
                );
            }
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

pub fn current_settings_config() -> Option<AppConfig> {
    unsafe {
        if SETTINGS_HWND == 0 {
            return None;
        }
        let hwnd = HWND(SETTINGS_HWND as *mut _);
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const SettingsState;
        if ptr.is_null() {
            None
        } else {
            Some((*ptr).config.clone())
        }
    }
}

fn pt_in(x: f32, y: f32, l: f32, t: f32, r: f32, b: f32) -> bool {
    x >= l && x <= r && y >= t && y <= b
}

fn hit_test_control(x: f32, y: f32) -> HoverTarget {
    if pt_in(x, y, 314.0, 10.0, 346.0, 38.0) {
        return HoverTarget::CloseBtn;
    }
    if pt_in(x, y, 288.0, 66.0, 336.0, 94.0) {
        return HoverTarget::BlurToggle;
    }
    if pt_in(x, y, 18.0, 130.0, 342.0, 158.0) {
        return HoverTarget::BlurSlider;
    }
    if pt_in(x, y, 18.0, 188.0, 342.0, 216.0) {
        return HoverTarget::FontSlider;
    }
    if pt_in(x, y, 24.0, 254.0, 126.0, 286.0) {
        return HoverTarget::ThemeFrost;
    }
    if pt_in(x, y, 129.0, 254.0, 231.0, 286.0) {
        return HoverTarget::ThemeInk;
    }
    if pt_in(x, y, 234.0, 254.0, 336.0, 286.0) {
        return HoverTarget::ThemeAmber;
    }
    if pt_in(x, y, 288.0, 298.0, 336.0, 326.0) {
        return HoverTarget::TopmostToggle;
    }
    HoverTarget::None
}

unsafe fn ensure_render_target(hwnd: HWND, state: &mut SettingsState) {
    unsafe {
        if state.rt.is_some() {
            return;
        }
        let mut rc = RECT::default();
        if GetClientRect(hwnd, &mut rc).is_err() {
            return;
        }
        let w = (rc.right - rc.left).max(1) as u32;
        let h = (rc.bottom - rc.top).max(1) as u32;
        let dpi = GetDpiForWindow(hwnd) as f32;
        state.dpi = if dpi > 0.0 { dpi } else { 96.0 };

        let rt_props = D2D1_RENDER_TARGET_PROPERTIES::default();
        let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd,
            pixelSize: D2D_SIZE_U {
                width: w,
                height: h,
            },
            presentOptions: D2D1_PRESENT_OPTIONS_NONE,
        };
        if let Ok(rt) = state.d2d_factory.CreateHwndRenderTarget(&rt_props, &hwnd_props) {
            rt.SetDpi(state.dpi, state.dpi);
            state.rt = Some(rt);
        }
    }
}

unsafe fn brush(rt: &ID2D1HwndRenderTarget, r: f32, g: f32, b: f32, a: f32) -> Option<ID2D1SolidColorBrush> {
    unsafe { rt.CreateSolidColorBrush(&D2D1_COLOR_F { r, g, b, a }, None).ok() }
}

unsafe fn paint_settings(hwnd: HWND, state: &mut SettingsState) {
    unsafe {
        ensure_render_target(hwnd, state);
        let Some(ref rt) = state.rt else {
            return;
        };

        let Some(bg) = brush(rt, 0.047, 0.055, 0.075, 1.0) else { return }; // #0C0E13
        let Some(border) = brush(rt, 0.16, 0.19, 0.25, 1.0) else { return };
        let Some(divider) = brush(rt, 0.11, 0.13, 0.18, 1.0) else { return };
        let Some(text_hi) = brush(rt, 0.93, 0.95, 0.98, 1.0) else { return };
        let Some(text_mid) = brush(rt, 0.72, 0.76, 0.84, 1.0) else { return };
        let Some(text_dim) = brush(rt, 0.48, 0.52, 0.60, 1.0) else { return };
        let Some(accent) = brush(rt, 0.36, 0.63, 1.0, 1.0) else { return }; // #5CA1FF
        let Some(surface) = brush(rt, 0.085, 0.10, 0.135, 1.0) else { return };
        let Some(surface_hi) = brush(rt, 0.13, 0.155, 0.21, 1.0) else { return };
        let Some(track_bg) = brush(rt, 0.14, 0.165, 0.22, 1.0) else { return };
        let Some(close_hover) = brush(rt, 0.78, 0.24, 0.26, 0.25) else { return };
        let Some(close_x_hover) = brush(rt, 0.98, 0.48, 0.48, 1.0) else { return };

        rt.BeginDraw();
        rt.Clear(Some(&D2D1_COLOR_F {
            r: 0.047,
            g: 0.055,
            b: 0.075,
            a: 1.0,
        }));

        // Outer 1px border
        let outer = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: 0.5,
                top: 0.5,
                right: LOGICAL_W - 0.5,
                bottom: LOGICAL_H - 0.5,
            },
            radiusX: 8.0,
            radiusY: 8.0,
        };
        rt.FillRoundedRectangle(&outer, &bg);
        rt.DrawRoundedRectangle(&outer, &border, 1.0, None);

        // Title bar
        let title_str = w!("Keyflow");
        rt.DrawText(
            title_str.as_wide(),
            &state.fmt_title,
            &D2D_RECT_F {
                left: 24.0,
                top: 10.0,
                right: 180.0,
                bottom: 38.0,
            },
            &text_hi,
            D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
            DWRITE_MEASURING_MODE_NATURAL,
        );

        // Close button (X)
        let close_rect = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: 316.0,
                top: 10.0,
                right: 344.0,
                bottom: 38.0,
            },
            radiusX: 6.0,
            radiusY: 6.0,
        };
        if state.hover == HoverTarget::CloseBtn {
            rt.FillRoundedRectangle(&close_rect, &close_hover);
        }
        let x_brush = if state.hover == HoverTarget::CloseBtn {
            &close_x_hover
        } else {
            &text_dim
        };
        rt.DrawLine(
            D2D_POINT_2F { x: 325.5, y: 19.5 },
            D2D_POINT_2F { x: 334.5, y: 28.5 },
            x_brush,
            1.5,
            None,
        );
        rt.DrawLine(
            D2D_POINT_2F { x: 334.5, y: 19.5 },
            D2D_POINT_2F { x: 325.5, y: 28.5 },
            x_brush,
            1.5,
            None,
        );

        // Divider
        rt.DrawLine(
            D2D_POINT_2F { x: 24.0, y: 48.0 },
            D2D_POINT_2F {
                x: LOGICAL_W - 24.0,
                y: 48.0,
            },
            &divider,
            1.0,
            None,
        );

        // Helper closure for pill toggle
        let draw_toggle = |y: f32, on: bool, hovered: bool| {
            let pill = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: 294.0,
                    top: y,
                    right: 336.0,
                    bottom: y + 22.0,
                },
                radiusX: 11.0,
                radiusY: 11.0,
            };
            let fill = if on {
                &accent
            } else if hovered {
                &surface_hi
            } else {
                &track_bg
            };
            rt.FillRoundedRectangle(&pill, fill);
            let kx = if on { 325.0 } else { 305.0 };
            let knob = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: kx - 7.5,
                    top: y + 3.5,
                    right: kx + 7.5,
                    bottom: y + 18.5,
                },
                radiusX: 7.5,
                radiusY: 7.5,
            };
            rt.FillRoundedRectangle(&knob, &text_hi);
        };

        // Helper closure for slider
        let draw_slider = |y: f32, frac: f32, hovered: bool| {
            let l = 24.0f32;
            let r = 336.0f32;
            let f = frac.clamp(0.0, 1.0);
            let kx = l + (r - l) * f;
            let track = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: l,
                    top: y - 2.0,
                    right: r,
                    bottom: y + 2.0,
                },
                radiusX: 2.0,
                radiusY: 2.0,
            };
            rt.FillRoundedRectangle(&track, &track_bg);

            if f > 0.005 {
                let active_track = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: l,
                        top: y - 2.0,
                        right: kx,
                        bottom: y + 2.0,
                    },
                    radiusX: 2.0,
                    radiusY: 2.0,
                };
                rt.FillRoundedRectangle(&active_track, &accent);
            }

            let radius = if hovered { 7.5 } else { 6.5 };
            let thumb = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: kx - radius,
                    top: y - radius,
                    right: kx + radius,
                    bottom: y + radius,
                },
                radiusX: radius,
                radiusY: radius,
            };
            rt.FillRoundedRectangle(&thumb, &text_hi);
        };

        // Row 1: Radial Blur toggle
        rt.DrawText(
            w!("Radial blur").as_wide(),
            &state.fmt_label,
            &D2D_RECT_F {
                left: 24.0,
                top: 66.0,
                right: 240.0,
                bottom: 94.0,
            },
            &text_mid,
            D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
            DWRITE_MEASURING_MODE_NATURAL,
        );
        draw_toggle(69.0, state.config.blur_enabled, state.hover == HoverTarget::BlurToggle);

        // Row 2: Blur Strength slider
        rt.DrawText(
            w!("Blur strength").as_wide(),
            &state.fmt_label,
            &D2D_RECT_F {
                left: 24.0,
                top: 112.0,
                right: 220.0,
                bottom: 134.0,
            },
            &text_mid,
            D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
            DWRITE_MEASURING_MODE_NATURAL,
        );
        let blur_pct = (state.config.blur_strength * 100.0).round() as i32;
        let blur_str = HSTRING::from(format!("{blur_pct}%"));
        rt.DrawText(
            blur_str.as_wide(),
            &state.fmt_val,
            &D2D_RECT_F {
                left: 250.0,
                top: 112.0,
                right: 336.0,
                bottom: 134.0,
            },
            &accent,
            D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
            DWRITE_MEASURING_MODE_NATURAL,
        );
        draw_slider(
            144.0,
            state.config.blur_strength,
            state.hover == HoverTarget::BlurSlider || state.drag == DragTarget::BlurSlider,
        );

        // Row 3: Text Size slider
        rt.DrawText(
            w!("Text size").as_wide(),
            &state.fmt_label,
            &D2D_RECT_F {
                left: 24.0,
                top: 170.0,
                right: 220.0,
                bottom: 192.0,
            },
            &text_mid,
            D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
            DWRITE_MEASURING_MODE_NATURAL,
        );
        let font_px = state.config.font_size.round() as i32;
        let font_str = HSTRING::from(format!("{font_px}px"));
        rt.DrawText(
            font_str.as_wide(),
            &state.fmt_val,
            &D2D_RECT_F {
                left: 250.0,
                top: 170.0,
                right: 336.0,
                bottom: 192.0,
            },
            &accent,
            D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
            DWRITE_MEASURING_MODE_NATURAL,
        );
        draw_slider(
            202.0,
            (state.config.font_size - 20.0) / 24.0,
            state.hover == HoverTarget::FontSlider || state.drag == DragTarget::FontSlider,
        );

        let draw_seg = |l: f32, r: f32, t: f32, b: f32, label: &windows::core::HSTRING, active: bool, hovered: bool| {
            let rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: l,
                    top: t,
                    right: r,
                    bottom: b,
                },
                radiusX: 5.5,
                radiusY: 5.5,
            };
            if active {
                rt.FillRoundedRectangle(&rr, &surface_hi);
                rt.DrawRoundedRectangle(&rr, &border, 1.0, None);
            } else if hovered {
                rt.FillRoundedRectangle(&rr, &track_bg);
            }
            let tb = if active { &text_hi } else { &text_dim };
            rt.DrawText(
                label.as_wide(),
                &state.fmt_pill,
                &rr.rect,
                tb,
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        };

        // Row 4: Theme segmented pill
        rt.DrawText(
            w!("Theme").as_wide(),
            &state.fmt_label,
            &D2D_RECT_F {
                left: 24.0,
                top: 228.0,
                right: 200.0,
                bottom: 248.0,
            },
            &text_mid,
            D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
            DWRITE_MEASURING_MODE_NATURAL,
        );
        let theme_bg = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: 24.0,
                top: 254.0,
                right: 336.0,
                bottom: 286.0,
            },
            radiusX: 7.0,
            radiusY: 7.0,
        };
        rt.FillRoundedRectangle(&theme_bg, &surface);

        draw_seg(
            27.0,
            126.0,
            257.0,
            283.0,
            &HSTRING::from("Frost"),
            state.config.theme == TextTheme::FrostLight,
            state.hover == HoverTarget::ThemeFrost,
        );
        draw_seg(
            130.0,
            230.0,
            257.0,
            283.0,
            &HSTRING::from("Ink"),
            state.config.theme == TextTheme::InkDark,
            state.hover == HoverTarget::ThemeInk,
        );
        draw_seg(
            234.0,
            333.0,
            257.0,
            283.0,
            &HSTRING::from("Amber"),
            state.config.theme == TextTheme::AmberWarm,
            state.hover == HoverTarget::ThemeAmber,
        );

        // Row 5: Always on top toggle
        rt.DrawText(
            w!("Always on top").as_wide(),
            &state.fmt_label,
            &D2D_RECT_F {
                left: 24.0,
                top: 298.0,
                right: 240.0,
                bottom: 326.0,
            },
            &text_mid,
            D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
            DWRITE_MEASURING_MODE_NATURAL,
        );
        draw_toggle(
            301.0,
            state.config.always_on_top,
            state.hover == HoverTarget::TopmostToggle,
        );

        let _ = rt.EndDraw(None, None);
    }
}

fn client_to_logical(lparam: LPARAM, dpi: f32) -> (f32, f32) {
    let x = (lparam.0 & 0xFFFF) as i16 as f32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
    let scale = if dpi > 0.0 { dpi / 96.0 } else { 1.0 };
    (x / scale, y / scale)
}

unsafe fn notify_changed(hwnd: HWND, state: &SettingsState) {
    unsafe {
        let _ = PostMessageW(state.main_hwnd, WM_SETTINGS_CHANGED, WPARAM(0), LPARAM(0));
        let _ = InvalidateRect(hwnd, None, false);
    }
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        match msg {
            WM_CREATE => {
                let cs = &*(lparam.0 as *const windows::Win32::UI::WindowsAndMessaging::CREATESTRUCTW);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
                LRESULT(0)
            }
            WM_SIZE => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SettingsState;
                if !ptr.is_null() {
                    let state = &mut *ptr;
                    if let Some(ref rt) = state.rt {
                        let mut rc = RECT::default();
                        if GetClientRect(hwnd, &mut rc).is_ok() {
                            let _ = rt.Resize(&D2D_SIZE_U {
                                width: (rc.right - rc.left).max(1) as u32,
                                height: (rc.bottom - rc.top).max(1) as u32,
                            });
                        }
                    }
                }
                LRESULT(0)
            }
            WM_SETCURSOR => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const SettingsState;
                if !ptr.is_null() {
                    let state = &*ptr;
                    let cur = if state.hover != HoverTarget::None {
                        IDC_HAND
                    } else {
                        IDC_ARROW
                    };
                    if let Ok(hcur) = LoadCursorW(None, cur) {
                        windows::Win32::UI::WindowsAndMessaging::SetCursor(hcur);
                        return LRESULT(1);
                    }
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_LBUTTONDOWN => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SettingsState;
                if !ptr.is_null() {
                    let state = &mut *ptr;
                    let (lx, ly) = client_to_logical(lparam, state.dpi);
                    let hit = hit_test_control(lx, ly);

                    match hit {
                        HoverTarget::CloseBtn => {
                            let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
                        }
                        HoverTarget::BlurToggle => {
                            state.config.blur_enabled = !state.config.blur_enabled;
                            notify_changed(hwnd, state);
                        }
                        HoverTarget::TopmostToggle => {
                            state.config.always_on_top = !state.config.always_on_top;
                            notify_changed(hwnd, state);
                        }
                        HoverTarget::ThemeFrost => {
                            state.config.theme = TextTheme::FrostLight;
                            notify_changed(hwnd, state);
                        }
                        HoverTarget::ThemeInk => {
                            state.config.theme = TextTheme::InkDark;
                            notify_changed(hwnd, state);
                        }
                        HoverTarget::ThemeAmber => {
                            state.config.theme = TextTheme::AmberWarm;
                            notify_changed(hwnd, state);
                        }
                        HoverTarget::BlurSlider => {
                            state.drag = DragTarget::BlurSlider;
                            SetCapture(hwnd);
                            let frac = ((lx - 24.0) / 312.0).clamp(0.0, 1.0);
                            state.config.blur_strength = frac;
                            notify_changed(hwnd, state);
                        }
                        HoverTarget::FontSlider => {
                            state.drag = DragTarget::FontSlider;
                            SetCapture(hwnd);
                            let frac = ((lx - 24.0) / 312.0).clamp(0.0, 1.0);
                            state.config.font_size = (20.0 + frac * 24.0).round();
                            notify_changed(hwnd, state);
                        }
                        HoverTarget::None if ly <= 48.0 => {
                            let mut pt = POINT::default();
                            let _ = GetCursorPos(&mut pt);
                            let mut rc = RECT::default();
                            let _ = GetWindowRect(hwnd, &mut rc);
                            state.drag = DragTarget::Window;
                            state.drag_start_cursor = pt;
                            state.drag_start_win = POINT {
                                x: rc.left,
                                y: rc.top,
                            };
                            SetCapture(hwnd);
                        }
                        _ => {}
                    }
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SettingsState;
                if !ptr.is_null() {
                    let state = &mut *ptr;
                    let (lx, ly) = client_to_logical(lparam, state.dpi);
                    match state.drag {
                        DragTarget::Window => {
                            let mut pt = POINT::default();
                            let _ = GetCursorPos(&mut pt);
                            let nx = state.drag_start_win.x + (pt.x - state.drag_start_cursor.x);
                            let ny = state.drag_start_win.y + (pt.y - state.drag_start_cursor.y);
                            let _ = SetWindowPos(
                                hwnd,
                                None,
                                nx,
                                ny,
                                0,
                                0,
                                SWP_NOSIZE | SWP_NOACTIVATE,
                            );
                        }
                        DragTarget::BlurSlider => {
                            let frac = ((lx - 24.0) / 312.0).clamp(0.0, 1.0);
                            state.config.blur_strength = frac;
                            notify_changed(hwnd, state);
                        }
                        DragTarget::FontSlider => {
                            let frac = ((lx - 24.0) / 312.0).clamp(0.0, 1.0);
                            state.config.font_size = (20.0 + frac * 24.0).round();
                            notify_changed(hwnd, state);
                        }
                        DragTarget::None => {
                            let new_hover = hit_test_control(lx, ly);
                            if new_hover != state.hover {
                                state.hover = new_hover;
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                        }
                    }
                }
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SettingsState;
                if !ptr.is_null() {
                    let state = &mut *ptr;
                    if state.drag != DragTarget::None {
                        state.drag = DragTarget::None;
                        let _ = ReleaseCapture();
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
                LRESULT(0)
            }
            WM_KEYDOWN => {
                if wparam.0 as u16 == VK_ESCAPE.0 {
                    let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
                }
                LRESULT(0)
            }
            WM_PAINT => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SettingsState;
                if !ptr.is_null() {
                    let state = &mut *ptr;
                    paint_settings(hwnd, state);
                }
                let _ = windows::Win32::Graphics::Gdi::ValidateRect(hwnd, None);
                LRESULT(0)
            }
            WM_CLOSE => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_DESTROY => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SettingsState;
                if !ptr.is_null() {
                    let state = Box::from_raw(ptr);
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    drop(state);
                }
                SETTINGS_HWND = 0;
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}
