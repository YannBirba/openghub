//! Screen sampling (F-LGT-09): the average colour of a region, read on a
//! few rows of pixels (never the whole screen), and the small preview the
//! region editor shows (`SET /lighting/screen_sampler/refresh_preview`).
//!
//! G HUB's region function is `AVERAGE_COLOR`. HYPOTHESIS: an average of
//! [`ROWS`] evenly spaced rows of at most [`COLUMNS`] evenly spaced pixels
//! is close enough to the average of every pixel; it reads about 1/100th
//! of a full-screen region.

use ogh_model::lighting_adv::Region;
use ogh_model::lighting_fx::Rgb8;

use super::{Run, ScreenSource};

/// Rows read per region.
pub const ROWS: usize = 8;
/// Pixels summed per row, at most.
pub const COLUMNS: usize = 64;
/// Preview width, pixels (its height keeps the screen's aspect).
pub const PREVIEW_WIDTH: u32 = 192;

/// Sum of sampled pixels: red, green, blue, count.
pub type Sum = [u64; 4];

/// The rows read for `region` on a `w × h` screen, written to `out`;
/// returns how many (fewer than [`ROWS`] on a region that short).
pub fn plan(region: &Region, w: u32, h: u32, out: &mut [Run]) -> usize {
    let (x0, y0, x1, y1) = region.pixels(w, h);
    let rows = ((y1 - y0) as usize).min(ROWS).min(out.len());
    for (i, run) in out.iter_mut().take(rows).enumerate() {
        // Middles of `rows` equal bands.
        let y = y0 + ((2 * i as u64 + 1) * u64::from(y1 - y0) / (2 * rows as u64)) as u32;
        *run = Run { y, x0, x1 };
    }
    rows
}

/// Adds the pixels of a run (BGRx, 4 bytes each) to `sum`, at most
/// [`COLUMNS`] of them, evenly spaced.
pub fn accumulate(bgrx: &[u8], sum: &mut Sum) {
    let n = bgrx.len() / 4;
    if n == 0 {
        return;
    }
    let step = n.div_ceil(COLUMNS);
    for px in bgrx.as_chunks::<4>().0.iter().step_by(step) {
        sum[0] += u64::from(px[2]);
        sum[1] += u64::from(px[1]);
        sum[2] += u64::from(px[0]);
        sum[3] += 1;
    }
}

/// Average colour of `sum`, `None` when nothing was summed.
pub fn average(sum: &Sum) -> Option<Rgb8> {
    let n = sum[3];
    (n > 0).then(|| [0, 1, 2].map(|c| ((sum[c] + n / 2) / n) as u8))
}

/// Preview height for a `w × h` screen.
pub fn preview_height(w: u32, h: u32) -> u32 {
    (u64::from(PREVIEW_WIDTH) * u64::from(h) / u64::from(w.max(1))).clamp(1, u64::from(PREVIEW_WIDTH)) as u32
}

