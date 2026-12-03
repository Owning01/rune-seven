<div align="center">
  <img src="docs/readme/banner-es.svg" alt="Rune Seven" width="100%">
</div>

<p align="center">
  <b>Aplicaciones de escritorio nativas para Windows 7 SP1.</b><br>
  Un solo <code>.exe</code>. Sin GPU, sin webview, sin runtimes. Rasterizador por CPU presentado por GDI.
</p>

<p align="center">
  <img alt="Rust" src="https://img.shields.io/badge/Rust-nativo-d07030?style=flat-square">
  <img alt="Windows 7 SP1" src="https://img.shields.io/badge/Windows-7%20SP1-0b5cad?style=flat-square">
  <img alt="MIT" src="https://img.shields.io/badge/licencia-MIT-2f6fe4?style=flat-square">
  <img alt="exe" src="https://img.shields.io/badge/exe-12%2C6%20MB-15191f?style=flat-square">
</p>

<p align="center">
  <a href="README.md">English</a> · <b>Español</b>
</p>

<img src="docs/readme/pos.png" width="100%" alt="Punto de venta con doce mesas, pedido por mesa, cocina y caja">

<p align="center"><sub>Punto de venta generado con <code>-Preset restaurant</code>. Corre en Windows 7 SP1 sin tocar una línea.</sub></p>

## Tres comandos

```powershell
.\scripts\new-win7-app.ps1 -Name mi-app
.\scripts\dev-win7.ps1 -Package mi-app -Snap snap\mi-app.png
.\scripts\ship-win7.ps1 -Package mi-app -Zip
```

De la plantilla al `.zip` auditado. La primera compilación tarda minutos; después, **2 segundos** por cambio.

## Doce presets

CRM, punto de venta, facturación, stock, turnos, taller, agenda, panel, ajustes, CRUD y una app declarativa. Todos compilan y pasan sus tests tal como se generan.

<p align="center">
  <img src="docs/readme/crm.png" width="48%" alt="CRM con embudo de ventas, búsqueda y detalle del contacto">
  <img src="docs/readme/agenda.png" width="48%" alt="Agenda de contactos con los llamados del día">
</p>

<p align="center"><sub><code>crm</code> y <code>agenda</code>: sin escribir UI, la plantilla ya trae tabla, detalle, filtros y atajos.</sub></p>

## Moderno o clásico

El mismo código, dos kits: estética 2026 o fidelidad Windows 7.

<p align="center">
  <img src="docs/readme/dashboard.png" width="48%" alt="Panel con el kit moderno">
  <img src="docs/readme/clasico.png" width="48%" alt="El mismo panel con el kit clásico de Windows 7">
</p>

<p align="center"><sub><code>-Style modern</code> a la izquierda, <code>-Style win7</code> a la derecha.</sub></p>

## En números

<sub>Medido en Windows 7 SP1 x64, 96 DPI, backend CPU + GDI.</sub>

| exe | arranque | RAM en reposo | CPU en reposo |
| ---: | ---: | ---: | ---: |
| 12,6 MB | 44 ms | 12,6 MB | 0 % |

## Por qué corre en Windows 7

| Rune pide | Rune Seven |
| :--- | :--- |
| DX12 o Vulkan | Rasterizador CPU (`rune-soft`) y presentación GDI |
| `vcruntime140.dll` | CRT estático, cero redistribuible |
| Símbolos que Windows 7 no tiene | YY-Thunks para x64 y x86 |
| Manifiesto, icono y versión | Generados en Rust puro, sin `rc.exe` |

## Origen

Rune Seven parte de [Rune](https://github.com/anomalyco/rune), el framework de UI nativa en Rust de **Anomaly**, y lo recorta a un solo objetivo: **Windows 7 SP1** y equipos viejos. El motor de Rune es MIT y vive en `crates/rune`; lo propio de este repo está en `crates/rune-kit` (componentes y kits), `crates/rune-soft` (dibujo) y `crates/rune-win7-build` (compatibilidad).

## Documentación

**[Manual de componentes](https://owning01.github.io/rune-seven/manual/)** — firmas reales, tokens de los dos kits, presets y recetas. Es la fuente de verdad de la API.
