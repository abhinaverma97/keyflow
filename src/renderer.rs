use std::mem::ManuallyDrop;
use windows::Foundation::Numerics::Matrix3x2;
use windows::core::{Interface, Result, HSTRING};
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT,
    D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Brush, ID2D1DCRenderTarget, ID2D1Factory, ID2D1Layer,
    ID2D1LinearGradientBrush, ID2D1SolidColorBrush, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
    D2D1_BRUSH_PROPERTIES, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_EXTEND_MODE_CLAMP,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_GAMMA_2_2, D2D1_LAYER_OPTIONS_NONE,
    D2D1_LAYER_PARAMETERS, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_RENDER_TARGET_USAGE_NONE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, IDWriteTextLayout,
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_LIGHT, DWRITE_HIT_TEST_METRICS, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_RANGE, DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, PaintDesktop, SelectObject,
    SetViewportOrgEx, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, GetWindowRect, UpdateLayeredWindow, ULW_ALPHA,
};

use crate::config::{AppConfig, TextTheme};
use crate::engine::{CharStatus, TypingEngine};

pub struct Renderer {
    d2d_factory: ID2D1Factory,
    dc_rt: ID2D1DCRenderTarget,
    dwrite_factory: IDWriteFactory,
    text_format: IDWriteTextFormat,
    wpm_format: IDWriteTextFormat,
    text_layout: Option<IDWriteTextLayout>,
    layer: Option<ID2D1Layer>,

    // Reusable GDI DIB for UpdateLayeredWindow
    mem_dc: HDC,
    dib: HBITMAP,
    old_bmp: HGDIOBJ,
    dib_bits: *mut u32,

    // Cached raw desktop pixels & pre-blurred radial backdrop
    raw_backdrop: Vec<u32>,
    blurred_backdrop: Vec<u32>,
    cached_blur_enabled: bool,
    cached_blur_strength: f32,
    cached_theme: TextTheme,
    backdrop_dirty: bool,

    // Cached brushes to avoid per-frame allocations
    typed_brush: Option<ID2D1SolidColorBrush>,
    pending_brush: Option<ID2D1SolidColorBrush>,
    error_brush: Option<ID2D1SolidColorBrush>,
    fade_brush: Option<ID2D1LinearGradientBrush>,
    brush_theme: Option<TextTheme>,

    cached_font_size: f32,
    phys_w: u32,
    phys_h: u32,
    width: f32,
    height: f32,
    dpi: f32,
}

impl Drop for Renderer {
    fn drop(&mut self) {
        unsafe {
            if !self.mem_dc.0.is_null() {
                if !self.old_bmp.0.is_null() {
                    SelectObject(self.mem_dc, self.old_bmp);
                }
                if !self.dib.0.is_null() {
                    let _ = DeleteObject(self.dib);
                }
                let _ = DeleteDC(self.mem_dc);
            }
        }
    }
}

