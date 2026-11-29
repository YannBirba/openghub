//! Live webcam preview (F-CAM-10; G HUB shows `getUserMedia` video).
//!
//! A capture thread runs only while the camera panel is open: it reads
//! frames at a small native size (the smallest at least [`MIN_WIDTH`]
//! wide), keeps the latest one as a BGRA texture, about [`FPS`] per second.
//! Dropping the [`Preview`] stops the thread and frees the camera.
//!
//! * Windows: Media Foundation source reader, RGB32 output.
//! * Linux: V4L2 capture node (`/dev/videoN`), YUYV, memory-mapped buffers.
//!
//! F-CAM-11: frames are turned by quarter turns to follow the camera's
//! orientation ([`quarter_turns`]).

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui_kit::RenderImage;

/// Narrowest capture size picked.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))] // no macOS capture yet
pub const MIN_WIDTH: u32 = 480;
/// Frames kept per second.
pub const FPS: u64 = 15;

#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    seq: AtomicU64,
    /// Clockwise quarter turns applied to the frames.
    turns: AtomicU8,
    frame: Mutex<Option<Arc<RenderImage>>>,
    error: Mutex<Option<String>>,
}

/// A running preview of one camera.
pub struct Preview {
    pub device_id: String,
    shared: Arc<Shared>,
}

impl Preview {
    /// Starts capturing the camera whose system name contains `name`.
    pub fn start(device_id: &str, name: &str) -> Self {
        tracing::debug!(device_id, "webcam preview started");
        let shared = Arc::new(Shared::default());
        let (s, name) = (shared.clone(), name.to_lowercase());
        let started = std::thread::Builder::new().name("ogh-cam-preview".into()).spawn(move || {
            if let Err(e) = imp::capture(&name, &s) {
                tracing::info!("webcam preview: {e}");
                *s.error.lock().unwrap_or_else(|e| e.into_inner()) = Some(e);
            }
        });
        if let Err(e) = started {
            *shared.error.lock().unwrap_or_else(|e| e.into_inner()) = Some(e.to_string());
        }
        Self { device_id: device_id.to_owned(), shared }
    }

    /// Number of frames received, and the latest one.
    pub fn latest(&self) -> (u64, Option<Arc<RenderImage>>) {
        let frame = self.shared.frame.lock().unwrap_or_else(|e| e.into_inner()).clone();
        (self.shared.seq.load(Ordering::Acquire), frame)
    }

    /// F-CAM-11: turns the next frames clockwise by `turns` quarter turns.
    pub fn set_quarter_turns(&self, turns: u8) {
        self.shared.turns.store(turns % 4, Ordering::Relaxed);
    }

    /// Why there is no video, if the capture failed.
    pub fn error(&self) -> Option<String> {
        self.shared.error.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
    }
}

#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))] // no macOS capture yet
fn frame_period() -> Duration {
    Duration::from_millis(1000 / FPS)
}

/// A BGRA texture of `width` × `height` pixels (`bgra` top-down).
/// `spare` is the capture thread's rotation buffer, kept across frames.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))] // no macOS capture yet
fn publish(shared: &Shared, spare: &mut Vec<u8>, width: u32, height: u32, bgra: Vec<u8>) {
    let (width, height, bgra) = rotate(bgra, spare, width, height, shared.turns.load(Ordering::Relaxed));
    let Some(img) = image::RgbaImage::from_raw(width, height, bgra) else { return };
    let frame = Arc::new(RenderImage::new(vec![image::Frame::new(img)]));
    *shared.frame.lock().unwrap_or_else(|e| e.into_inner()) = Some(frame);
    shared.seq.fetch_add(1, Ordering::Release);
}

/// Clockwise quarter turns that show a camera upright, from its G HUB
/// orientation (`Webcam.Orientation.Mode`). HYPOTHESIS: the camera keeps
/// sending landscape frames when turned, and `LANDSCAPE_RIGHT` (its
/// preview status 0) is the upright position; the turn direction of the
/// two portrait positions is not observed.
pub fn quarter_turns(orientation: &str) -> u8 {
    match orientation {
        "PORTRAIT_UP" => 1,
        "LANDSCAPE_LEFT" => 2,
        "PORTRAIT_DOWN" => 3,
        _ => 0,
    }
}

