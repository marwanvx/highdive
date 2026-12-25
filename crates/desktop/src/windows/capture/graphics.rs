//! Pictures of one monitor or window through Windows Graphics Capture. A still screen sends no second frame, so each picture
//! is asked for with a session of its own, whose first frame is the screen as it is now.
use super::Monitor;
use crate::capture::{Frame, hdr};
use ::windows::{
    Foundation::Metadata::ApiInformation,
    Graphics::{
        Capture::{
            Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureAccess,
            GraphicsCaptureAccessKind, GraphicsCaptureItem, GraphicsCaptureSession,
        },
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
    },
    Security::Authorization::AppCapabilityAccess::AppCapabilityAccessStatus,
    Win32::{
        Foundation::{HMODULE, HWND},
        Graphics::{
            Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP},
            Direct3D11::*,
            Dxgi::IDXGIDevice,
            Gdi::HMONITOR,
        },
        System::WinRT::{
            Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
            Graphics::Capture::IGraphicsCaptureItemInterop,
        },
    },
    core::{HSTRING, Interface, factory},
};
use std::{
    io,
    time::{Duration, Instant},
};

/// Far above a first frame's time, so that only a screen that sends none reaches it.
const PATIENCE: Duration = Duration::from_millis(500);

pub(super) struct Graphics {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    shared: IDirect3DDevice,
}

fn failed(what: &'static str) -> impl Fn(::windows::core::Error) -> io::Error {
    move |error| io::Error::other(format!("{what}: {}", error.message()))
}

/// Why pictures cannot be taken this way without drawing a yellow border round the screen. Asks the system what
/// it has and allows, never the version number. The session's own property is no answer: without the access it
/// reads back as set while the border stays.
pub(super) fn borderless() -> io::Result<()> {
    let asked = failed("Windows Graphics Capture");
    let session = HSTRING::from("Windows.Graphics.Capture.GraphicsCaptureSession");
    let property = HSTRING::from("IsBorderRequired");
    if !ApiInformation::IsPropertyPresent(&session, &property).map_err(&asked)? {
        return Err(io::Error::other(
            "this Windows cannot drop its yellow border",
        ));
    }
    let access = GraphicsCaptureAccess::RequestAccessAsync(GraphicsCaptureAccessKind::Borderless)
        .and_then(|asking| asking.join())
        .map_err(&asked)?;
    if access != AppCapabilityAccessStatus::Allowed {
        return Err(io::Error::other(
            "Windows does not allow capture without its yellow border",
        ));
    }
    Ok(())
}