/// A [`PREVIEW_WIDTH`]-wide picture of the screen as a 24-bit BMP file:
/// one screen row per preview row, every pixel of a preview cell's row
/// averaged. Made only on request (the region editor).
pub fn preview(src: &mut dyn ScreenSource) -> Result<Vec<u8>, String> {
    let (w, h) = src.size();
    if w == 0 || h == 0 {
        return Err("empty screen".into());
    }
    let ph = preview_height(w, h);
    let runs: Vec<Run> = (0..ph)
        .map(|r| Run { y: ((2 * u64::from(r) + 1) * u64::from(h) / (2 * u64::from(ph))) as u32, x0: 0, x1: w })
        .collect();
    let pw = PREVIEW_WIDTH as usize;
    let mut rgb = vec![0u8; pw * ph as usize * 3];
    // A new picture may not be ready on the first call (Desktop
    // Duplication only returns changes): a few tries.
    let mut read = false;
    for _ in 0..10 {
        read = src.read(&runs, &mut |i, px| downscale_row(px, &mut rgb[i * pw * 3..(i + 1) * pw * 3]))?;
        if read {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    if !read {
        return Err("no screen picture".into());
    }
    Ok(bmp(PREVIEW_WIDTH, ph, &rgb))
}

/// `bgrx` (a screen row) averaged into `out.len() / 3` RGB cells.
pub fn downscale_row(bgrx: &[u8], out: &mut [u8]) {
    let n = bgrx.len() / 4;
    let cells = out.len() / 3;
    if n == 0 || cells == 0 {
        return;
    }
    for (c, cell) in out.as_chunks_mut::<3>().0.iter_mut().enumerate() {
        let (a, b) = (c * n / cells, ((c + 1) * n / cells).max(c * n / cells + 1).min(n));
        let mut sum: Sum = [0; 4];
        accumulate(&bgrx[a * 4..b * 4], &mut sum);
        if let Some(rgb) = average(&sum) {
            *cell = rgb;
        }
    }
}

/// A 24-bit BMP file of `rgb` (top row first).
pub fn bmp(w: u32, h: u32, rgb: &[u8]) -> Vec<u8> {
    let stride = (w as usize * 3).div_ceil(4) * 4;
    let size = 54 + stride * h as usize;
    let mut out = Vec::with_capacity(size);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(size as u32).to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(w as i32).to_le_bytes());
    out.extend_from_slice(&(h as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(&[0; 24]);
    // Bottom row first, BGR, rows padded to 4 bytes.
    for row in (0..h as usize).rev() {
        let line = &rgb[row * w as usize * 3..(row + 1) * w as usize * 3];
        for px in line.as_chunks::<3>().0 {
            out.extend_from_slice(&[px[2], px[1], px[0]]);
        }
        out.resize(out.len() + stride - w as usize * 3, 0);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{accumulate, average, bmp, downscale_row, plan, preview, Sum, COLUMNS, ROWS};
    use crate::capture::{Run, ScreenSource};
    use ogh_model::lighting_adv::Region;

    /// A screen whose left half is red and right half blue.
    struct Halves(u32, u32);

    impl ScreenSource for Halves {
        fn size(&self) -> (u32, u32) {
            (self.0, self.1)
        }
        fn read(&mut self, runs: &[Run], each: &mut dyn FnMut(usize, &[u8])) -> Result<bool, String> {
            let mut row = Vec::new();
            for (i, r) in runs.iter().enumerate() {
                row.clear();
                for x in r.x0..r.x1 {
                    row.extend_from_slice(if x < self.0 / 2 { &[0, 0, 255, 0] } else { &[255, 0, 0, 0] });
                }
                each(i, &row);
            }
            Ok(true)
        }
    }

    fn sample(src: &mut Halves, region: Region) -> [u8; 3] {
        let mut runs = [Run::default(); ROWS];
        let (w, h) = src.size();
        let n = plan(&region, w, h, &mut runs);
        let mut sum: Sum = [0; 4];
        src.read(&runs[..n], &mut |_, px| accumulate(px, &mut sum)).unwrap();
        average(&sum).unwrap()
    }

    #[test]
    fn region_average() {
        let mut s = Halves(1920, 1080);
        assert_eq!(sample(&mut s, Region::from_rect(0.0, 0.0, 0.5, 1.0)), [255, 0, 0]);
        assert_eq!(sample(&mut s, Region::from_rect(0.5, 0.2, 0.5, 0.5)), [0, 0, 255]);
        let mixed = sample(&mut s, Region::FULL);
        assert!((120..=135).contains(&mixed[0]) && (120..=135).contains(&mixed[2]), "{mixed:?}");
    }

    #[test]
    fn few_pixels_are_read() {
        let mut runs = [Run::default(); ROWS];
        let n = plan(&Region::FULL, 3840, 2160, &mut runs);
        assert_eq!(n, ROWS);
        assert!(runs.windows(2).all(|w| w[0].y < w[1].y) && runs[0].y > 0 && runs[ROWS - 1].y < 2159);
        // A 3-row region: 3 rows.
        let thin = Region { left: 0.0, right: 0.0, top: 0.5, bottom: 0.5 - 3.0 / 1000.0 };
        assert_eq!(plan(&thin, 100, 1000, &mut runs), 3);
        let mut sum: Sum = [0; 4];
        accumulate(&[7u8; 3840 * 4], &mut sum);
        assert!(sum[3] as usize <= COLUMNS && sum[3] as usize >= COLUMNS / 2, "{sum:?}");
        assert_eq!(average(&[0; 4]), None);
    }

    #[test]
    fn preview_is_a_small_bmp() {
        let file = preview(&mut Halves(1920, 1080)).unwrap();
        assert_eq!(&file[..2], b"BM");
        let w = i32::from_le_bytes(file[18..22].try_into().unwrap());
        let h = i32::from_le_bytes(file[22..26].try_into().unwrap());
        assert_eq!((w, h), (192, 108));
        assert_eq!(file.len(), 54 + 192 * 3 * 108);
        // Bottom-left pixel (first stored): red, as BGR.
        assert_eq!(&file[54..57], &[0, 0, 255]);
        let mut cells = [0u8; 6];
        downscale_row(&[0, 0, 255, 0, 255, 0, 0, 0], &mut cells);
        assert_eq!(cells, [255, 0, 0, 0, 0, 255]);
        assert_eq!(bmp(1, 1, &[1, 2, 3]).len(), 58, "rows padded to 4 bytes");
    }
}