/// `bgra` (`width` × `height`) turned clockwise by `turns` quarter turns,
/// with its new size. A half turn works in place; a quarter turn is drawn
/// into `spare` (resized only when the frame size changes), which then
/// keeps `bgra`'s buffer for the next frame. Without a quarter turn,
/// `spare` is freed.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))] // no macOS capture yet
fn rotate(mut bgra: Vec<u8>, spare: &mut Vec<u8>, width: u32, height: u32, turns: u8) -> (u32, u32, Vec<u8>) {
    let (w, h) = (width as usize, height as usize);
    let turns = turns % 4;
    if turns.is_multiple_of(2) && spare.capacity() != 0 {
        *spare = Vec::new();
    }
    if turns == 0 || bgra.len() != w * h * 4 {
        return (width, height, bgra);
    }
    if turns == 2 {
        bgra.as_chunks_mut::<4>().0.reverse();
        return (width, height, bgra);
    }
    spare.resize(bgra.len(), 0);
    let src = bgra.as_chunks::<4>().0;
    let dst = spare.as_chunks_mut::<4>().0;
    for (y, row) in src.chunks_exact(w).enumerate() {
        for (x, px) in row.iter().enumerate() {
            // The turned image is `h` wide.
            let (nx, ny) = if turns == 1 { (h - 1 - y, x) } else { (y, w - 1 - x) };
            dst[ny * h + nx] = *px;
        }
    }
    (height, width, std::mem::replace(spare, bgra))
}

/// YUYV (4:2:2) to BGRA, BT.601 limited range.
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
fn yuyv_to_bgra(src: &[u8], width: u32, height: u32) -> Vec<u8> {
    let px = (width * height) as usize;
    let mut out = Vec::with_capacity(px * 4);
    for pair in src.as_chunks::<4>().0.iter().take(px / 2) {
        let (y0, u, y1, v) = (i32::from(pair[0]), i32::from(pair[1]) - 128, i32::from(pair[2]), i32::from(pair[3]) - 128);
        for y in [y0, y1] {
            let c = 298 * (y - 16);
            let clamp = |x: i32| ((x + 128) >> 8).clamp(0, 255) as u8;
            out.extend_from_slice(&[clamp(c + 516 * u), clamp(c - 100 * u - 208 * v), clamp(c + 409 * v), 255]);
        }
    }
    out
}

#[cfg(windows)]
mod imp {
    use std::sync::atomic::Ordering;
    use std::time::Instant;