impl Graphics {
    pub(super) fn new() -> io::Result<Self> {
        if !GraphicsCaptureSession::IsSupported().map_err(failed("Windows Graphics Capture"))? {
            return Err(io::Error::other(
                "Windows Graphics Capture is not supported here",
            ));
        }
        let mut device = None;
        let mut context = None;
        let mut made = Ok(());
        // Without a graphics card (a virtual machine), Windows' software renderer does.
        for driver in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
            // SAFETY: the pointers are to locals.
            made = unsafe {
                D3D11CreateDevice(
                    None,
                    driver,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    None,
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut context),
                )
            };
            if made.is_ok() {
                break;
            }
        }
        made.map_err(failed("no graphics device"))?;
        let (Some(device), Some(context)) = (device, context) else {
            return Err(io::Error::other("no graphics device"));
        };
        let dxgi: IDXGIDevice = device.cast().map_err(failed("no graphics device"))?;
        // SAFETY: a live device.
        let shared = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi) }
            .and_then(|made| made.cast())
            .map_err(failed("no graphics device"))?;
        Ok(Self {
            device,
            context,
            shared,
        })
    }

    /// `white` asks for linear half floats, as an HDR screen has, and says what counts as white in them.
    pub(super) fn grab(&self, monitor: &Monitor, white: Option<f32>) -> io::Result<Frame> {
        let no = failed("Windows did not take the picture");
        let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>().map_err(&no)?;
        // SAFETY: a monitor handle; one that is gone only makes the call fail.
        let item: GraphicsCaptureItem =
            unsafe { interop.CreateForMonitor(HMONITOR(monitor.handle as *mut _)) }.map_err(&no)?;
        let size = item.Size().map_err(&no)?;
        if (size.Width, size.Height) != (monitor.rect.width, monitor.rect.height) {
            return Err(io::Error::other("the screen changed while capturing"));
        }
        self.take(&item, white)
    }

    /// One window's own drawing, with nothing behind or above it, without sending it anything.
    pub(super) fn window(&self, window: HWND, white: Option<f32>) -> io::Result<Frame> {
        let no = failed("Windows did not take the picture");
        let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>().map_err(&no)?;
        // SAFETY: a window handle; one that is gone only makes the call fail.
        let item: GraphicsCaptureItem = unsafe { interop.CreateForWindow(window) }.map_err(&no)?;
        self.take(&item, white)
    }

    fn take(&self, item: &GraphicsCaptureItem, white: Option<f32>) -> io::Result<Frame> {
        let no = failed("Windows did not take the picture");
        let size = item.Size().map_err(&no)?;
        let format = match white {
            Some(_) => DirectXPixelFormat::R16G16B16A16Float,
            None => DirectXPixelFormat::B8G8R8A8UIntNormalized,
        };
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&self.shared, format, 1, size)
            .map_err(&no)?;
        let session = pool.CreateCaptureSession(item).map_err(&no)?;
        let frame = (|| {
            session.SetIsCursorCaptureEnabled(false).map_err(&no)?;
            // Refused or ignored where [`borderless`] says no, and then only a measurement comes here.
            let _ = session.SetIsBorderRequired(false);
            session.StartCapture().map_err(&no)?;
            let end = Instant::now() + PATIENCE;
            loop {
                // Fails while no frame has arrived.
                if let Ok(frame) = pool.TryGetNextFrame() {
                    return self.read(&frame, (size.Width, size.Height), white);
                }
                if Instant::now() >= end {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "the screen sent no picture in time",
                    ));
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        })();
        let _ = session.Close();
        let _ = pool.Close();
        frame
    }

    fn read(
        &self,
        frame: &Direct3D11CaptureFrame,
        (width, height): (i32, i32),
        white: Option<f32>,
    ) -> io::Result<Frame> {
        let no = failed("Windows did not hand over the picture");
        let time = frame.SystemRelativeTime().map_err(&no)?.Duration;
        let access: IDirect3DDxgiInterfaceAccess =
            frame.Surface().and_then(|s| s.cast()).map_err(&no)?;
        // SAFETY: the surface of a live frame is a texture.
        let texture: ID3D11Texture2D = unsafe { access.GetInterface() }.map_err(&no)?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: the pointer is to a local.
        unsafe { texture.GetDesc(&mut desc) };
        let (width, height) = (width as u32, height as u32);
        if (desc.Width, desc.Height) != (width, height) {
            return Err(io::Error::other("the screen changed while capturing"));
        }
        desc.Usage = D3D11_USAGE_STAGING;
        desc.BindFlags = 0;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        desc.MiscFlags = 0;
        let row = width as usize * 4;
        let mut pixels = vec![0; row * height as usize];
        // SAFETY: the copy has the texture's size and format. While mapped it holds `height` rows `RowPitch` apart,
        // each at least as long as the slice read from it.
        unsafe {
            let mut staging = None;
            self.device
                .CreateTexture2D(&desc, None, Some(&mut staging))
                .map_err(&no)?;
            let staging = staging.ok_or_else(|| io::Error::other("no texture"))?;
            self.context.CopyResource(&staging, &texture);
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut map))
                .map_err(&no)?;
            let table = white.map(hdr::srgb_table);
            let source = row * if table.is_some() { 2 } else { 1 };
            for (y, to) in pixels.chunks_exact_mut(row).enumerate() {
                let from = std::slice::from_raw_parts(
                    map.pData.cast::<u8>().add(y * map.RowPitch as usize),
                    source,
                );
                match &table {
                    Some(table) => hdr::row(table, from, to),
                    None => to.copy_from_slice(from),
                }
            }
            self.context.Unmap(&staging, 0);
        }
        Ok(Frame {
            width,
            height,
            pixels: pixels.into(),
            // In the performance counter's time, in units of 100 ns.
            timestamp: Duration::from_nanos(time.max(0) as u64 * 100),
        })
    }
}
