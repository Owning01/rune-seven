//! La app entera, declarada. Sin lógica: entidades, campos y pantallas.
//!
//! Esto es lo único que se escribe a mano. El motor arma la barra lateral, la tabla con
//! búsqueda y orden, el alta/edición/baja con validación, la persistencia en `%APPDATA%`,
//! los indicadores y los ajustes.
//!
//! `new-win7-app.ps1 -Accent` reescribe la línea de `ACCENT` y `-Style` la de `style`.

use rune_kit::{Blueprint, BlueprintStyle, ChartSpec, Entity, EntityField, Metric, Screen, Win7Accent};

/// Acento del kit: `cobalt`, `emerald`, `amber`, `crimson`, `slate`, `violet` o `teal`.
const ACCENT: Win7Accent = Win7Accent::Cobalt;

pub fn app() -> Blueprint {
    Blueprint::new("Facturación", (1160.0, 740.0))
        .app_key("facturacion")
        .style(BlueprintStyle::Modern)
        .accent(ACCENT)
        .entity(
            Entity::new("clientes", "Clientes", "Cliente")
                .field(EntityField::text("nombre", "Nombre").required().width(0.34))
                .field(EntityField::text("cuit", "CUIT").hint("11 dígitos, sin guiones"))
                .field(EntityField::money("saldo", "Saldo"))
                .field(EntityField::date("alta", "Alta"))
                .order_by("nombre")
                .sample(&[
                    &["Panadería La Espiga", "30-71234567-9", "12.500,00", "2025-03-14"],
                    &["Ferretería Norte", "20-65432198-4", "0,00", "2025-06-02"],
                    &["Estudio Ríos", "27-11223344-5", "48.900,50", "2024-11-30"],
                ]),
        )
        .entity(
            Entity::new("facturas", "Facturas", "Factura")
                .field(EntityField::text("numero", "Número").required().unique())
                .field(EntityField::text("cliente", "Cliente").required().width(0.3))
                .field(EntityField::money("total", "Total"))
                .field(EntityField::date("fecha", "Fecha"))
                .field(EntityField::choice("estado", "Estado", &["Emitida", "Cobrada", "Anulada"]))
                .order_by("fecha")
                .feminine()
                .sample(&[
                    &["A-0001", "Panadería La Espiga", "125.000,00", "2026-01-08", "Cobrada"],
                    &["A-0002", "Ferretería Norte", "84.300,00", "2026-02-11", "Emitida"],
                    &["A-0003", "Estudio Ríos", "212.750,00", "2026-03-04", "Emitida"],
                ]),
        )
        .screen(Screen::list("facturas"))
        .screen(Screen::list("clientes"))
        .screen(
            Screen::dashboard("resumen", "Resumen")
                .metric("Facturado", Metric::sum("facturas", "total"))
                .metric("Facturas", Metric::count("facturas"))
                .metric("Clientes", Metric::count("clientes"))
                .metric("Saldo a cobrar", Metric::sum("clientes", "saldo"))
                .chart(ChartSpec::bars("facturas", "total", "fecha")),
        )
        .screen(Screen::settings("Ajustes"))
}
