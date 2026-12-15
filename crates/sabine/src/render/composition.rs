// ☢️ WARNING: RADIOACTIVE WINDOWS SLOP BELOW ☢️
//
// A window gets one DirectComposition target, and only for as long as its
// owner keeps it. Native media, the CPU backdrop/UI surfaces, and every
// browser DirectComposition swapchain live in this tree, so it is shared by
// window handle and outlives transient window state. Setting a swapchain or
// surface as a visual's content shows nothing until the device commits.

use std::sync::{Arc, Mutex, Weak};

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use sabine_platform::shell::Window;
use windows::Win32::{
    Foundation::{HANDLE, HMODULE, HWND, POINT},
    Graphics::{
        Direct3D::{
            D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_11_0,
            D3D_FEATURE_LEVEL_11_1,
        },
        Direct3D11::{
            D3D11_BOX, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice,
            ID3D11Device, ID3D11DeviceContext, ID3D11Resource, ID3D11Texture2D,
        },
        DirectComposition::{
            DCompositionCreateDevice2, IDCompositionDevice, IDCompositionRectangleClip,
            IDCompositionSurface, IDCompositionTarget, IDCompositionVisual,
        },
        Dxgi::{
            Common::{
                DXGI_ALPHA_MODE, DXGI_ALPHA_MODE_IGNORE, DXGI_ALPHA_MODE_PREMULTIPLIED,
                DXGI_FORMAT_B8G8R8A8_UNORM,
            },
            IDXGIDevice,
        },
    },
};
use windows::core::{IUnknown, Interface};

struct D3d11Upload {
    _device: ID3D11Device,
    context: ID3D11DeviceContext,
}

// SAFETY: Access to `ID3D11DeviceContext` is serialized by `Composition::d3d`.
unsafe impl Send for D3d11Upload {}

/// A window's 5-layer DirectComposition tree:
/// `media` → `backdrop` → `main` → `overlays` → `ui`.
pub(crate) struct Composition {
    window: isize,
    adapter_luid: String,
    uses_software_adapter: bool,
    device: IDCompositionDevice,
    _target: IDCompositionTarget,
    media: IDCompositionVisual,
    backdrop: IDCompositionVisual,
    main: IDCompositionVisual,
    main_clip: IDCompositionRectangleClip,
    overlays: IDCompositionVisual,
    ui: IDCompositionVisual,
    d3d: Mutex<D3d11Upload>,
}

// SAFETY: DirectComposition is free-threaded, and the D3D11 immediate context
// is serialized behind `Mutex<D3d11Upload>`.
unsafe impl Send for Composition {}
unsafe impl Sync for Composition {}

static WINDOWS: Mutex<Vec<Weak<Composition>>> = Mutex::new(Vec::new());

impl Composition {
    /// The window's composition tree, created when nothing holds it yet.
    pub(crate) fn for_window(window: &Window) -> Result<Arc<Self>, String> {
        let Ok(RawWindowHandle::Win32(handle)) =
            window.window_handle().map(|handle| handle.as_raw())
        else {
            return Err("the window has no Win32 handle".to_string());
        };
        let hwnd = handle.hwnd.get();
        let mut windows = WINDOWS.lock().unwrap_or_else(|error| error.into_inner());
        windows.retain(|tree| tree.strong_count() > 0);
        if let Some(tree) = windows
            .iter()
            .filter_map(Weak::upgrade)
            .find(|tree| tree.window == hwnd)
        {
            return Ok(tree);
        }
        let tree = Arc::new(unsafe { Self::create(hwnd) }.map_err(|error| error.to_string())?);
        windows.push(Arc::downgrade(&tree));
        Ok(tree)
    }

