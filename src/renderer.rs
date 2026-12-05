use std::mem::ManuallyDrop;
use windows::Foundation::Numerics::Matrix3x2;
use windows::core::{Interface, Result, HSTRING};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_IGNORE, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BORDER_MODE_HARD,
    D2D1_COLOR_F, D2D1_COMPOSITE_MODE_SOURCE_OVER, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT,
    D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    CLSID_D2D1GaussianBlur, D2D1CreateFactory, ID2D1Bitmap1, ID2D1Brush, ID2D1Device,
    ID2D1DeviceContext, ID2D1Effect, ID2D1Factory1, ID2D1LinearGradientBrush,
    ID2D1RadialGradientBrush, ID2D1RenderTarget, ID2D1SolidColorBrush,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_NONE,
    D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1, D2D1_BRUSH_PROPERTIES,
    D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_GAMMA_2_2, D2D1_GAUSSIANBLUR_PROP_BORDER_MODE,
    D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION, D2D1_INTERPOLATION_MODE_LINEAR,
    D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_PROPERTY_TYPE_ENUM, D2D1_PROPERTY_TYPE_FLOAT, D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES,
    D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, IDWriteTextLayout,
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_LIGHT, DWRITE_HIT_TEST_METRICS, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_RANGE,
    DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGIDevice, IDXGIFactory2, IDXGISurface, IDXGISwapChain1, DXGI_PRESENT, DXGI_SWAP_CHAIN_DESC1,
    DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, PaintDesktop, SelectObject,
    SetViewportOrgEx, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC,
};
use windows::Win32::UI::WindowsAndMessaging::{GetClientRect, GetWindowRect};

use crate::config::{AppConfig, TextTheme};
use crate::engine::{CharStatus, TypingEngine};

pub struct Renderer {
    _d3d_device: ID3D11Device,
    _dcomp_device: IDCompositionDevice,
    _dcomp_target: IDCompositionTarget,
    _dcomp_visual: IDCompositionVisual,
    swap_chain: IDXGISwapChain1,
    _d2d_factory: ID2D1Factory1,
    _d2d_device: ID2D1Device,
    d2d_ctx: ID2D1DeviceContext,
    d2d_rt: ID2D1RenderTarget,
    dwrite_factory: IDWriteFactory,
    text_format: IDWriteTextFormat,
    wpm_format: IDWriteTextFormat,
    text_layout: Option<IDWriteTextLayout>,
    backdrop_bmp: Option<ID2D1Bitmap1>,
    blur_effect: Option<ID2D1Effect>,
    cached_font_size: f32,
    phys_w: u32,
    phys_h: u32,
    width: f32,
    height: f32,
    dpi: f32,
}

impl Renderer {
    pub fn new(hwnd: HWND, width: u32, height: u32, dpi: f32, font_size: f32) -> Result<Self> {
        unsafe {
            let mut d3d_device: Option<ID3D11Device> = None;
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                None,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut d3d_device),
                None,
                None,
            )?;
            let d3d_device = d3d_device.unwrap();
            let dxgi_device: IDXGIDevice = d3d_device.cast()?;
            let dxgi_adapter = dxgi_device.GetAdapter()?;
            let dxgi_factory: IDXGIFactory2 = dxgi_adapter.GetParent()?;

