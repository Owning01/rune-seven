//! Pintor D3D11 para Windows 7: la misma app, dibujada por la GPU cuando hay una.
//!
//! El piso de compatibilidad manda. Un exe de Windows 7 no puede enlazar `d3d12.dll` ni
//! `vulkan-1.dll`: no existen ahi y el proceso no arranca. `d3d11.dll` si esta desde Windows 7
//! RTM, y D3D11 cubre el parque real del piso (Intel HD integrada, NVIDIA 8xxx en adelante, AMD
//! HD 2xxx en adelante). Por eso el backend acelerado de este crate es D3D11 y no wgpu.
//!
//! El pintor consume el mismo stream de instancias de 128 bytes que `SoftRenderer`, el mismo
//! atlas de glifos y las mismas paginas de imagenes: el motor no cambia de forma cuando la GPU
//! dibuja. La app elige con `BackendChoice`, o con `RUNE_GPU_BACKEND`.

#[cfg(target_os = "windows")]
mod probe;
#[cfg(target_os = "windows")]
mod surface;

#[cfg(target_os = "windows")]
pub use surface::D3d11Surface;

#[cfg(target_os = "windows")]
pub use probe::{
    BackendChoice, Detection, FeatureLevel, GpuInfo, HardwareDevice, create_device, detect,
};

/// Con que se dibuja finalmente.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Painter {
    /// Hay una GPU utilizable y dibuja ella.
    Gpu(GpuInfo),
    /// Dibuja el rasterizador de CPU, con el motivo.
    Cpu(String),
}

impl Painter {
    pub fn is_gpu(&self) -> bool {
        matches!(self, Self::Gpu(_))
    }

    /// "GPU: Intel(R) HD Graphics 4000, D3D11 10.1" o "CPU: no hay GPU con D3D11 10.0".
    pub fn summary(&self) -> String {
        match self {
            Self::Gpu(info) => format!("GPU: {}", info.summary()),
            Self::Cpu(reason) => format!("CPU: {reason}"),
        }
    }
}

/// Resuelve que dibuja esta ejecucion.
///
/// `choice` (lo que eligio la app o el usuario en los ajustes) manda sobre la deteccion, y
/// `RUNE_GPU_BACKEND` manda sobre las dos: es lo que usa el agente para comparar las dos rutas
/// sin recompilar.
#[cfg(target_os = "windows")]
pub fn decide(choice: BackendChoice) -> Painter {
    let choice = env_choice().unwrap_or(choice);
    match choice {
        BackendChoice::Cpu => Painter::Cpu("el backend de CPU fue elegido".to_owned()),
        BackendChoice::Auto | BackendChoice::Gpu => match detect() {
            Detection::Hardware(info) => Painter::Gpu(info),
            Detection::None(reason) if choice == BackendChoice::Gpu => {
                Painter::Cpu(format!("se pidio la GPU y no se pudo: {reason}"))
            }
            Detection::None(reason) => Painter::Cpu(reason),
        },
    }
}

/// `RUNE_GPU_BACKEND`, con los mismos nombres que ya usa el motor.
#[cfg(target_os = "windows")]
#[allow(clippy::disallowed_methods)] // Reading the environment at startup is intentional here.
fn env_choice() -> Option<BackendChoice> {
    // Leer el entorno al arrancar es intencional: es la unica forma de forzar la ruta sin tocar
    // el codigo de la app.
    match std::env::var("RUNE_GPU_BACKEND").ok()?.trim().to_lowercase().as_str() {
        "" | "auto" => Some(BackendChoice::Auto),
        "gpu" | "wgpu" | "d3d11" | "hardware" => Some(BackendChoice::Gpu),
        "cpu" | "software" | "soft" => Some(BackendChoice::Cpu),
        _ => None,
    }
}
