//! Screen pixels on Windows (F-LGT-09): DXGI Desktop Duplication of the
//! primary output. Each picture stays on the GPU; only the rows sampled
//! are copied, a batch at a time, into a small staging texture
//! ([`BATCH`] rows) that the CPU maps. Nothing is allocated per picture.
//!
//! HYPOTHESIS: the primary output only (G HUB's sampler reads the main
//! screen); a rotated screen is read as the duplication returns it.

use windows::core::Interface;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_BOX, D3D11_CPU_ACCESS_READ,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_SDK_VERSION,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    IDXGIDevice, IDXGIOutput1, IDXGIOutputDuplication, IDXGIResource, DXGI_ERROR_ACCESS_LOST,
    DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_DESC, DXGI_OUTDUPL_FRAME_INFO,
};

use super::{Run, ScreenSource};

/// Rows copied per mapping of the staging texture.
const BATCH: u32 = 32;

fn err(what: &str, e: windows::core::Error) -> String {
    format!("DXGI {what}: {e}")
}

pub(super) struct Duplication {
    ctx: ID3D11DeviceContext,
    output: IDXGIOutput1,
    device: ID3D11Device,
    dup: IDXGIOutputDuplication,
    staging: ID3D11Texture2D,
    width: u32,
    height: u32,
}

/// The duplication of `output` and its size.
fn duplicate(output: &IDXGIOutput1, device: &ID3D11Device) -> Result<(IDXGIOutputDuplication, u32, u32), String> {
    // SAFETY: COM calls on live interfaces.
    unsafe {
        let dup = output.DuplicateOutput(device).map_err(|e| err("duplicate output", e))?;
        let desc: DXGI_OUTDUPL_DESC = dup.GetDesc();
        Ok((dup, desc.ModeDesc.Width, desc.ModeDesc.Height))
    }
}

impl Duplication {
    pub(super) fn open() -> Result<Self, String> {
        // SAFETY: COM calls; every result is checked.
        unsafe {
            let mut device = None;
            let mut ctx = None;
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut ctx),
            )
            .map_err(|e| err("device", e))?;
            let device: ID3D11Device = device.ok_or("DXGI: no device")?;
            let ctx = ctx.ok_or("DXGI: no device context")?;
            let adapter = device.cast::<IDXGIDevice>().and_then(|d| d.GetAdapter()).map_err(|e| err("adapter", e))?;
            let output: IDXGIOutput1 =
                adapter.EnumOutputs(0).and_then(|o| o.cast()).map_err(|e| err("primary output", e))?;
            let (dup, width, height) = duplicate(&output, &device)?;
            let desc = D3D11_TEXTURE2D_DESC {
                Width: width.max(1),
                Height: BATCH,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_STAGING,
                BindFlags: 0,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                MiscFlags: 0,
            };
            let mut staging = None;
            device.CreateTexture2D(&desc, None, Some(&mut staging)).map_err(|e| err("staging texture", e))?;
            let staging = staging.ok_or("DXGI: no staging texture")?;
            Ok(Self { ctx, output, device, dup, staging, width, height })
        }
    }
}

impl ScreenSource for Duplication {
    fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    fn read(&mut self, runs: &[Run], each: &mut dyn FnMut(usize, &[u8])) -> Result<bool, String> {
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource: Option<IDXGIResource> = None;
        // SAFETY: COM calls on live interfaces; the mapped rows are read
        // within the texture's `RowPitch × BATCH` bytes.
        unsafe {
            match self.dup.AcquireNextFrame(0, &mut info, &mut resource) {
                Ok(()) => {}
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(false),
                Err(e) if e.code() == DXGI_ERROR_ACCESS_LOST => {
                    // Mode change, secure desktop…: duplicate again (the
                    // size may have changed; the staging texture keeps its
                    // width, wider rows are cut).
                    let (dup, w, h) = duplicate(&self.output, &self.device)?;
                    self.dup = dup;
                    self.width = w.min(self.width);
                    self.height = h;
                    return Ok(false);
                }
                Err(e) => return Err(err("next frame", e)),
            }
            let result = (|| {
                if info.LastPresentTime == 0 {
                    // Only the pointer moved.
                    return Ok(false);
                }
                let texture: ID3D11Texture2D =
                    resource.as_ref().ok_or("DXGI: no picture")?.cast().map_err(|e| err("picture", e))?;
                for (b, batch) in runs.chunks(BATCH as usize).enumerate() {
                    for (k, r) in batch.iter().enumerate() {
                        let x0 = r.x0.min(self.width.saturating_sub(1));
                        let src = D3D11_BOX {
                            left: x0,
                            top: r.y.min(self.height.saturating_sub(1)),
                            front: 0,
                            right: r.x1.clamp(x0 + 1, self.width),
                            bottom: r.y.min(self.height.saturating_sub(1)) + 1,
                            back: 1,
                        };
                        self.ctx.CopySubresourceRegion(&self.staging, 0, 0, k as u32, 0, &texture, 0, Some(&src));
                    }
                    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                    self.ctx.Map(&self.staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped)).map_err(|e| err("map", e))?;
                    for (k, r) in batch.iter().enumerate() {
                        let x0 = r.x0.min(self.width.saturating_sub(1));
                        let len = (r.x1.clamp(x0 + 1, self.width) - x0) as usize * 4;
                        let row = (mapped.pData as *const u8).add(k * mapped.RowPitch as usize);
                        each(b * BATCH as usize + k, std::slice::from_raw_parts(row, len));
                    }
                    self.ctx.Unmap(&self.staging, 0);
                }
                Ok(true)
            })();
            let _ = self.dup.ReleaseFrame();
            result
        }
    }
}
