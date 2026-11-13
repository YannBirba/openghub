//! The Open G HUB tray glyph: an original hexagon ring with a centre dot,
//! rasterised with 4×4 supersampling (no image asset needed).

/// Accent colour of the glyph (`#00A3FF`).
pub const ACCENT: [u8; 3] = [0x00, 0xA3, 0xFF];

/// Whether `(x, y)` lies inside the pointy-top hexagon of circumradius `r`
/// centred on the origin.
fn in_hexagon(x: f32, y: f32, r: f32) -> bool {
    let (ax, ay) = (x.abs(), y.abs());
    let half_width = r * 0.866_025_4; // r · √3 / 2
    ax <= half_width && ay <= r - ax * 0.577_350_3 // r − |x| / √3
}

/// Straight (not premultiplied) RGBA pixels, row-major, `size × size`.
pub fn hexagon_rgba(size: u32) -> Vec<u8> {
    const SS: u32 = 4;
    let s = size as f32;
    let c = s / 2.0;
    let outer = s * 0.48;
    let inner = s * 0.30;
    let dot = s * 0.14;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for py in 0..size {
        for px in 0..size {
            let mut hits = 0u32;
            for sy in 0..SS {
                for sx in 0..SS {
                    let x = px as f32 + (sx as f32 + 0.5) / SS as f32 - c;
                    let y = py as f32 + (sy as f32 + 0.5) / SS as f32 - c;
                    let ring = in_hexagon(x, y, outer) && !in_hexagon(x, y, inner);
                    if ring || in_hexagon(x, y, dot) {
                        hits += 1;
                    }
                }
            }
            let alpha = (hits * 255 / (SS * SS)) as u8;
            out.extend_from_slice(&[ACCENT[0], ACCENT[1], ACCENT[2], alpha]);
        }
    }
    out
}

/// ARGB32 in network byte order (`[a, r, g, b]` per pixel), the
/// StatusNotifierItem `IconPixmap` format.
pub fn to_argb_be(rgba: &[u8]) -> Vec<u8> {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .flat_map(|&[r, g, b, a]| [a, r, g, b])
        .collect()
}

/// Premultiplied BGRA, the layout of a 32-bit Windows DIB with alpha.
pub fn to_bgra_premultiplied(rgba: &[u8]) -> Vec<u8> {
    let pm = |c: u8, a: u8| ((u16::from(c) * u16::from(a) + 127) / 255) as u8;
    rgba.as_chunks::<4>()
        .0
        .iter()
        .flat_map(|&[r, g, b, a]| [pm(b, a), pm(g, a), pm(r, a), a])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glyph_shape() {
        let px = hexagon_rgba(32);
        assert_eq!(px.len(), 32 * 32 * 4);
        let alpha = |x: usize, y: usize| px[(y * 32 + x) * 4 + 3];
        assert_eq!(alpha(0, 0), 0, "corner transparent");
        assert_eq!(alpha(16, 16), 255, "centre dot");
        assert_eq!(alpha(16, 2), 255, "ring top");
        assert_eq!(alpha(16, 9), 0, "gap between ring and dot");
        assert_eq!(
            to_argb_be(&px[..4]),
            vec![0, ACCENT[0], ACCENT[1], ACCENT[2]]
        );
        let bgra = to_bgra_premultiplied(&[0xFF, 0x80, 0x00, 0x80]);
        assert_eq!(bgra, vec![0x00, 0x40, 0x80, 0x80]);
    }
}
