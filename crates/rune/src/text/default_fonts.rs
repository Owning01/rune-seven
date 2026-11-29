//! The fonts text falls back to when the app registers none. Native builds bundle Inter unless
//! the `embedded-fonts` feature is off on Windows, where a lean build uses Segoe UI/Tahoma
//! instead and saves more than 1 MB. On web, `embedded-fonts` bundles Inter and IBM Plex Mono.

#[cfg(all(not(target_arch = "wasm32"), any(not(target_os = "windows"), feature = "embedded-fonts")))]
pub(super) const DEFAULT_FONTS: &[&[u8]] = &[
    include_bytes!("../../assets/Inter-Regular.ttf"),
    include_bytes!("../../assets/Inter-Medium.ttf"),
    include_bytes!("../../assets/Inter-SemiBold.ttf"),
];
// A lean Windows build has no bundled faces; the OS's own fonts cover Latin text.
#[cfg(all(target_os = "windows", not(feature = "embedded-fonts")))]
pub(super) const DEFAULT_FONTS: &[&[u8]] = &[];
#[cfg(all(target_arch = "wasm32", any(test, feature = "embedded-fonts")))]
pub(super) const DEFAULT_FONTS: &[&[u8]] = &[
    include_bytes!("../../assets/Inter-Regular.ttf"),
    include_bytes!("../../assets/Inter-Medium.ttf"),
    include_bytes!("../../assets/Inter-SemiBold.ttf"),
    include_bytes!("../../assets/IBMPlexMono-Regular.ttf"),
];
#[cfg(all(target_arch = "wasm32", not(any(test, feature = "embedded-fonts"))))]
pub(super) const DEFAULT_FONTS: &[&[u8]] = &[];
