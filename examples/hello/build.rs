fn main() {
    rune_win7_build::Win7Build::new()
        .app_name("rune-hello-win7")
        .subsystem_console()
        .dpi_aware(true)
        .apply();
}
