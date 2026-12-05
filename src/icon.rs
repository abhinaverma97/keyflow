use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, HBITMAP, HDC,
};
use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, HICON, ICONINFO};

/// Renders a very minimal, dark, sleek 32x32 ARGB app icon in memory:
/// deep obsidian rounded-square with a clean minimalist flow-line & caret glyph.
pub fn create_minimal_icon() -> HICON {
    unsafe {
        let size = 32i32;
        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = size;
        bmi.bmiHeader.biHeight = -size; // top-down
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB.0;

        let mut bits_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
        let color_bmp: HBITMAP = CreateDIBSection(
            HDC::default(),
            &bmi,
            DIB_RGB_COLORS,
            &mut bits_ptr,
            None,
            0,
        )
        .unwrap_or_default();

        if color_bmp.0.is_null() || bits_ptr.is_null() {
            return HICON::default();
        }

        let pixels = std::slice::from_raw_parts_mut(bits_ptr as *mut u32, (size * size) as usize);

        for y in 0..size {
            for x in 0..size {
                let fx = x as f32 + 0.5;
                let fy = y as f32 + 0.5;

                // Rounded rect SDF (center 16,16, half-extent 13.5, radius 7.0)
                let dx = (fx - 16.0).abs() - (13.5 - 7.0);
                let dy = (fy - 16.0).abs() - (13.5 - 7.0);
                let dist = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - 7.0;

                let bg_alpha = (0.5 - dist).clamp(0.0, 1.0);
                if bg_alpha <= 0.0 {
                    pixels[(y * size + x) as usize] = 0;
                    continue;
                }

                // Deep obsidian gradient + subtle top-edge highlight
                let grad = (fy / 32.0) * 0.04;
                let mut r = 13.0 + grad * 40.0;
                let mut g = 16.0 + grad * 45.0;
                let mut b = 23.0 + grad * 60.0;

                // Subtle 1px inner border ring
                if dist > -1.3 && dist < -0.1 {
                    let ring = 1.0 - ((dist + 0.7).abs() / 0.6).clamp(0.0, 1.0);
                    r += ring * 26.0;
                    g += ring * 32.0;
                    b += ring * 44.0;
                }

                // Minimalist flow-wave line across center + vertical caret
                let wave_y = 16.0 - 2.4 * ((fx - 16.0) * 0.28).sin();
                let in_x = fx >= 7.0 && fx <= 25.0;
                if in_x {
                    let line_d = (fy - wave_y).abs();
                    let line_cov = (1.15 - line_d).clamp(0.0, 1.0);
                    // Fade left/right ends of wave
                    let end_fade = ((fx - 7.0) / 3.0).clamp(0.0, 1.0)
                        * ((25.0 - fx) / 3.0).clamp(0.0, 1.0);
                    let cov = line_cov * end_fade;
                    r = r * (1.0 - cov) + 228.0 * cov;
                    g = g * (1.0 - cov) + 236.0 * cov;
                    b = b * (1.0 - cov) + 248.0 * cov;
                }

                // Sleek sky-blue caret accent at x = 18.5
                let caret_dx = (fx - 18.5).abs();
                let caret_dy = (fy - 16.0).abs();
                if caret_dx < 1.3 && caret_dy < 6.2 {
                    let c_cov = (1.1 - caret_dx).clamp(0.0, 1.0) * ((6.2 - caret_dy) / 1.2).clamp(0.0, 1.0);
                    r = r * (1.0 - c_cov) + 120.0 * c_cov;
                    g = g * (1.0 - c_cov) + 185.0 * c_cov;
                    b = b * (1.0 - c_cov) + 255.0 * c_cov;
                }

                let a = (bg_alpha * 255.0).round() as u32;
                let ri = (r.clamp(0.0, 255.0) * bg_alpha).round() as u32;
                let gi = (g.clamp(0.0, 255.0) * bg_alpha).round() as u32;
                let bi = (b.clamp(0.0, 255.0) * bg_alpha).round() as u32;

                pixels[(y * size + x) as usize] = (a << 24) | (ri << 16) | (gi << 8) | bi;
            }
        }

        let mask_bmp: HBITMAP = CreateBitmap(size, size, 1, 1, None);
        let ii = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask_bmp,
            hbmColor: color_bmp,
        };
        let icon = CreateIconIndirect(&ii).unwrap_or_default();
        let _ = DeleteObject(color_bmp);
        let _ = DeleteObject(mask_bmp);
        icon
    }
}