    use windows::core::{Interface, GUID, PWSTR};
    use windows::Win32::Media::MediaFoundation::{
        IMFActivate, IMFAttributes, IMFMediaSource, IMFSample, MFCreateAttributes, MFCreateMediaType,
        MFCreateSourceReaderFromMediaSource, MFEnumDeviceSources, MFMediaType_Video, MFShutdown, MFStartup,
        MFVideoFormat_RGB32, MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME, MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
        MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE,
        MF_MT_SUBTYPE, MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_VERSION,
    };
    use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_MULTITHREADED};

    use super::{frame_period, publish, Shared, MIN_WIDTH};

    const STREAM: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    /// `MFSTARTUP_LITE`: no sockets.
    const STARTUP_LITE: u32 = 1;

    fn err(e: windows::core::Error) -> String {
        e.message()
    }

    /// The video capture source whose friendly name contains `name`.
    unsafe fn source(name: &str) -> Result<IMFMediaSource, String> {
        unsafe {
            let mut attrs: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attrs, 1).map_err(err)?;
            let attrs = attrs.ok_or("no attributes")?;
            attrs.SetGUID(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID).map_err(err)?;
            let mut list: *mut Option<IMFActivate> = std::ptr::null_mut();
            let mut count = 0u32;
            MFEnumDeviceSources(&attrs, &mut list, &mut count).map_err(err)?;
            let devices = std::slice::from_raw_parts(list, count as usize);
            let mut found = None;
            for d in devices.iter().flatten() {
                let mut text = PWSTR::null();
                let mut len = 0u32;
                if d.GetAllocatedString(&MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME, &mut text, &mut len).is_ok() {
                    let friendly = text.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(text.0.cast()));
                    if found.is_none() && friendly.to_lowercase().contains(name) {
                        found = d.ActivateObject::<IMFMediaSource>().ok();
                    }
                }
            }
            CoTaskMemFree(Some(list.cast()));
            found.ok_or_else(|| format!("no camera named like '{name}'"))
        }
    }

    fn frame_size(t: &windows::Win32::Media::MediaFoundation::IMFMediaType) -> Option<(u32, u32)> {
        // SAFETY: attribute read on a live media type.
        let v = unsafe { t.GetUINT64(&MF_MT_FRAME_SIZE) }.ok()?;
        Some(((v >> 32) as u32, v as u32))
    }

    pub fn capture(name: &str, shared: &Shared) -> Result<(), String> {
        // SAFETY: COM / Media Foundation calls on interfaces owned by this
        // thread; buffers are locked while read and unlocked after.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, STARTUP_LITE).map_err(err)?;
            let r = run(name, shared);
            let _ = MFShutdown();
            r
        }
    }

    unsafe fn run(name: &str, shared: &Shared) -> Result<(), String> {
        unsafe {
            let src = source(name)?;
            let mut attrs: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attrs, 1).map_err(err)?;
            let attrs = attrs.ok_or("no attributes")?;
            attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1).map_err(err)?;
            let reader = MFCreateSourceReaderFromMediaSource(&src, &attrs).map_err(err)?;
            // Smallest native size at least MIN_WIDTH wide (less to convert).
            let mut best: Option<(u32, u32)> = None;
            for i in 0.. {
                let Ok(t) = reader.GetNativeMediaType(STREAM, i) else { break };
                if let Some((w, h)) = frame_size(&t) {
                    if w >= MIN_WIDTH && best.is_none_or(|(bw, _)| w < bw) {
                        best = Some((w, h));
                    }
                }
            }
            let out = MFCreateMediaType().map_err(err)?;
            out.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(err)?;
            out.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32).map_err(err)?;
            if let Some((w, h)) = best {
                out.SetUINT64(&MF_MT_FRAME_SIZE, (u64::from(w) << 32) | u64::from(h)).map_err(err)?;
            }
            reader.SetCurrentMediaType(STREAM, None, &out).map_err(err)?;
            let current = reader.GetCurrentMediaType(STREAM).map_err(err)?;
            let (w, h) = frame_size(&current).ok_or("no frame size")?;
            let stride = current.GetUINT32(&MF_MT_DEFAULT_STRIDE).map_or(w as i32 * 4, |s| s as i32);
            let row = w as usize * 4;
            let mut last = Instant::now() - frame_period();
            let mut spare = Vec::new();
            while !shared.stop.load(Ordering::Acquire) {
                let mut flags = 0u32;
                let mut sample: Option<IMFSample> = None;
                reader.ReadSample(STREAM, 0, None, Some(&mut flags), None, Some(&mut sample)).map_err(err)?;
                let Some(sample) = sample else { continue };
                if last.elapsed() < frame_period() {
                    continue;
                }
                last = Instant::now();
                let buf = sample.ConvertToContiguousBuffer().map_err(err)?;
                let mut data: *mut u8 = std::ptr::null_mut();
                let mut len = 0u32;
                buf.Lock(&mut data, None, Some(&mut len)).map_err(err)?;
                let bytes = std::slice::from_raw_parts(data, len as usize);
                let mut bgra = Vec::with_capacity(row * h as usize);
                for y in 0..h as usize {
                    // Negative stride: bottom-up rows.
                    let line = if stride < 0 { h as usize - 1 - y } else { y };
                    let at = line * stride.unsigned_abs() as usize;
                    if let Some(px) = bytes.get(at..at + row) {
                        bgra.extend_from_slice(px);
                    }
                }
                let _ = buf.Unlock();
                if bgra.len() == row * h as usize {
                    for a in bgra.iter_mut().skip(3).step_by(4) {
                        *a = 255;
                    }
                    publish(shared, &mut spare, w, h, bgra);
                }
            }
            let _ = src.Shutdown();
            let _: Option<GUID> = None;
            let _ = reader.cast::<windows::core::IUnknown>();
            Ok(())
        }
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use std::fs::{self, OpenOptions};
    use std::os::fd::AsRawFd;
    use std::sync::atomic::Ordering;
    use std::time::Instant;

    use super::{frame_period, publish, yuyv_to_bgra, Shared, MIN_WIDTH};

    const fn iowr(nr: u64, size: usize) -> u64 {
        (3 << 30) | ((size as u64) << 16) | ((b'V' as u64) << 8) | nr
    }
    const fn iow(nr: u64, size: usize) -> u64 {
        (1 << 30) | ((size as u64) << 16) | ((b'V' as u64) << 8) | nr
    }
    const BUF_TYPE_VIDEO_CAPTURE: u32 = 1;
    const MEMORY_MMAP: u32 = 1;
    const FIELD_NONE: u32 = 1;
    const fn fourcc(s: &[u8; 4]) -> u32 {
        u32::from_le_bytes(*s)
    }

    /// `struct v4l2_format` (capture `pix` member, padded to 200 bytes).
    #[repr(C)]
    struct Format {
        kind: u32,
        _pad: u32,
        width: u32,
        height: u32,
        pixelformat: u32,
        field: u32,
        bytesperline: u32,
        sizeimage: u32,
        colorspace: u32,
        priv_: u32,
        flags: u32,
        enc: u32,
        quantization: u32,
        xfer: u32,
        _rest: [u8; 152],
    }

    /// `struct v4l2_requestbuffers`.
    #[repr(C)]
    #[derive(Default)]
    struct RequestBuffers {
        count: u32,
        kind: u32,
        memory: u32,
        capabilities: u32,
        flags: u8,
        reserved: [u8; 3],
    }

    /// `struct v4l2_buffer` (64-bit layout).
    #[repr(C)]
    #[derive(Default)]
    struct Buffer {
        index: u32,
        kind: u32,
        bytesused: u32,
        flags: u32,
        field: u32,
        _pad: u32,
        timestamp: [i64; 2],
        timecode: [u32; 4],
        sequence: u32,
        memory: u32,
        offset: u64,
        length: u32,
        reserved2: u32,
        request_fd: u32,
        _pad2: u32,
    }

    /// `struct v4l2_frmsizeenum` (discrete sizes).
    #[repr(C)]
    #[derive(Default)]
    struct FrameSize {
        index: u32,
        pixel_format: u32,
        kind: u32,
        width: u32,
        height: u32,
        _rest: [u32; 4],
        reserved: [u32; 2],
    }

    fn ioctl<T>(fd: i32, req: u64, arg: &mut T) -> Result<(), String> {
        // SAFETY: `arg` is the structure `req` expects.
        let r = unsafe { libc::ioctl(fd, req as libc::c_ulong, std::ptr::from_mut(arg)) };
        if r < 0 { Err(std::io::Error::last_os_error().to_string()) } else { Ok(()) }
    }

    /// Capture node (`index` 0) whose name contains `name`.
    fn node(name: &str) -> Option<String> {
        let mut nodes: Vec<_> = fs::read_dir("/sys/class/video4linux").ok()?.flatten().collect();
        nodes.sort_by_key(|e| e.file_name());
        nodes.into_iter().find_map(|e| {
            let p = e.path();
            let label = fs::read_to_string(p.join("name")).ok()?.to_lowercase();
            let index = fs::read_to_string(p.join("index")).ok()?;
            (index.trim() == "0" && label.contains(name)).then(|| format!("/dev/{}", e.file_name().to_string_lossy()))
        })
    }

    pub fn capture(name: &str, shared: &Shared) -> Result<(), String> {
        let path = node(name).ok_or_else(|| format!("no camera named like '{name}'"))?;
        let f = OpenOptions::new().read(true).write(true).open(&path).map_err(|e| format!("{path}: {e}"))?;
        let fd = f.as_raw_fd();
        let yuyv = fourcc(b"YUYV");
        // Smallest discrete YUYV size at least MIN_WIDTH wide.
        let mut best: Option<(u32, u32)> = None;
        for i in 0..64 {
            let mut fs = FrameSize { index: i, pixel_format: yuyv, ..Default::default() };
            if ioctl(fd, iowr(74, std::mem::size_of::<FrameSize>()), &mut fs).is_err() {
                break;
            }
            if fs.kind == 1 && fs.width >= MIN_WIDTH && best.is_none_or(|(w, _)| fs.width < w) {
                best = Some((fs.width, fs.height));
            }
        }
        let (w, h) = best.unwrap_or((640, 480));
        // SAFETY: zero is a valid bit pattern for v4l2_format.
        let mut fmt: Format = unsafe { std::mem::zeroed() };
        fmt.kind = BUF_TYPE_VIDEO_CAPTURE;
        fmt.width = w;
        fmt.height = h;
        fmt.pixelformat = yuyv;
        fmt.field = FIELD_NONE;
        ioctl(fd, iowr(5, std::mem::size_of::<Format>()), &mut fmt)?;
        if fmt.pixelformat != yuyv {
            return Err("camera has no YUYV format".into());
        }
        let (w, h) = (fmt.width, fmt.height);
        let mut req = RequestBuffers { count: 2, kind: BUF_TYPE_VIDEO_CAPTURE, memory: MEMORY_MMAP, ..Default::default() };
        ioctl(fd, iowr(8, std::mem::size_of::<RequestBuffers>()), &mut req)?;
        let mut maps = Vec::new();
        for i in 0..req.count {
            let mut b = Buffer { index: i, kind: BUF_TYPE_VIDEO_CAPTURE, memory: MEMORY_MMAP, ..Default::default() };
            ioctl(fd, iowr(9, std::mem::size_of::<Buffer>()), &mut b)?;
            // SAFETY: maps the driver buffer described by VIDIOC_QUERYBUF.
            let p = unsafe {
                libc::mmap(std::ptr::null_mut(), b.length as usize, libc::PROT_READ, libc::MAP_SHARED, fd, b.offset as libc::off_t)
            };
            if p == libc::MAP_FAILED {
                return Err("mmap failed".into());
            }
            maps.push((p, b.length as usize));
            ioctl(fd, iowr(15, std::mem::size_of::<Buffer>()), &mut b)?;
        }
        let mut kind = BUF_TYPE_VIDEO_CAPTURE as i32;
        ioctl(fd, iow(18, std::mem::size_of::<i32>()), &mut kind)?;
        let mut last = Instant::now() - frame_period();
        let mut spare = Vec::new();
        let mut result = Ok(());
        while !shared.stop.load(Ordering::Acquire) {
            let mut b = Buffer { kind: BUF_TYPE_VIDEO_CAPTURE, memory: MEMORY_MMAP, ..Default::default() };
            if let Err(e) = ioctl(fd, iowr(17, std::mem::size_of::<Buffer>()), &mut b) {
                result = Err(e);
                break;
            }
            if last.elapsed() >= frame_period() {
                last = Instant::now();
                if let Some(&(p, len)) = maps.get(b.index as usize) {
                    // SAFETY: the dequeued buffer stays mapped until munmap.
                    let src = unsafe { std::slice::from_raw_parts(p.cast::<u8>(), len.min(b.bytesused as usize)) };
                    publish(shared, &mut spare, w, h, yuyv_to_bgra(src, w, h));
                }
            }
            if let Err(e) = ioctl(fd, iowr(15, std::mem::size_of::<Buffer>()), &mut b) {
                result = Err(e);
                break;
            }
        }
        let _ = ioctl(fd, iow(19, std::mem::size_of::<i32>()), &mut kind);
        for (p, len) in maps {
            // SAFETY: unmaps what was mapped above.
            unsafe { libc::munmap(p, len) };
        }
        result
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod imp {
    pub fn capture(_name: &str, _shared: &super::Shared) -> Result<(), String> {
        Err("no webcam preview on this system".into())
    }
}

#[cfg(test)]
mod tests {
    use super::{quarter_turns, rotate, yuyv_to_bgra};

    /// A 3 × 2 image, pixels numbered row by row, turned each way.
    #[test]
    fn frames_turn() {
        let img: Vec<u8> = (1..=6u8).flat_map(|p| [p, 0, 0, 255]).collect();
        let ids = |v: &[u8]| v.chunks(4).map(|p| p[0]).collect::<Vec<_>>();
        let mut spare = Vec::new();
        let (w, h, v) = rotate(img.clone(), &mut spare, 3, 2, 1);
        assert_eq!((w, h, ids(&v)), (2, 3, vec![4, 1, 5, 2, 6, 3]));
        let (w, h, v) = rotate(img.clone(), &mut spare, 3, 2, 2);
        assert_eq!((w, h, ids(&v)), (3, 2, vec![6, 5, 4, 3, 2, 1]));
        let (w, h, v) = rotate(img.clone(), &mut spare, 3, 2, 3);
        assert_eq!((w, h, ids(&v)), (2, 3, vec![3, 6, 2, 5, 1, 4]));
        let (_, _, v) = rotate(img.clone(), &mut spare, 3, 2, 4);
        assert_eq!(v, img);
        let (w, _, _) = rotate(vec![0; 5], &mut spare, 3, 2, 1);
        assert_eq!(w, 3, "a short buffer is left as is");
    }

    /// Portrait frames reuse one rotation buffer: each frame's buffer
    /// becomes the next frame's target, nothing is allocated.
    #[test]
    fn quarter_turns_reuse_the_buffer() {
        let img: Vec<u8> = (1..=6u8).flat_map(|p| [p, 0, 0, 255]).collect();
        let mut spare = Vec::new();
        let first = img.clone();
        let first_ptr = first.as_ptr();
        let (_, _, out) = rotate(first, &mut spare, 3, 2, 1);
        assert_eq!(spare.as_ptr(), first_ptr, "the frame's buffer is kept");
        drop(out);
        let (_, _, again) = rotate(img.clone(), &mut spare, 3, 2, 1);
        assert_eq!(again.as_ptr(), first_ptr, "drawn into the kept buffer");
        let _ = rotate(img, &mut spare, 3, 2, 0);
        assert_eq!(spare.capacity(), 0, "upright: freed");
    }

    #[test]
    fn orientation_turns() {
        let turns: Vec<_> = ["LANDSCAPE_RIGHT", "PORTRAIT_UP", "LANDSCAPE_LEFT", "PORTRAIT_DOWN", "INVALID_ORIENTATION"]
            .into_iter()
            .map(quarter_turns)
            .collect();
        assert_eq!(turns, [0, 1, 2, 3, 0]);
    }

    #[test]
    fn yuyv_colours() {
        // Black, white (Y 16 / 235, neutral chroma).
        let px = yuyv_to_bgra(&[16, 128, 235, 128], 2, 1);
        assert_eq!(&px[..4], &[0, 0, 0, 255]);
        assert_eq!(&px[4..], &[255, 255, 255, 255]);
        // Pure red in BT.601 limited range: Y 81, U 90, V 240.
        let red = yuyv_to_bgra(&[81, 90, 81, 240], 2, 1);
        assert!(red[2] > 240 && red[1] < 15 && red[0] < 15, "{red:?}");
    }
}
