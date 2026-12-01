//! La superficie de ventana de D3D11: device, swap chain y present.
//!
//! Windows 7 solo tiene el modelo de presentacion por blit (`DXGI_SWAP_EFFECT_DISCARD`): el flip
//! model llego con Windows 8. Por eso el swap chain pide `BufferCount` 1 y no usa
//! `IDXGIFactory2`, que tampoco existe en el piso.

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Device, ID3D11DeviceContext, ID3D11RenderTargetView, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_MODE_DESC, DXGI_MODE_SCALING_UNSPECIFIED,
    DXGI_MODE_SCANLINE_ORDER_UNSPECIFIED, DXGI_RATIONAL, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_PRESENT, DXGI_SWAP_CHAIN_DESC, DXGI_SWAP_CHAIN_FLAG, DXGI_SWAP_EFFECT_DISCARD,
    DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice, IDXGIFactory, IDXGISwapChain,
};
use windows::core::Interface;

use super::probe::{create_device, info_of, GpuInfo, HardwareDevice};

/// Una ventana presentada por D3D11.
pub struct D3d11Surface {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    swap_chain: IDXGISwapChain,
    target: Option<ID3D11RenderTargetView>,
    width: u32,
    height: u32,
    /// Lo que la deteccion dijo de esta GPU, para el log y los ajustes.
    pub info: GpuInfo,
}

impl D3d11Surface {
    /// Crea el device y el swap chain para `hwnd`. No dibuja: el primer frame lo hace `clear`.
    pub fn new(hwnd: isize, width: u32, height: u32) -> Result<Self, String> {
        if width == 0 || height == 0 {
            return Err("ventana sin tamano".to_owned());
        }
        let HardwareDevice { device, context, level } = create_device()?;
        let info = info_of(&device, level);
        let dxgi: IDXGIDevice = device.cast().map_err(|e| format!("IDXGIDevice: {e}"))?;
        // SAFETY: `GetAdapter` returns an owned adapter that lives for this scope.
        let adapter = unsafe { dxgi.GetAdapter() }.map_err(|e| format!("GetAdapter: {e}"))?;
        // SAFETY: the adapter's parent is the DXGI factory that made it; the call takes its own
        // reference.
        let factory: IDXGIFactory = unsafe { adapter.GetParent() }.map_err(|e| format!("IDXGIFactory: {e}"))?;
        let desc = DXGI_SWAP_CHAIN_DESC {
            BufferDesc: DXGI_MODE_DESC {
                Width: width,
                Height: height,
                RefreshRate: DXGI_RATIONAL { Numerator: 60, Denominator: 1 },
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                ScanlineOrdering: DXGI_MODE_SCANLINE_ORDER_UNSPECIFIED,
                Scaling: DXGI_MODE_SCALING_UNSPECIFIED,
            },
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 1,
            OutputWindow: HWND(hwnd as *mut core::ffi::c_void),
            Windowed: true.into(),
            SwapEffect: DXGI_SWAP_EFFECT_DISCARD,
            Flags: 0,
        };
        let mut swap_chain = None;
        // SAFETY: `desc` names a live window and describes a valid back buffer; DXGI fills the
        // out slot exactly once.
        unsafe { factory.CreateSwapChain(&device, &desc, &mut swap_chain) }
            .ok()
            .map_err(|e| format!("CreateSwapChain: {e}"))?;
        let swap_chain = swap_chain.ok_or("DXGI no devolvio swap chain")?;
        let mut surface = Self { device, context, swap_chain, target: None, width, height, info };
        surface.make_target()?;
        Ok(surface)
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Rehace el back buffer y su vista de render. Sin cambios de tamano no hace nada.
    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), String> {
        if (width, height) == (self.width, self.height) || width == 0 || height == 0 {
            return Ok(());
        }
        self.target = None;
        // SAFETY: releasing the back buffer before resizing is required; `0` keeps the format and
        // the buffer count the swap chain was made with.
        unsafe { self.swap_chain.ResizeBuffers(0, width, height, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SWAP_CHAIN_FLAG(0)) }
            .map_err(|e| format!("ResizeBuffers: {e}"))?;
        self.width = width;
        self.height = height;
        self.make_target()
    }

    fn make_target(&mut self) -> Result<(), String> {
        // SAFETY: buffer 0 is the back buffer this swap chain owns; the typed call asks DXGI for
        // that interface and takes one owned reference.
        let texture: ID3D11Texture2D =
            unsafe { self.swap_chain.GetBuffer(0) }.map_err(|e| format!("GetBuffer: {e}"))?;
        let mut target = None;
        // SAFETY: `texture` is the back buffer and `None` asks for the view that matches its
        // descriptor exactly.
        unsafe { self.device.CreateRenderTargetView(&texture, None, Some(&mut target)) }
            .map_err(|e| format!("CreateRenderTargetView: {e}"))?;
        self.target = target;
        Ok(())
    }

    /// Borra el frame entero a `rgba` (0..1) y lo presenta.
    ///
    /// `vsync` espera el refresco del monitor con `Present(1)`; sin el, `Present(0)` entrega tan
    /// pronto como el compositor lo permite.
    pub fn clear(&self, rgba: [f32; 4], vsync: bool) -> Result<(), String> {
        let Some(target) = &self.target else {
            return Err("la superficie no tiene back buffer".to_owned());
        };
        // SAFETY: the target view belongs to this device and the colour array is the 4-float RGBA
        // that ClearRenderTargetView reads. No view needs binding for a clear.
        unsafe { self.context.ClearRenderTargetView(target, &rgba) };
        let sync = if vsync { 1 } else { 0 };
        // SAFETY: presenting the only buffer of a discard swap chain.
        unsafe { self.swap_chain.Present(sync, DXGI_PRESENT(0)) }
            .ok()
            .map_err(|e| format!("Present: {e}"))?;
        Ok(())
    }

    /// Si el driver se reinicio y el device ya no sirve: el llamador cambia a CPU.
    pub fn device_lost(&self) -> bool {
        // SAFETY: asks the device for its removal reason, which D3D11 reports as an HRESULT.
        unsafe { self.device.GetDeviceRemovedReason() }.is_err()
    }
}

impl Drop for D3d11Surface {
    fn drop(&mut self) {
        // The view must go before the buffers it points at.
        self.target = None;
    }
}
