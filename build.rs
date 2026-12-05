use std::fs;
use std::path::Path;

fn render_icon_rgba(size: u32) -> Vec<u8> {
    let mut bgra = vec![0u8; (size * size * 4) as usize];
    let s = size as f32;
    let half = s * 0.5;
    let extent = s * 0.422;
    let radius = s * 0.218;

    for y in 0..size {
        for x in 0..size {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;

            let dx = (fx - half).abs() - (extent - radius);
            let dy = (fy - half).abs() - (extent - radius);
            let dist = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - radius;

            let bg_alpha = (0.5 - dist).clamp(0.0, 1.0);
            if bg_alpha <= 0.0 {
                continue;
            }

            let grad = (fy / s) * 0.04;
            let mut r = 13.0 + grad * 40.0;
            let mut g = 16.0 + grad * 45.0;
            let mut b = 23.0 + grad * 60.0;

            let border_w = (s * 0.038).max(1.0);
            if dist > -border_w && dist < -0.1 {
                let mid = -border_w * 0.5;
                let ring = 1.0 - ((dist - mid).abs() / (border_w * 0.5)).clamp(0.0, 1.0);
                r += ring * 28.0;
                g += ring * 34.0;
                b += ring * 48.0;
            }

            let wave_amp = s * 0.075;
            let wave_freq = 0.28 * (32.0 / s);
            let wave_y = half - wave_amp * ((fx - half) * wave_freq).sin();
            let x_min = s * 0.22;
            let x_max = s * 0.78;
            if fx >= x_min && fx <= x_max {
                let thick = (s * 0.036).max(1.1);
                let line_d = (fy - wave_y).abs();
                let line_cov = (thick - line_d).clamp(0.0, 1.0);
                let fade_len = s * 0.09;
                let end_fade = ((fx - x_min) / fade_len).clamp(0.0, 1.0)
                    * ((x_max - fx) / fade_len).clamp(0.0, 1.0);
                let cov = line_cov * end_fade;
                r = r * (1.0 - cov) + 228.0 * cov;
                g = g * (1.0 - cov) + 236.0 * cov;
                b = b * (1.0 - cov) + 248.0 * cov;
            }

            let caret_x = s * 0.578;
            let caret_w = (s * 0.04).max(1.1);
            let caret_h = s * 0.195;
            let caret_dx = (fx - caret_x).abs();
            let caret_dy = (fy - half).abs();
            if caret_dx < caret_w && caret_dy < caret_h {
                let c_cov = (caret_w - caret_dx).clamp(0.0, 1.0)
                    * ((caret_h - caret_dy) / (s * 0.04).max(1.0)).clamp(0.0, 1.0);
                r = r * (1.0 - c_cov) + 120.0 * c_cov;
                g = g * (1.0 - c_cov) + 185.0 * c_cov;
                b = b * (1.0 - c_cov) + 255.0 * c_cov;
            }

            // ICO DIB stores rows bottom-up, non-premultiplied BGRA
            let dst_y = size - 1 - y;
            let idx = ((dst_y * size + x) * 4) as usize;
            bgra[idx] = b.clamp(0.0, 255.0).round() as u8;
            bgra[idx + 1] = g.clamp(0.0, 255.0).round() as u8;
            bgra[idx + 2] = r.clamp(0.0, 255.0).round() as u8;
            bgra[idx + 3] = (bg_alpha * 255.0).round() as u8;
        }
    }
    bgra
}

fn build_ico_dib_entry(size: u32) -> Vec<u8> {
    let pixels = render_icon_rgba(size);
    let and_row_bytes = ((size + 31) / 32) * 4;
    let and_size = (and_row_bytes * size) as usize;

    let mut data = Vec::with_capacity(40 + pixels.len() + and_size);
    // BITMAPINFOHEADER (40 bytes)
    data.extend_from_slice(&40u32.to_le_bytes()); // biSize
    data.extend_from_slice(&(size as i32).to_le_bytes()); // biWidth
    data.extend_from_slice(&((size * 2) as i32).to_le_bytes()); // biHeight (color + mask)
    data.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
    data.extend_from_slice(&32u16.to_le_bytes()); // biBitCount
    data.extend_from_slice(&0u32.to_le_bytes()); // biCompression (BI_RGB)
    data.extend_from_slice(&((pixels.len() + and_size) as u32).to_le_bytes()); // biSizeImage
    data.extend_from_slice(&0i32.to_le_bytes());
    data.extend_from_slice(&0i32.to_le_bytes());
    data.extend_from_slice(&0u32.to_le_bytes());
    data.extend_from_slice(&0u32.to_le_bytes());

    data.extend_from_slice(&pixels);
    data.resize(data.len() + and_size, 0); // AND mask = 0 (alpha channel controls transparency)
    data
}

fn write_ico(path: &Path) {
    let sizes: &[u32] = &[16, 32, 48, 256];
    let entries: Vec<Vec<u8>> = sizes.iter().map(|&sz| build_ico_dib_entry(sz)).collect();

    let mut ico = Vec::new();
    // ICONDIR (6 bytes)
    ico.extend_from_slice(&0u16.to_le_bytes()); // reserved
    ico.extend_from_slice(&1u16.to_le_bytes()); // type = 1 (icon)
    ico.extend_from_slice(&(sizes.len() as u16).to_le_bytes()); // count

    let mut offset = 6 + (sizes.len() * 16);
    for (i, &sz) in sizes.iter().enumerate() {
        let dim = if sz >= 256 { 0u8 } else { sz as u8 };
        ico.push(dim); // bWidth
        ico.push(dim); // bHeight
        ico.push(0); // bColorCount
        ico.push(0); // bReserved
        ico.extend_from_slice(&1u16.to_le_bytes()); // wPlanes
        ico.extend_from_slice(&32u16.to_le_bytes()); // wBitCount
        ico.extend_from_slice(&(entries[i].len() as u32).to_le_bytes()); // dwBytesInRes
        ico.extend_from_slice(&(offset as u32).to_le_bytes()); // dwImageOffset
        offset += entries[i].len();
    }

    for entry in entries {
        ico.extend_from_slice(&entry);
    }

    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    fs::write(path, ico).expect("Failed to write keyflow.ico");
}

fn main() {
    let ico_path = Path::new("assets/keyflow.ico");
    write_ico(ico_path);

    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/keyflow.ico");
    res.compile().expect("Failed to embed Windows icon resource");
}