            let swap_desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: width.max(1),
                Height: height.max(1),
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                Stereo: false.into(),
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: windows::Win32::Graphics::Dxgi::DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                Flags: 0,
            };

            let swap_chain =
                dxgi_factory.CreateSwapChainForComposition(&d3d_device, &swap_desc, None)?;

            let dcomp_device: IDCompositionDevice = DCompositionCreateDevice(&dxgi_device)?;
            let dcomp_target = dcomp_device.CreateTargetForHwnd(hwnd, true)?;
            let dcomp_visual = dcomp_device.CreateVisual()?;
            dcomp_visual.SetContent(&swap_chain)?;
            dcomp_target.SetRoot(&dcomp_visual)?;
            dcomp_device.Commit()?;

            let d2d_factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let d2d_device = d2d_factory.CreateDevice(&dxgi_device)?;
            let d2d_ctx = d2d_device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            d2d_ctx.SetDpi(dpi, dpi);
            let d2d_rt: ID2D1RenderTarget = d2d_ctx.cast()?;

            let blur_effect = d2d_ctx.CreateEffect(&CLSID_D2D1GaussianBlur).ok();
            if let Some(ref fx) = blur_effect {
                let border_mode = D2D1_BORDER_MODE_HARD.0 as u32;
                let _ = fx.SetValue(
                    D2D1_GAUSSIANBLUR_PROP_BORDER_MODE.0 as u32,
                    D2D1_PROPERTY_TYPE_ENUM,
                    &border_mode.to_le_bytes(),
                );
            }

            let dwrite_factory: IDWriteFactory =
                DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let text_format = Self::create_text_format(&dwrite_factory, font_size)?;
            let wpm_format = Self::create_wpm_format(&dwrite_factory)?;

            let mut renderer = Self {
                _d3d_device: d3d_device,
                _dcomp_device: dcomp_device,
                _dcomp_target: dcomp_target,
                _dcomp_visual: dcomp_visual,
                swap_chain,
                _d2d_factory: d2d_factory,
                _d2d_device: d2d_device,
                d2d_ctx,
                d2d_rt,
                dwrite_factory,
                text_format,
                wpm_format,
                text_layout: None,
                backdrop_bmp: None,
                blur_effect,
                cached_font_size: font_size,
                phys_w: width.max(1),
                phys_h: height.max(1),
                width: width as f32 * 96.0 / dpi,
                height: height as f32 * 96.0 / dpi,
                dpi,
            };
            renderer.bind_swapchain_target()?;
            renderer.refresh_backdrop(hwnd);
            Ok(renderer)
        }
    }

    /// Captures the exact Windows desktop wallpaper pixels behind `hwnd` using `PaintDesktop`
    /// so we can apply a genuine GPU Gaussian blur with a soft radial mask.
    pub fn refresh_backdrop(&mut self, hwnd: HWND) {
        unsafe {
            let mut wr = RECT::default();
            if GetWindowRect(hwnd, &mut wr).is_err() {
                return;
            }
            let w = self.phys_w as i32;
            let h = self.phys_h as i32;
            if w <= 0 || h <= 0 {
                return;
            }

            let mem_dc = CreateCompatibleDC(HDC::default());
            if mem_dc.0.is_null() {
                return;
            }

            let mut bmi = BITMAPINFO::default();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = w;
            bmi.bmiHeader.biHeight = -h; // top-down
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB.0;

            let mut bits_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
            let dib: HBITMAP = CreateDIBSection(
                mem_dc,
                &bmi,
                DIB_RGB_COLORS,
                &mut bits_ptr,
                None,
                0,
            )
            .unwrap_or_default();

            if !dib.0.is_null() && !bits_ptr.is_null() {
                let old = SelectObject(mem_dc, dib);
                let mut old_org = POINT::default();
                let _ = SetViewportOrgEx(mem_dc, -wr.left, -wr.top, Some(&mut old_org));
                let painted = PaintDesktop(mem_dc).as_bool();
                let _ = SetViewportOrgEx(mem_dc, old_org.x, old_org.y, None);

                if painted {
                    let pitch = (w * 4) as u32;
                    let props = D2D1_BITMAP_PROPERTIES1 {
                        pixelFormat: D2D1_PIXEL_FORMAT {
                            format: DXGI_FORMAT_B8G8R8A8_UNORM,
                            alphaMode: D2D1_ALPHA_MODE_IGNORE,
                        },
                        dpiX: self.dpi,
                        dpiY: self.dpi,
                        bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
                        colorContext: ManuallyDrop::new(None),
                    };
                    if let Ok(bmp) = self.d2d_ctx.CreateBitmap(
                        D2D_SIZE_U {
                            width: w as u32,
                            height: h as u32,
                        },
                        Some(bits_ptr as *const _),
                        pitch,
                        &props,
                    ) {
                        self.backdrop_bmp = Some(bmp);
                    }
                }
                SelectObject(mem_dc, old);
                let _ = DeleteObject(dib);
            }
            let _ = DeleteDC(mem_dc);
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

    fn bind_swapchain_target(&mut self) -> Result<()> {
        unsafe {
            let surface: IDXGISurface = self.swap_chain.GetBuffer(0)?;
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: self.dpi,
                dpiY: self.dpi,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                colorContext: ManuallyDrop::new(None),
            };
            let bitmap: ID2D1Bitmap1 = self
                .d2d_ctx
                .CreateBitmapFromDxgiSurface(&surface, Some(&props))?;
            self.d2d_ctx.SetTarget(&bitmap);
            Ok(())
        }
    }

    pub fn resize(&mut self, hwnd: HWND, dpi: f32) -> Result<()> {
        unsafe {
            let mut rc = RECT::default();
            GetClientRect(hwnd, &mut rc)?;
            let w = (rc.right - rc.left).max(1) as u32;
            let h = (rc.bottom - rc.top).max(1) as u32;

            self.d2d_ctx.SetTarget(None);
            self.swap_chain.ResizeBuffers(
                2,
                w,
                h,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                windows::Win32::Graphics::Dxgi::DXGI_SWAP_CHAIN_FLAG(0),
            )?;
            self.dpi = dpi;
            self.phys_w = w;
            self.phys_h = h;
            self.d2d_ctx.SetDpi(dpi, dpi);
            self.width = w as f32 * 96.0 / dpi;
            self.height = h as f32 * 96.0 / dpi;
            self.bind_swapchain_target()?;
            self.refresh_backdrop(hwnd);
            Ok(())
        }
    }

    pub fn render(&mut self, engine: &mut TypingEngine, config: &AppConfig) -> Result<()> {
        unsafe {
            if (self.cached_font_size - config.font_size).abs() > 0.1 {
                self.text_format =
                    Self::create_text_format(&self.dwrite_factory, config.font_size)?;
                self.cached_font_size = config.font_size;
                engine.text_dirty = true;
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

            self.d2d_ctx.BeginDraw();
            self.d2d_ctx.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));

            // 1. True radial Gaussian blur of the desktop wallpaper behind the text
            if config.blur_enabled && config.blur_strength > 0.01 {
                self.draw_radial_blur(config)?;
            }

            // 2. Per-character styling & horizontal edge-fade layer
            if let Some(ref layout) = self.text_layout {
                self.apply_char_brushes(layout, engine, config.theme)?;

                let fade_brush = self.create_horizontal_fade_brush()?;
                let fade_brush_base: ID2D1Brush = fade_brush.cast()?;
                let bounds = D2D_RECT_F {
                    left: 0.0,
                    top: 0.0,
                    right: self.width,
                    bottom: self.height,
                };
                let layer_params = D2D1_LAYER_PARAMETERS1 {
                    contentBounds: bounds,
                    geometricMask: ManuallyDrop::new(None),
                    maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    maskTransform: Matrix3x2::identity(),
                    opacity: 1.0,
                    opacityBrush: ManuallyDrop::new(Some(fade_brush_base)),
                    layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                };
                self.d2d_ctx.PushLayer(&layer_params, None);

                let origin = D2D_POINT_2F {
                    x: engine.scroll_x + engine.shake_offset,
                    y: 0.0,
                };
                let default_brush = self.create_solid_brush(D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.35,
                })?;
                self.d2d_ctx.DrawTextLayout(
                    origin,
                    layout,
                    &default_brush,
                    windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                );

                self.d2d_ctx.PopLayer();
            }

            // 3. Smooth breathing caret (identical in idle and active)
            self.draw_caret(engine, config)?;

            // 4. Live WPM count just below the line
            self.draw_wpm(engine, config)?;

            self.d2d_ctx.EndDraw(None, None)?;
            self.swap_chain.Present(1, DXGI_PRESENT(0)).ok()?;
            Ok(())
        }
    }

    unsafe fn create_solid_brush(&self, color: D2D1_COLOR_F) -> Result<ID2D1SolidColorBrush> {
        unsafe { self.d2d_rt.CreateSolidColorBrush(&color, None) }
    }

    unsafe fn draw_radial_blur(&self, config: &AppConfig) -> Result<()> {
        unsafe {
            let s = config.blur_strength.clamp(0.0, 1.0);
            let radial_mask = self.create_radial_mask_brush(1.0)?;
            let radial_mask_base: ID2D1Brush = radial_mask.cast()?;

            if let (Some(bmp), Some(fx)) = (&self.backdrop_bmp, &self.blur_effect) {
                let std_dev: f32 = (s * 26.0).max(0.5);
                fx.SetInput(0, bmp, true);
                let _ = fx.SetValue(
                    D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32,
                    D2D1_PROPERTY_TYPE_FLOAT,
                    &std_dev.to_le_bytes(),
                );

                let bounds = D2D_RECT_F {
                    left: 0.0,
                    top: 0.0,
                    right: self.width,
                    bottom: self.height,
                };
                let layer_params = D2D1_LAYER_PARAMETERS1 {
                    contentBounds: bounds,
                    geometricMask: ManuallyDrop::new(None),
                    maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    maskTransform: Matrix3x2::identity(),
                    opacity: 1.0,
                    opacityBrush: ManuallyDrop::new(Some(radial_mask_base)),
                    layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                };
                self.d2d_ctx.PushLayer(&layer_params, None);
                if let Ok(output) = fx.GetOutput() {
                    self.d2d_ctx.DrawImage(
                        &output,
                        None,
                        None,
                        D2D1_INTERPOLATION_MODE_LINEAR,
                        D2D1_COMPOSITE_MODE_SOURCE_OVER,
                    );
                }
                self.d2d_ctx.PopLayer();
            }

            // Very light radial scrim (just enough contrast on bright wallpapers, not blackening)
            let (tr, tg, tb, max_tint) = match config.theme {
                TextTheme::FrostLight => (0.04, 0.05, 0.08, 0.24 * s),
                TextTheme::InkDark => (0.96, 0.97, 0.99, 0.26 * s),
                TextTheme::AmberWarm => (0.06, 0.04, 0.03, 0.24 * s),
            };
            let tint_stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: D2D1_COLOR_F {
                        r: tr,
                        g: tg,
                        b: tb,
                        a: max_tint,
                    },
                },
                D2D1_GRADIENT_STOP {
                    position: 0.58,
                    color: D2D1_COLOR_F {
                        r: tr,
                        g: tg,
                        b: tb,
                        a: max_tint * 0.45,
                    },
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: D2D1_COLOR_F {
                        r: tr,
                        g: tg,
                        b: tb,
                        a: 0.0,
                    },
                },
            ];
            let tint_coll = self.d2d_rt.CreateGradientStopCollection(
                &tint_stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )?;
            let tint_props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                center: D2D_POINT_2F {
                    x: self.width * 0.5,
                    y: self.height * 0.5,
                },
                gradientOriginOffset: D2D_POINT_2F { x: 0.0, y: 0.0 },
                radiusX: self.width * 0.49,
                radiusY: self.height * 0.48,
            };
            let tint_brush: ID2D1RadialGradientBrush =
                self.d2d_rt
                    .CreateRadialGradientBrush(&tint_props, None, &tint_coll)?;
            self.d2d_ctx.FillRectangle(
                &D2D_RECT_F {
                    left: 0.0,
                    top: 0.0,
                    right: self.width,
                    bottom: self.height,
                },
                &tint_brush,
            );

            Ok(())
        }
    }

    unsafe fn create_radial_mask_brush(&self, peak_alpha: f32) -> Result<ID2D1RadialGradientBrush> {
        unsafe {
            let stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: peak_alpha,
                    },
                },
                D2D1_GRADIENT_STOP {
                    position: 0.52,
                    color: D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: peak_alpha * 0.78,
                    },
                },
                D2D1_GRADIENT_STOP {
                    position: 0.80,
                    color: D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: peak_alpha * 0.25,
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
            let coll = self.d2d_rt.CreateGradientStopCollection(
                &stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )?;
            let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                center: D2D_POINT_2F {
                    x: self.width * 0.5,
                    y: self.height * 0.5,
                },
                gradientOriginOffset: D2D_POINT_2F { x: 0.0, y: 0.0 },
                radiusX: self.width * 0.49,
                radiusY: self.height * 0.48,
            };
            self.d2d_rt
                .CreateRadialGradientBrush(&props, None, &coll)
        }
    }

    unsafe fn create_horizontal_fade_brush(&self) -> Result<ID2D1LinearGradientBrush> {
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
            let coll = self.d2d_rt.CreateGradientStopCollection(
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
            self.d2d_rt.CreateLinearGradientBrush(
                &props,
                Some(&D2D1_BRUSH_PROPERTIES {
                    opacity: 1.0,
                    transform: Matrix3x2::identity(),
                }),
                &coll,
            )
        }
    }

    unsafe fn apply_char_brushes(
        &self,
        layout: &IDWriteTextLayout,
        engine: &TypingEngine,
        theme: TextTheme,
    ) -> Result<()> {
        unsafe {
            let (typed_rgb, pending_rgb, err_rgb) = match theme {
                TextTheme::FrostLight => ((0.98, 0.98, 1.0), (0.95, 0.96, 1.0), (1.0, 0.45, 0.45)),
                TextTheme::InkDark => ((0.08, 0.09, 0.12), (0.12, 0.14, 0.18), (0.85, 0.20, 0.22)),
                TextTheme::AmberWarm => ((1.0, 0.91, 0.75), (1.0, 0.88, 0.70), (1.0, 0.42, 0.38)),
            };

            let typed_brush = self.create_solid_brush(D2D1_COLOR_F {
                r: typed_rgb.0,
                g: typed_rgb.1,
                b: typed_rgb.2,
                a: 0.96,
            })?;
            let pending_brush = self.create_solid_brush(D2D1_COLOR_F {
                r: pending_rgb.0,
                g: pending_rgb.1,
                b: pending_rgb.2,
                a: 0.38,
            })?;
            let error_brush = self.create_solid_brush(D2D1_COLOR_F {
                r: err_rgb.0,
                g: err_rgb.1,
                b: err_rgb.2,
                a: 0.96,
            })?;

            let total_utf16: u32 = engine.chars.iter().map(|c| c.ch.len_utf16() as u32).sum();
            if total_utf16 == 0 {
                return Ok(());
            }

            let _ = layout.SetDrawingEffect(
                &pending_brush,
                DWRITE_TEXT_RANGE {
                    startPosition: 0,
                    length: total_utf16,
                },
            );

            let mut utf16_pos: u32 = 0;
            for item in &engine.chars {
                let len = item.ch.len_utf16() as u32;
                let range = DWRITE_TEXT_RANGE {
                    startPosition: utf16_pos,
                    length: len,
                };
                match item.status {
                    CharStatus::Typed => {
                        if item.pop_t < 0.99 {
                            let alpha = 0.55 + 0.41 * item.pop_t;
                            let b = self.create_solid_brush(D2D1_COLOR_F {
                                r: typed_rgb.0,
                                g: typed_rgb.1,
                                b: typed_rgb.2,
                                a: alpha,
                            })?;
                            let _ = layout.SetDrawingEffect(&b, range);
                        } else {
                            let _ = layout.SetDrawingEffect(&typed_brush, range);
                        }
                    }
                    CharStatus::Error => {
                        let _ = layout.SetDrawingEffect(&error_brush, range);
                    }
                    CharStatus::Pending => {}
                }
                utf16_pos += len;
            }
            Ok(())
        }
    }

    unsafe fn draw_caret(&self, engine: &TypingEngine, config: &AppConfig) -> Result<()> {
        unsafe {
            let pulse = if engine.idle_time > 0.6 {
                0.45 + 0.55 * (engine.caret_pulse.sin() * 0.5 + 0.5)
            } else {
                0.95
            };
            let (r, g, b) = match config.theme {
                TextTheme::FrostLight => (0.62, 0.82, 1.0),
                TextTheme::InkDark => (0.15, 0.42, 0.88),
                TextTheme::AmberWarm => (1.0, 0.76, 0.40),
            };
            let brush = self.create_solid_brush(D2D1_COLOR_F {
                r,
                g,
                b,
                a: pulse,
            })?;

            let caret_h = config.font_size * 1.18;
            let top = (self.height - caret_h) * 0.5;
            let x = engine.caret_x + engine.shake_offset - 1.0;

            let rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: x,
                    top,
                    right: x + 2.2,
                    bottom: top + caret_h,
                },
                radiusX: 1.1,
                radiusY: 1.1,
            };
            self.d2d_ctx.FillRoundedRectangle(&rr, &brush);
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
            let brush = self.create_solid_brush(D2D1_COLOR_F { r, g, b, a: alpha })?;
            let anchor_x = self.width * 0.38;
            let top = (self.height * 0.5) + (config.font_size * 0.64);
            let rect = D2D_RECT_F {
                left: anchor_x - 64.0,
                top,
                right: anchor_x + 64.0,
                bottom: self.height,
            };
            self.d2d_ctx.DrawText(
                hstr.as_wide(),
                &self.wpm_format,
                &rect,
                &brush,
                windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
            );
            Ok(())
        }
    }
}