impl Renderer {
    pub fn new(hwnd: HWND, width: u32, height: u32, dpi: f32, font_size: f32) -> Result<Self> {
        unsafe {
            let d2d_factory: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;

            let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: dpi,
                dpiY: dpi,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: Default::default(),
            };
            let dc_rt = d2d_factory.CreateDCRenderTarget(&rt_props)?;
            let layer = dc_rt.CreateLayer(None).ok();

            let dwrite_factory: IDWriteFactory =
                DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let text_format = Self::create_text_format(&dwrite_factory, font_size)?;
            let wpm_format = Self::create_wpm_format(&dwrite_factory)?;

            let phys_w = width.max(1);
            let phys_h = height.max(1);

            let mut renderer = Self {
                d2d_factory,
                dc_rt,
                dwrite_factory,
                text_format,
                wpm_format,
                text_layout: None,
                layer,
                mem_dc: HDC::default(),
                dib: HBITMAP::default(),
                old_bmp: HGDIOBJ::default(),
                dib_bits: std::ptr::null_mut(),
                raw_backdrop: Vec::new(),
                blurred_backdrop: Vec::new(),
                cached_blur_enabled: true,
                cached_blur_strength: -1.0,
                cached_theme: TextTheme::FrostLight,
                backdrop_dirty: true,
                typed_brush: None,
                pending_brush: None,
                error_brush: None,
                fade_brush: None,
                brush_theme: None,
                cached_font_size: font_size,
                phys_w,
                phys_h,
                width: phys_w as f32 * 96.0 / dpi,
                height: phys_h as f32 * 96.0 / dpi,
                dpi,
            };
            renderer.alloc_dib(phys_w, phys_h);
            renderer.rebuild_fade_brush()?;
            renderer.refresh_backdrop(hwnd);
            Ok(renderer)
        }
    }

    fn alloc_dib(&mut self, w: u32, h: u32) {
        unsafe {
            if !self.mem_dc.0.is_null() {
                if !self.old_bmp.0.is_null() {
                    SelectObject(self.mem_dc, self.old_bmp);
                }
                if !self.dib.0.is_null() {
                    let _ = DeleteObject(self.dib);
                }
                let _ = DeleteDC(self.mem_dc);
            }

            let mem_dc = CreateCompatibleDC(HDC::default());
            let mut bmi = BITMAPINFO::default();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = w as i32;
            bmi.bmiHeader.biHeight = -(h as i32); // top-down
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB.0;

            let mut bits_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
            let dib = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0)
                .unwrap_or_default();
            let old_bmp = if !dib.0.is_null() {
                SelectObject(mem_dc, dib)
            } else {
                HGDIOBJ::default()
            };

            self.mem_dc = mem_dc;
            self.dib = dib;
            self.old_bmp = old_bmp;
            self.dib_bits = bits_ptr as *mut u32;
            let count = (w * h) as usize;
            self.raw_backdrop.resize(count, 0);
            self.blurred_backdrop.resize(count, 0);
            self.backdrop_dirty = true;
        }
    }

    pub fn refresh_backdrop(&mut self, hwnd: HWND) {
        unsafe {
            if self.mem_dc.0.is_null() || self.dib_bits.is_null() {
                return;
            }
            let mut wr = RECT::default();
            if GetWindowRect(hwnd, &mut wr).is_err() {
                return;
            }
            let mut old_org = POINT::default();
            let _ = SetViewportOrgEx(self.mem_dc, -wr.left, -wr.top, Some(&mut old_org));
            let ok = PaintDesktop(self.mem_dc).as_bool();
            let _ = SetViewportOrgEx(self.mem_dc, old_org.x, old_org.y, None);

            if ok {
                let len = (self.phys_w * self.phys_h) as usize;
                let src = std::slice::from_raw_parts(self.dib_bits, len);
                self.raw_backdrop.copy_from_slice(src);
                self.backdrop_dirty = true;
            }
        }
    }

    fn rebuild_blurred_backdrop(&mut self, config: &AppConfig) {
        let w = self.phys_w as usize;
        let h = self.phys_h as usize;
        let len = w * h;
        if len == 0 || self.raw_backdrop.len() != len {
            return;
        }

        self.cached_blur_enabled = config.blur_enabled;
        self.cached_blur_strength = config.blur_strength;
        self.cached_theme = config.theme;
        self.backdrop_dirty = false;

        if !config.blur_enabled || config.blur_strength <= 0.01 {
            self.blurred_backdrop.fill(0);
            return;
        }

        // Fast 3-pass separable box blur on raw_backdrop (R, G, B channels)
        let s = config.blur_strength.clamp(0.0, 1.0);
        let radius = ((s * 18.0).round() as usize).clamp(1, 24);
        let mut buf_a = self.raw_backdrop.clone();
        let mut buf_b = vec![0u32; len];

        for _ in 0..3 {
            // Horizontal pass
            for y in 0..h {
                let row = y * w;
                let mut sr = 0u32;
                let mut sg = 0u32;
                let mut sb = 0u32;
                let win = (radius * 2 + 1) as u32;
                let first = buf_a[row];
                let r0 = (first >> 16) & 0xFF;
                let g0 = (first >> 8) & 0xFF;
                let b0 = first & 0xFF;
                sr += r0 * (radius as u32 + 1);
                sg += g0 * (radius as u32 + 1);
                sb += b0 * (radius as u32 + 1);
                for i in 1..=radius {
                    let px = buf_a[row + i.min(w - 1)];
                    sr += (px >> 16) & 0xFF;
                    sg += (px >> 8) & 0xFF;
                    sb += px & 0xFF;
                }
                for x in 0..w {
                    buf_b[row + x] =
                        ((sr / win) << 16) | ((sg / win) << 8) | (sb / win) | 0xFF00_0000;
                    let add_x = (x + radius + 1).min(w - 1);
                    let rem_x = x.saturating_sub(radius);
                    let p_add = buf_a[row + add_x];
                    let p_rem = buf_a[row + rem_x];
                    sr = sr + ((p_add >> 16) & 0xFF) - ((p_rem >> 16) & 0xFF);
                    sg = sg + ((p_add >> 8) & 0xFF) - ((p_rem >> 8) & 0xFF);
                    sb = sb + (p_add & 0xFF) - (p_rem & 0xFF);
                }
            }
            // Vertical pass
            for x in 0..w {
                let mut sr = 0u32;
                let mut sg = 0u32;
                let mut sb = 0u32;
                let win = (radius * 2 + 1) as u32;
                let first = buf_b[x];
                sr += ((first >> 16) & 0xFF) * (radius as u32 + 1);
                sg += ((first >> 8) & 0xFF) * (radius as u32 + 1);
                sb += (first & 0xFF) * (radius as u32 + 1);
                for i in 1..=radius {
                    let px = buf_b[i.min(h - 1) * w + x];
                    sr += (px >> 16) & 0xFF;
                    sg += (px >> 8) & 0xFF;
                    sb += px & 0xFF;
                }
                for y in 0..h {
                    buf_a[y * w + x] =
                        ((sr / win) << 16) | ((sg / win) << 8) | (sb / win) | 0xFF00_0000;
                    let add_y = (y + radius + 1).min(h - 1);
                    let rem_y = y.saturating_sub(radius);
                    let p_add = buf_b[add_y * w + x];
                    let p_rem = buf_b[rem_y * w + x];
                    sr = sr + ((p_add >> 16) & 0xFF) - ((p_rem >> 16) & 0xFF);
                    sg = sg + ((p_add >> 8) & 0xFF) - ((p_rem >> 8) & 0xFF);
                    sb = sb + (p_add & 0xFF) - (p_rem & 0xFF);
                }
            }
        }

        // Apply smooth elliptical radial mask + light contrast tint (premultiplied BGRA)
        let cx = w as f32 * 0.5;
        let cy = h as f32 * 0.5;
        let inv_rx = 1.0 / (w as f32 * 0.49).max(1.0);
        let inv_ry = 1.0 / (h as f32 * 0.48).max(1.0);
        let (tr, tg, tb, tint_strength) = match config.theme {
            TextTheme::FrostLight => (10.0f32, 13.0, 20.0, 0.24 * s),
            TextTheme::InkDark => (244.0, 246.0, 252.0, 0.26 * s),
            TextTheme::AmberWarm => (16.0, 11.0, 8.0, 0.24 * s),
        };

        for y in 0..h {
            let dy = (y as f32 + 0.5 - cy) * inv_ry;
            let dy2 = dy * dy;
            let row = y * w;
            for x in 0..w {
                let dx = (x as f32 + 0.5 - cx) * inv_rx;
                let d = (dx * dx + dy2).sqrt();
                if d >= 1.0 {
                    self.blurred_backdrop[row + x] = 0;
                    continue;
                }
                // Smooth cubic falloff
                let t = 1.0 - d;
                let mask = t * t * (3.0 - 2.0 * t);
                let px = buf_a[row + x];
                let r = ((px >> 16) & 0xFF) as f32;
                let g = ((px >> 8) & 0xFF) as f32;
                let b = (px & 0xFF) as f32;

                let rm = r * (1.0 - tint_strength) + tr * tint_strength;
                let gm = g * (1.0 - tint_strength) + tg * tint_strength;
                let bm = b * (1.0 - tint_strength) + tb * tint_strength;

                let a_u8 = (mask * 255.0).round() as u32;
                let r_u8 = (rm * mask).round() as u32;
                let g_u8 = (gm * mask).round() as u32;
                let b_u8 = (bm * mask).round() as u32;
                self.blurred_backdrop[row + x] =
                    (a_u8 << 24) | (r_u8 << 16) | (g_u8 << 8) | b_u8;
            }
        }
    }

    fn create_text_format(factory: &IDWriteFactory, font_size: f32) -> Result<IDWriteTextFormat> {
        unsafe {
            let font_name = HSTRING::from("Segoe UI Variable Text");
            let locale = HSTRING::from("en-US");
            let fmt = factory.CreateTextFormat(
                &font_name,
                None,
                DWRITE_FONT_WEIGHT_LIGHT,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                font_size,
                &locale,
            )?;
            fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            Ok(fmt)
        }
    }

    fn create_wpm_format(factory: &IDWriteFactory) -> Result<IDWriteTextFormat> {
        unsafe {
            let font_name = HSTRING::from("Segoe UI Variable Text");
            let locale = HSTRING::from("en-US");
            let fmt = factory.CreateTextFormat(
                &font_name,
                None,
                DWRITE_FONT_WEIGHT_LIGHT,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                15.5,
                &locale,
            )?;
            fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
            Ok(fmt)
        }
    }

    unsafe fn rebuild_fade_brush(&mut self) -> Result<()> {
        unsafe {
            let stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 0.0,
                    },
                },
                D2D1_GRADIENT_STOP {
                    position: 0.14,
                    color: D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 1.0,
                    },
                },
                D2D1_GRADIENT_STOP {
                    position: 0.86,
                    color: D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 1.0,
                    },
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 0.0,
                    },
                },
            ];
            let coll = self.dc_rt.CreateGradientStopCollection(
                &stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )?;
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F { x: 0.0, y: 0.0 },
                endPoint: D2D_POINT_2F {
                    x: self.width,
                    y: 0.0,
                },
            };
            self.fade_brush = Some(self.dc_rt.CreateLinearGradientBrush(
                &props,
                Some(&D2D1_BRUSH_PROPERTIES {
                    opacity: 1.0,
                    transform: Matrix3x2::identity(),
                }),
                &coll,
            )?);
            Ok(())
        }
    }

    unsafe fn ensure_theme_brushes(&mut self, theme: TextTheme) -> Result<()> {
        unsafe {
            if self.brush_theme == Some(theme) && self.typed_brush.is_some() {
                return Ok(());
            }
            let (typed_rgb, pending_rgb, err_rgb) = match theme {
                TextTheme::FrostLight => ((0.98, 0.98, 1.0), (0.95, 0.96, 1.0), (1.0, 0.45, 0.45)),
                TextTheme::InkDark => ((0.08, 0.09, 0.12), (0.12, 0.14, 0.18), (0.85, 0.20, 0.22)),
                TextTheme::AmberWarm => ((1.0, 0.91, 0.75), (1.0, 0.88, 0.70), (1.0, 0.42, 0.38)),
            };
            self.typed_brush = Some(self.dc_rt.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: typed_rgb.0,
                    g: typed_rgb.1,
                    b: typed_rgb.2,
                    a: 0.96,
                },
                None,
            )?);
            self.pending_brush = Some(self.dc_rt.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: pending_rgb.0,
                    g: pending_rgb.1,
                    b: pending_rgb.2,
                    a: 0.38,
                },
                None,
            )?);
            self.error_brush = Some(self.dc_rt.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: err_rgb.0,
                    g: err_rgb.1,
                    b: err_rgb.2,
                    a: 0.96,
                },
                None,
            )?);
            self.brush_theme = Some(theme);
            Ok(())
        }
    }

    pub fn resize(&mut self, hwnd: HWND, dpi: f32) -> Result<()> {
        unsafe {
            let mut rc = RECT::default();
            GetClientRect(hwnd, &mut rc)?;
            let w = (rc.right - rc.left).max(1) as u32;
            let h = (rc.bottom - rc.top).max(1) as u32;

            self.dpi = dpi;
            self.phys_w = w;
            self.phys_h = h;
            self.dc_rt.SetDpi(dpi, dpi);
            self.width = w as f32 * 96.0 / dpi;
            self.height = h as f32 * 96.0 / dpi;
            self.alloc_dib(w, h);
            self.rebuild_fade_brush()?;
            self.refresh_backdrop(hwnd);
            Ok(())
        }
    }

    pub fn render(
        &mut self,
        hwnd: HWND,
        engine: &mut TypingEngine,
        config: &AppConfig,
    ) -> Result<()> {
        unsafe {
            if self.mem_dc.0.is_null() || self.dib_bits.is_null() {
                return Ok(());
            }

            if (self.cached_font_size - config.font_size).abs() > 0.1 {
                self.text_format =
                    Self::create_text_format(&self.dwrite_factory, config.font_size)?;
                self.cached_font_size = config.font_size;
                engine.text_dirty = true;
            }

            if self.backdrop_dirty
                || self.cached_blur_enabled != config.blur_enabled
                || (self.cached_blur_strength - config.blur_strength).abs() > 0.01
                || self.cached_theme != config.theme
            {
                self.rebuild_blurred_backdrop(config);
            }

            let removed = engine.trim_history_if_needed(90);
            if removed > 0 {
                engine.text_dirty = true;
            }

            if engine.text_dirty || self.text_layout.is_none() {
                let text = engine.text_string();
                let hstr = HSTRING::from(text.as_str());
                let layout = self.dwrite_factory.CreateTextLayout(
                    hstr.as_wide(),
                    &self.text_format,
                    100_000.0,
                    self.height,
                )?;
                self.text_layout = Some(layout);
                engine.text_dirty = false;

                if removed > 0 {
                    if let Some(ref layout) = self.text_layout {
                        let mut x = 0.0;
                        let mut y = 0.0;
                        let mut metrics = DWRITE_HIT_TEST_METRICS::default();
                        let _ = layout.HitTestTextPosition(
                            engine.cursor as u32,
                            false,
                            &mut x,
                            &mut y,
                            &mut metrics,
                        );
                        let anchor = self.width * 0.38;
                        engine.target_scroll_x = anchor - x;
                        engine.scroll_x = engine.target_scroll_x;
                        engine.target_caret_x = anchor;
                        engine.caret_x = anchor;
                    }
                }
            }

            let anchor_x = self.width * 0.38;
            if let Some(ref layout) = self.text_layout {
                let mut cx = 0.0;
                let mut cy = 0.0;
                let mut metrics = DWRITE_HIT_TEST_METRICS::default();
                let _ = layout.HitTestTextPosition(
                    engine.cursor as u32,
                    false,
                    &mut cx,
                    &mut cy,
                    &mut metrics,
                );
                engine.target_scroll_x = anchor_x - cx;
                engine.target_caret_x = anchor_x;
            }

            // Copy cached radial-blurred backdrop straight into DIB (zero allocations)
            let len = (self.phys_w * self.phys_h) as usize;
            if self.blurred_backdrop.len() == len {
                std::ptr::copy_nonoverlapping(self.blurred_backdrop.as_ptr(), self.dib_bits, len);
            }

            let bind_rc = RECT {
                left: 0,
                top: 0,
                right: self.phys_w as i32,
                bottom: self.phys_h as i32,
            };
            self.dc_rt.BindDC(self.mem_dc, &bind_rc)?;
            self.ensure_theme_brushes(config.theme)?;

            self.dc_rt.BeginDraw();

            // Draw flowing text with horizontal edge fade (using cached brushes)
            if let Some(ref layout) = self.text_layout {
                self.apply_char_brushes(layout, engine)?;

                if let Some(ref fade_brush) = self.fade_brush {
                    let fade_base: ID2D1Brush = fade_brush.cast()?;
                    let bounds = D2D_RECT_F {
                        left: 0.0,
                        top: 0.0,
                        right: self.width,
                        bottom: self.height,
                    };
                    let layer_params = D2D1_LAYER_PARAMETERS {
                        contentBounds: bounds,
                        geometricMask: ManuallyDrop::new(None),
                        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                        maskTransform: Matrix3x2::identity(),
                        opacity: 1.0,
                        opacityBrush: ManuallyDrop::new(Some(fade_base)),
                        layerOptions: D2D1_LAYER_OPTIONS_NONE,
                    };
                    self.dc_rt.PushLayer(&layer_params, self.layer.as_ref());
                }

                let origin = D2D_POINT_2F {
                    x: engine.scroll_x + engine.shake_offset,
                    y: 0.0,
                };
                if let Some(ref default_brush) = self.pending_brush {
                    self.dc_rt.DrawTextLayout(
                        origin,
                        layout,
                        default_brush,
                        D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                    );
                }

                if self.fade_brush.is_some() {
                    self.dc_rt.PopLayer();
                }
            }

            // Draw live WPM below the line (no standing caret line)
            self.draw_wpm(engine, config)?;

            self.dc_rt.EndDraw(None, None)?;

            let size = SIZE {
                cx: self.phys_w as i32,
                cy: self.phys_h as i32,
            };
            let pt_src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = UpdateLayeredWindow(
                hwnd,
                None,
                None,
                Some(&size),
                self.mem_dc,
                Some(&pt_src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            Ok(())
        }
    }

    unsafe fn apply_char_brushes(
        &self,
        layout: &IDWriteTextLayout,
        engine: &TypingEngine,
    ) -> Result<()> {
        unsafe {
            let (Some(typed_brush), Some(pending_brush), Some(error_brush)) =
                (&self.typed_brush, &self.pending_brush, &self.error_brush)
            else {
                return Ok(());
            };

            let total_utf16: u32 = engine.chars.iter().map(|c| c.ch.len_utf16() as u32).sum();
            if total_utf16 == 0 {
                return Ok(());
            }

            let _ = layout.SetDrawingEffect(
                pending_brush,
                DWRITE_TEXT_RANGE {
                    startPosition: 0,
                    length: total_utf16,
                },
            );

            // Group contiguous runs of Typed / Error to minimize SetDrawingEffect COM calls
            let mut run_start = 0u32;
            let mut run_len = 0u32;
            let mut run_status = CharStatus::Pending;
            let mut utf16_pos = 0u32;

            for item in &engine.chars {
                let len = item.ch.len_utf16() as u32;
                if item.status == run_status {
                    run_len += len;
                } else {
                    if run_len > 0 && run_status != CharStatus::Pending {
                        let b = if run_status == CharStatus::Typed {
                            typed_brush
                        } else {
                            error_brush
                        };
                        let _ = layout.SetDrawingEffect(
                            b,
                            DWRITE_TEXT_RANGE {
                                startPosition: run_start,
                                length: run_len,
                            },
                        );
                    }
                    run_start = utf16_pos;
                    run_len = len;
                    run_status = item.status;
                }
                utf16_pos += len;
            }
            if run_len > 0 && run_status != CharStatus::Pending {
                let b = if run_status == CharStatus::Typed {
                    typed_brush
                } else {
                    error_brush
                };
                let _ = layout.SetDrawingEffect(
                    b,
                    DWRITE_TEXT_RANGE {
                        startPosition: run_start,
                        length: run_len,
                    },
                );
            }
            Ok(())
        }
    }

    unsafe fn draw_wpm(&self, engine: &TypingEngine, config: &AppConfig) -> Result<()> {
        unsafe {
            let wpm = engine.display_wpm.round() as u32;
            let label = format!("{wpm}");
            let hstr = HSTRING::from(label.as_str());

            let active_boost = if engine.idle_time < 0.8 {
                1.0
            } else {
                engine.flow_energy.clamp(0.0, 1.0)
            };
            let alpha = 0.28 + 0.70 * active_boost;

            let (r, g, b) = match config.theme {
                TextTheme::FrostLight => (0.95, 0.97, 1.0),
                TextTheme::InkDark => (0.08, 0.10, 0.14),
                TextTheme::AmberWarm => (1.0, 0.90, 0.72),
            };
            let brush = self
                .dc_rt
                .CreateSolidColorBrush(&D2D1_COLOR_F { r, g, b, a: alpha }, None)?;
            let anchor_x = self.width * 0.38;
            let top = (self.height * 0.5) + (config.font_size * 0.64);
            let rect = D2D_RECT_F {
                left: anchor_x - 64.0,
                top,
                right: anchor_x + 64.0,
                bottom: self.height,
            };
            self.dc_rt.DrawText(
                hstr.as_wide(),
                &self.wpm_format,
                &rect,
                &brush,
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                DWRITE_MEASURING_MODE_NATURAL,
            );
            Ok(())
        }
    }
}
