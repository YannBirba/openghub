//! Screen pixels on X11, for the agent's screen sampler (F-LGT-09).
//!
//! Rows of the root window are read with MIT-SHM `GetImage` into one
//! shared memory segment made at opening ([`BATCH`] screen rows): the
//! pixels never travel over the socket and nothing is allocated per
//! picture by this module (the X connection keeps a small reply buffer per
//! request). Only 32-bit little-endian visuals (the usual 24/32-bit depth)
//! are read.

use std::io;
use std::ptr;

use x11rb::connection::Connection;
use x11rb::cookie::Cookie;
use x11rb::protocol::shm::{ConnectionExt as _, GetImageReply};
use x11rb::protocol::xproto::{ImageFormat, ImageOrder, Window};
use x11rb::rust_connection::RustConnection;

/// Rows read per round trip.
pub const BATCH: usize = 32;

/// The root window of the default X screen.
pub struct X11Screen {
    conn: RustConnection,
    root: Window,
    width: u16,
    height: u16,
    seg: u32,
    addr: *mut u8,
}

fn err(e: impl std::fmt::Display) -> String {
    format!("X11: {e}")
}

impl X11Screen {
    /// Connects to `$DISPLAY` and attaches the shared memory segment.
    pub fn open() -> Result<Self, String> {
        let (conn, n) = x11rb::connect(None).map_err(err)?;
        let setup = conn.setup();
        let screen = setup.roots.get(n).ok_or_else(|| err("no screen"))?;
        let (root, width, height, depth) =
            (screen.root, screen.width_in_pixels, screen.height_in_pixels, screen.root_depth);
        let bpp = setup.pixmap_formats.iter().find(|f| f.depth == depth).map(|f| f.bits_per_pixel);
        if bpp != Some(32) || setup.image_byte_order != ImageOrder::LSB_FIRST || width == 0 || height == 0 {
            return Err(err(format!("unsupported screen format (depth {depth}, {bpp:?} bits per pixel)")));
        }
        conn.shm_query_version()
            .map_err(err)?
            .reply()
            .map_err(|e| err(format!("no MIT-SHM extension ({e})")))?;
        let size = BATCH * usize::from(width) * 4;
        // SAFETY: plain System V calls; the results are checked.
        let id = unsafe { libc::shmget(libc::IPC_PRIVATE, size, libc::IPC_CREAT | 0o600) };
        if id < 0 {
            return Err(err(io::Error::last_os_error()));
        }
        // SAFETY: `id` is a segment just made.
        let addr = unsafe { libc::shmat(id, ptr::null(), 0) };
        let attached = if addr as isize == -1 {
            Err(err(io::Error::last_os_error()))
        } else {
            conn.generate_id()
                .map_err(err)
                .and_then(|seg| {
                    conn.shm_attach(seg, id as u32, false).map_err(err)?.check().map_err(err)?;
                    Ok(seg)
                })
        };
        // The segment is freed once both sides have detached it.
        // SAFETY: `id` is ours.
        unsafe { libc::shmctl(id, libc::IPC_RMID, ptr::null_mut()) };
        match attached {
            Ok(seg) => Ok(Self { conn, root, width, height, seg, addr: addr.cast() }),
            Err(e) => {
                if addr as isize != -1 {
                    // SAFETY: mapped above.
                    unsafe { libc::shmdt(addr) };
                }
                Err(e)
            }
        }
    }

    /// Screen size, pixels.
    pub fn size(&self) -> (u32, u32) {
        (u32::from(self.width), u32::from(self.height))
    }

    /// Reads `count` runs: `run(i)` is `(row, first column, column after
    /// the last)`; `each(i, pixels)` gets them as BGRx, 4 bytes a pixel.
    pub fn read(
        &mut self,
        count: usize,
        run: impl Fn(usize) -> (u32, u32, u32),
        each: &mut dyn FnMut(usize, &[u8]),
    ) -> Result<(), String> {
        let (w, h) = (u32::from(self.width), u32::from(self.height));
        let row_bytes = usize::from(self.width) * 4;
        let clamp = |i: usize| {
            let (y, x0, x1) = run(i);
            let x0 = x0.min(w - 1);
            (y.min(h - 1), x0, x1.clamp(x0 + 1, w))
        };
        for start in (0..count).step_by(BATCH) {
            let end = (start + BATCH).min(count);
            {
                let mut cookies: [Option<Cookie<'_, RustConnection, GetImageReply>>; BATCH] =
                    std::array::from_fn(|_| None);
                for i in start..end {
                    let (y, x0, x1) = clamp(i);
                    let offset = ((i - start) * row_bytes) as u32;
                    cookies[i - start] = Some(
                        self.conn
                            .shm_get_image(
                                self.root,
                                x0 as i16,
                                y as i16,
                                (x1 - x0) as u16,
                                1,
                                !0,
                                ImageFormat::Z_PIXMAP.into(),
                                self.seg,
                                offset,
                            )
                            .map_err(err)?,
                    );
                }
                for c in cookies.iter_mut() {
                    if let Some(c) = c.take() {
                        c.reply().map_err(err)?;
                    }
                }
            }
            for i in start..end {
                let (_, x0, x1) = clamp(i);
                // SAFETY: the server wrote this row (replies received);
                // `(i - start) * row_bytes + (x1 - x0) * 4` is within the
                // `BATCH × width × 4` bytes mapped.
                let px = unsafe {
                    std::slice::from_raw_parts(self.addr.add((i - start) * row_bytes), (x1 - x0) as usize * 4)
                };
                each(i, px);
            }
        }
        Ok(())
    }
}

impl Drop for X11Screen {
    fn drop(&mut self) {
        let _ = self.conn.shm_detach(self.seg).map(|c| c.ignore_error());
        let _ = self.conn.flush();
        // SAFETY: mapped in `open`, not used after this.
        unsafe { libc::shmdt(self.addr.cast()) };
    }
}