    unsafe fn create(window: isize) -> windows::core::Result<Self> {
        unsafe {
            let (d3d_device, d3d_context, uses_software_adapter) = create_d3d11_device()?;
            let dxgi_device: IDXGIDevice = d3d_device.cast()?;
            let adapter = dxgi_device.GetAdapter()?;
            let desc = adapter.GetDesc()?;
            let luid = desc.AdapterLuid;
            let adapter_luid = format!("{},{}", luid.HighPart, luid.LowPart);
            let rendering_device: IUnknown = dxgi_device.cast()?;

            let device: IDCompositionDevice = DCompositionCreateDevice2(&rendering_device)?;
            let target = device.CreateTargetForHwnd(HWND(window as _), false)?;
            let root = device.CreateVisual()?;
            let media = device.CreateVisual()?;
            let backdrop = device.CreateVisual()?;
            let main = device.CreateVisual()?;
            let main_clip = device.CreateRectangleClip()?;
            main.SetClip(&main_clip)?;
            let overlays = device.CreateVisual()?;
            let ui = device.CreateVisual()?;

            root.AddVisual(&media, false, None)?;
            root.AddVisual(&backdrop, true, &media)?;
            root.AddVisual(&main, true, &backdrop)?;
            root.AddVisual(&overlays, true, &main)?;
            root.AddVisual(&ui, true, &overlays)?;
            target.SetRoot(&root)?;
            device.Commit()?;

            Ok(Self {
                window,
                adapter_luid,
                uses_software_adapter,
                device,
                _target: target,
                media,
                backdrop,
                main,
                main_clip,
                overlays,
                ui,
                d3d: Mutex::new(D3d11Upload {
                    _device: d3d_device,
                    context: d3d_context,
                }),
            })
        }
    }

    pub(crate) fn adapter_luid(&self) -> &str {
        &self.adapter_luid
    }

    pub(crate) fn uses_software_adapter(&self) -> bool {
        self.uses_software_adapter
    }

    pub(crate) fn device(&self) -> &IDCompositionDevice {
        &self.device
    }

    /// The visual that holds media surfaces, beneath the backdrop and page.
    pub(crate) fn media(&self) -> &IDCompositionVisual {
        &self.media
    }

    /// The visual that holds the window backdrop, opaque underlays, media
    /// cutouts, and Sabine titlebar.
    pub(crate) fn backdrop(&self) -> &IDCompositionVisual {
        &self.backdrop
    }

    /// The visual that holds the main browser surface (direct swapchain or
    /// software bitmap).
    pub(crate) fn main_visual(&self) -> &IDCompositionVisual {
        &self.main
    }

    /// Container visual that holds per-overlay (guest / popup) visuals above
    /// `main` and beneath `ui`.
    pub(crate) fn overlays(&self) -> &IDCompositionVisual {
        &self.overlays
    }

    /// Topmost visual for native UI (loading splash, tooltips, sheets,
    /// permission prompts, context menus).
    pub(crate) fn ui(&self) -> &IDCompositionVisual {
        &self.ui
    }

    /// Imports a duplicated DirectComposition surface handle from the browser host.
    pub(crate) fn import_surface(&self, handle: HANDLE) -> windows::core::Result<IUnknown> {
        unsafe { self.device.CreateSurfaceFromHandle(handle) }
    }

    /// Updates the main visual's offset and clip rectangle in physical pixels.
    /// Caller must commit to apply.
    pub(crate) fn place_main(
        &self,
        offset_y: f32,
        width: u32,
        height: u32,
    ) -> windows::core::Result<()> {
        unsafe {
            self.main.SetOffsetX2(0.0)?;
            self.main.SetOffsetY2(offset_y)?;
            self.main_clip.SetLeft2(0.0)?;
            self.main_clip.SetTop2(0.0)?;
            self.main_clip.SetRight2(width as f32)?;
            self.main_clip.SetBottom2(height as f32)
        }
    }

