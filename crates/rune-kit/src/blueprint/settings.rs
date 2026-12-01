//! Pantalla de ajustes: apariencia, datos, licencia y actualizacion.
//!
//! Todo lo que hay aca sale de lo que la app declaro en su [`super::SettingsScreen`]. Sin
//! `update` ni `license`, la pantalla solo ofrece el tema y la carpeta de datos.

use rune::{El, col, row, text};

use crate::{Kit, LicenseNotice, Switch, UpdateState};

use super::{AppState, SettingsScreen};

pub fn view(state: &AppState, settings: &SettingsScreen, k: &Kit) -> El {
    let mut body = col().key("bp-settings").w_full().h_full().gap(24.0).px(20.0).py(18.0).max_w(760.0);

    body = body.child(crate::layout::section(
        k,
        "Apariencia",
        col()
            .key("bp-setting-theme")
            .w_full()
            .child(
                row()
                    .key("bp-dark-row")
                    .w_full()
                    .gap(16.0)
                    .py(8.0)
                    .center_y()
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(text("Tema oscuro").font(k.ty.ui).color(k.c.text_base))
                            .child(
                                text("Se aplica en el acto y no cambia los datos.")
                                    .font(k.ty.small)
                                    .color(k.c.text_faint),
                            ),
                    )
                    .child(
                        Switch::new(state.dark)
                            .hide_label()
                            .on_toggle(|s: &mut AppState| s.dark = !s.dark)
                            .build(k)
                            .key("bp-dark"),
                    ),
            ),
    ));

    if let Some(dir) = state.store_dir() {
        body = body.child(crate::layout::section(
            k,
            "Datos",
            col()
                .key("bp-setting-data")
                .w_full()
                .gap(6.0)
                .child(
                    text(dir.display().to_string())
                        .font(k.ty.mono)
                        .color(k.c.text_muted)
                        .wrap(),
                )
                .child(
                    text("Una tabla por entidad, en CSV. Al guardar queda el respaldo .bak de la versión anterior.")
                        .font(k.ty.small)
                        .color(k.c.text_faint)
                        .wrap(),
                ),
        ));
    }

    if let Some(url) = settings.update {
        body = body.child(crate::layout::section(k, "Actualización", update_body(state, url, k)));
    }

    if let Some(secret) = settings.license {
        let status = crate::status(state.blueprint.store_key(), secret, now_secs());
        body = body.child(crate::layout::section(
            k,
            "Licencia",
            col()
                .key("bp-setting-license")
                .w_full()
                .gap(10.0)
                .child(LicenseNotice::new(&status).compact(state.license_ok(&status)).build(k))
                .child(
                    text(format!("Equipo: {}", crate::machine_id()))
                        .font(k.ty.small)
                        .color(k.c.text_faint)
                        .wrap(),
                ),
        ));
    }

    body
}

fn update_body(state: &AppState, _url: &str, k: &Kit) -> El {
    let stage = state.update_stage.clone();
    let mut lines = col().key("bp-update").w_full().gap(10.0);

    let (message, can_check, can_install) = match stage {
        None => ("Tampoco se buscó todavía.".to_owned(), true, false),
        Some(UpdateState::Idle) => ("Tampoco se buscó todavía.".to_owned(), true, false),
        Some(UpdateState::Checking) => ("Consultando la versión publicada…".to_owned(), false, false),
        Some(UpdateState::UpToDate) => ("Esta es la última versión.".to_owned(), true, false),
        Some(UpdateState::Downloading { version, percent, .. }) => (
            format!(
                "Bajando la versión {version}: {}%",
                percent.map(|p| p.to_string()).unwrap_or_else(|| "?".to_owned())
            ),
            false,
            false,
        ),
        Some(UpdateState::Ready { version, .. }) => {
            (format!("La versión {version} está lista para instalar."), true, true)
        }
        Some(UpdateState::Available(manifest)) => {
            (format!("Hay una versión nueva: {}.", manifest.version), false, true)
        }
        Some(UpdateState::Installing) => ("Instalando; la app se reinicia sola.".to_owned(), false, false),
        Some(UpdateState::Failed(error)) => (format!("Falló la actualización: {error}"), true, false),
    };

    lines = lines.child(
        text(message)
            .key("bp-update-message")
            .font(k.ty.ui)
            .color(k.c.text_muted)
            .wrap(),
    );

    let mut actions = row().key("bp-update-actions").w_full().gap(8.0);
    if can_check {
        actions = actions.child(
            crate::Button::new("Buscar actualización")
                .on_press(|s: &mut AppState| s.check_update())
                .build(k)
                .key("bp-update-check"),
        );
    }
    if can_install {
        actions = actions.child(
            crate::Button::primary("Instalar y reiniciar")
                .on_press(|s: &mut AppState| s.install_update())
                .build(k)
                .key("bp-update-install"),
        );
    }
    lines.child(actions)
}

/// Segundos desde 1970; el reloj del sistema, sin dependencias.
/// Leer el reloj es el contrato de esta funcion; no hay un reloj inyectado en la API.
#[allow(clippy::disallowed_methods)]
pub fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
