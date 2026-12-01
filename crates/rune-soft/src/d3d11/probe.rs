//! Que GPU hay en este equipo, sin abrir ventana ni instalar nada.
//!
//! El build de Windows 7 no puede enlazar DX12 ni Vulkan: esas DLL no existen ahi y el proceso
//! no arranca. `d3d11.dll` si esta desde Windows 7 RTM, asi que la unica pregunta que importa es
//! si hay un device de hardware que dibuje con D3D11 y con que feature level.

use windows::core::Interface;
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL, D3D_FEATURE_LEVEL_10_0, D3D_FEATURE_LEVEL_10_1,
    D3D_FEATURE_LEVEL_11_0,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::Dxgi::{IDXGIAdapter, IDXGIDevice};

/// Feature level de D3D11, del mas bajo al mas alto.
///
/// El pintor pide al menos `V10_0`: el uber shader no entra en `ps_4_0_level_9_3`, y una GPU de
/// 9_0 o 9_3 (GMA 950, GMA 3100) dibuja mejor en CPU que con un shader recortado.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum FeatureLevel {
    V10_0,
    V10_1,
    V11_0,
}

impl FeatureLevel {
    pub fn label(self) -> &'static str {
        match self {
            Self::V10_0 => "10.0",
            Self::V10_1 => "10.1",
            Self::V11_0 => "11.0",
        }
    }

    fn from_d3d(level: D3D_FEATURE_LEVEL) -> Option<Self> {
        match level {
            D3D_FEATURE_LEVEL_11_0 => Some(Self::V11_0),
            D3D_FEATURE_LEVEL_10_1 => Some(Self::V10_1),
            D3D_FEATURE_LEVEL_10_0 => Some(Self::V10_0),
            _ => None,
        }
    }
}

/// La GPU que se encontro.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpuInfo {
    pub name: String,
    pub level: FeatureLevel,
    pub vendor: u32,
    pub device: u32,
    /// Memoria dedicada en MB, 0 cuando es integrada y no declara ninguna.
    pub dedicated_mb: u32,
}

impl GpuInfo {
    /// "Intel(R) HD Graphics 4000, D3D11 10.1", para el log y la pantalla de ajustes.
    pub fn summary(&self) -> String {
        format!("{}, D3D11 {}", self.name, self.level.label())
    }

    /// Si la GPU es de las que conviene usar. Hoy el piso es 10.0, que es lo que exige el shader.
    pub fn is_usable(&self) -> bool {
        self.level >= FeatureLevel::V10_0
    }
}

/// Lo que la deteccion encontro.
#[derive(Clone, Debug)]
pub enum Detection {
    /// Hay una GPU con D3D11 de hardware.
    Hardware(GpuInfo),
    /// No hay GPU utilizable; el motivo va al log y a los ajustes.
    None(String),
}

/// Lo que el usuario eligio para dibujar: automatico, GPU o CPU.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BackendChoice {
    /// Usar la GPU cuando la deteccion la acepte, CPU cuando no.
    #[default]
    Auto,
    /// Usar la GPU; si falla al crear el device, caer a CPU y decirlo.
    Gpu,
    /// Ignorar la GPU aunque exista.
    Cpu,
}

/// Busca una GPU de hardware. Unos 30 ms en el primer arranque; sin ventana, sin dialogo.
///
/// Nunca devuelve un device de software: `rune-soft` rasteriza 2D mas rapido que WARP, asi que
/// WARP no cuenta como GPU.
pub fn detect() -> Detection {
    match create_device() {
        Ok(device) => match describe(&device.device, device.level) {
            Some(info) if info.is_usable() => Detection::Hardware(info),
            Some(info) => Detection::None(format!(
                "{} tiene D3D11 {}, y el piso es {}",
                info.name,
                info.level.label(),
                FeatureLevel::V10_0.label()
            )),
            None => Detection::None("la GPU no se dejo identificar".to_owned()),
        },
        Err(error) => Detection::None(error),
    }
}

/// Un device de D3D11 de hardware y su contexto inmediato.
pub struct HardwareDevice {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    pub level: FeatureLevel,
}

/// Pide un device de hardware. El llamador decide que hacer si falla.
pub fn create_device() -> Result<HardwareDevice, String> {
    let levels = [D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_10_0];
    let mut device = None;
    let mut context = None;
    let mut level = D3D_FEATURE_LEVEL_10_0;
    // SAFETY: `levels` outlives the call; the out pointers are `None` or a slot this scope owns,
    // and D3D11 writes only into them. `BGRA_SUPPORT` keeps the surface compatible with the
    // premultiplied BGRA the rasterizer and the GDI path already produce.
    let created = unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            Default::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&mut device),
            Some(&mut level),
            Some(&mut context),
        )
    };
    if let Err(error) = created {
        return Err(format!("D3D11CreateDevice: {error}"));
    }
    let (Some(device), Some(context)) = (device, context) else {
        return Err("D3D11CreateDevice no devolvio device".to_owned());
    };
    let Some(level) = FeatureLevel::from_d3d(level) else {
        return Err("D3D11 devolvio un feature level que no se usa".to_owned());
    };
    Ok(HardwareDevice { device, context, level })
}

/// Lo que la deteccion sabe de un device ya creado.
pub(crate) fn info_of(device: &ID3D11Device, level: FeatureLevel) -> GpuInfo {
    describe(device, level).unwrap_or_else(|| GpuInfo {
        name: "GPU sin nombre".to_owned(),
        level,
        vendor: 0,
        device: 0,
        dedicated_mb: 0,
    })
}

fn describe(device: &ID3D11Device, level: FeatureLevel) -> Option<GpuInfo> {
    let dxgi: IDXGIDevice = device.cast().ok()?;
    // SAFETY: `GetAdapter` returns an owned adapter that lives for this scope.
    let adapter: IDXGIAdapter = unsafe { dxgi.GetAdapter() }.ok()?;
    // SAFETY: `GetDesc` writes a fixed-size DXGI_ADAPTER_DESC and touches nothing else.
    let desc = unsafe { adapter.GetDesc() }.ok()?;
    let end = desc.Description.iter().position(|c| *c == 0).unwrap_or(desc.Description.len());
    let name = String::from_utf16_lossy(&desc.Description[..end]);
    let name = if name.trim().is_empty() { "GPU sin nombre".to_owned() } else { name };
    Some(GpuInfo {
        name,
        level,
        vendor: desc.VendorId,
        device: desc.DeviceId,
        dedicated_mb: (desc.DedicatedVideoMemory / (1024 * 1024)) as u32,
    })
}

#[cfg(test)]
mod tests {
    use super::{BackendChoice, FeatureLevel};

    #[test]
    fn los_feature_levels_se_ordenan_de_menor_a_mayor() {
        assert!(FeatureLevel::V10_0 < FeatureLevel::V10_1);
        assert!(FeatureLevel::V10_1 < FeatureLevel::V11_0);
    }

    #[test]
    fn automatico_es_la_eleccion_por_defecto() {
        assert_eq!(BackendChoice::default(), BackendChoice::Auto);
    }
}