    /// Uploads premultiplied BGRA8 `pixels` into an `IDCompositionSurface`.
    pub(crate) fn upload_surface(
        &self,
        surface: &IDCompositionSurface,
        width: u32,
        height: u32,
        pixels: &[u8],
    ) -> windows::core::Result<()> {
        let mut offset = POINT::default();
        let texture: ID3D11Texture2D = unsafe { surface.BeginDraw(None, &mut offset)? };
        let copy_result = (|| -> windows::core::Result<()> {
            let resource: ID3D11Resource = texture.cast()?;
            let left = u32::try_from(offset.x).unwrap_or(0);
            let top = u32::try_from(offset.y).unwrap_or(0);
            let dst_box = D3D11_BOX {
                left,
                top,
                front: 0,
                right: left.saturating_add(width),
                bottom: top.saturating_add(height),
                back: 1,
            };
            let d3d = self.d3d.lock().unwrap_or_else(|error| error.into_inner());
            unsafe {
                d3d.context.UpdateSubresource(
                    &resource,
                    0,
                    Some(&dst_box),
                    pixels.as_ptr().cast(),
                    width.saturating_mul(4),
                    0,
                );
            }
            Ok(())
        })();
        // DirectComposition requires releasing the BeginDraw texture before EndDraw.
        drop(texture);
        let end_result = unsafe { surface.EndDraw() };
        copy_result?;
        end_result
    }

    pub(crate) fn commit(&self) {
        if let Err(error) = unsafe { self.device.Commit() } {
            sabine_runtime::report_error(
                "render",
                format!("could not update the window's composition: {error}"),
            );
        }
    }
}

/// CPU-uploaded `IDCompositionSurface` bound to a single visual.
#[derive(Default)]
pub(crate) struct DcompBitmapSurface {
    surface: Option<IDCompositionSurface>,
    width: u32,
    height: u32,
    transparent: bool,
}

impl DcompBitmapSurface {
    pub(crate) fn upload(
        &mut self,
        composition: &Composition,
        visual: &IDCompositionVisual,
        width: u32,
        height: u32,
        transparent: bool,
        pixels: &[u8],
    ) -> windows::core::Result<()> {
        if width == 0 || height == 0 {
            self.clear(visual);
            return Ok(());
        }
        let expected = (width as usize)
            .saturating_mul(height as usize)
            .saturating_mul(4);
        if pixels.len() != expected {
            return Ok(());
        }
        let recreate = self.surface.is_none()
            || self.width != width
            || self.height != height
            || self.transparent != transparent;
        if recreate {
            let alpha: DXGI_ALPHA_MODE = if transparent {
                DXGI_ALPHA_MODE_PREMULTIPLIED
            } else {
                DXGI_ALPHA_MODE_IGNORE
            };
            let surface = unsafe {
                composition.device().CreateSurface(
                    width,
                    height,
                    DXGI_FORMAT_B8G8R8A8_UNORM,
                    alpha,
                )?
            };
            unsafe { visual.SetContent(&surface)? };
            self.surface = Some(surface);
            self.width = width;
            self.height = height;
            self.transparent = transparent;
        }
        if let Some(surface) = &self.surface {
            composition.upload_surface(surface, width, height, pixels)?;
        }
        Ok(())
    }

    /// Detaches any bound bitmap surface from `visual`. Returns whether a
    /// surface was previously attached.
    pub(crate) fn clear(&mut self, visual: &IDCompositionVisual) -> bool {
        if self.surface.take().is_some() {
            self.width = 0;
            self.height = 0;
            let _ = unsafe { visual.SetContent(None) };
            return true;
        }
        false
    }
}

unsafe fn create_d3d11_device() -> windows::core::Result<(ID3D11Device, ID3D11DeviceContext, bool)>
{
    let feature_levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
    for (driver, software) in [
        (D3D_DRIVER_TYPE_HARDWARE, false),
        (D3D_DRIVER_TYPE_WARP, true),
    ] {
        let mut device = None;
        let mut context = None;
        let result = unsafe {
            D3D11CreateDevice(
                None,
                driver,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&feature_levels),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
        };
        if result.is_ok()
            && let (Some(device), Some(context)) = (device, context)
        {
            return Ok((device, context, software));
        }
    }
    let mut device = None;
    let mut context = None;
    unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_WARP,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&feature_levels[1..]),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
    }
    Ok((device.unwrap(), context.unwrap(), true))
}
