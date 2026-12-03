<div align="center">
  <img src="docs/readme/banner.svg" alt="Rune Seven" width="100%">
</div>

<p align="center">
  <b>Native desktop apps for Windows 7 SP1.</b><br>
  One <code>.exe</code>. No GPU, no webview, no runtimes. A CPU rasterizer presented through GDI.
</p>

<p align="center">
  <img alt="Rust" src="https://img.shields.io/badge/Rust-native-d07030?style=flat-square">
  <img alt="Windows 7 SP1" src="https://img.shields.io/badge/Windows-7%20SP1-0b5cad?style=flat-square">
  <img alt="MIT" src="https://img.shields.io/badge/license-MIT-2f6fe4?style=flat-square">
  <img alt="exe" src="https://img.shields.io/badge/exe-12.6%20MB-15191f?style=flat-square">
</p>

<p align="center">
  <b>English</b> · <a href="README.es.md">Español</a>
</p>

<img src="docs/readme/pos.png" width="100%" alt="Point of sale with twelve tables, per-table orders, kitchen and cash register">

<p align="center"><sub>Point of sale generated with <code>-Preset restaurant</code>. Runs on Windows 7 SP1 without touching a line.</sub></p>

## Three commands

```powershell
.\scripts\new-win7-app.ps1 -Name my-app
.\scripts\dev-win7.ps1 -Package my-app -Snap snap\my-app.png
.\scripts\ship-win7.ps1 -Package my-app -Zip
```

From template to audited `.zip`. The first build takes minutes; after that, **2 seconds** per change.

## Twelve presets

CRM, point of sale, invoicing, stock, appointments, repair shop, contacts, dashboard, settings, CRUD and a fully declarative app. All of them compile and pass their tests exactly as generated.

<p align="center">
  <img src="docs/readme/crm.png" width="48%" alt="CRM with a sales pipeline, search and contact detail">
  <img src="docs/readme/agenda.png" width="48%" alt="Contacts agenda with the day's calls">
</p>

<p align="center"><sub><code>crm</code> and <code>agenda</code>: no UI code, the template already ships tables, detail panels, filters and shortcuts.</sub></p>

## Modern or classic

Same code, two kits: a 2026 look or Windows 7 fidelity.

<p align="center">
  <img src="docs/readme/dashboard.png" width="48%" alt="Dashboard with the modern kit">
  <img src="docs/readme/clasico.png" width="48%" alt="The same dashboard with the classic Windows 7 kit">
</p>

<p align="center"><sub><code>-Style modern</code> on the left, <code>-Style win7</code> on the right.</sub></p>

## In numbers

<sub>Measured on Windows 7 SP1 x64, 96 DPI, CPU + GDI backend.</sub>

| exe | startup | idle RAM | idle CPU |
| ---: | ---: | ---: | ---: |
| 12.6 MB | 44 ms | 12.6 MB | 0 % |

## Why it runs on Windows 7

| Stock Rune needs | Rune Seven |
| :--- | :--- |
| DX12 or Vulkan | CPU rasterizer (`rune-soft`) and a GDI presenter |
| `vcruntime140.dll` | Static CRT, zero redistributables |
| Symbols Windows 7 lacks | YY-Thunks for x64 and x86 |
| Manifest, icon and version | Generated in pure Rust, no `rc.exe` |

## Origin

Rune Seven starts from [Rune](https://github.com/anomalyco/rune), **Anomaly**'s native UI framework for Rust, and narrows it to a single goal: **Windows 7 SP1** and old machines. Rune's engine is MIT and lives in `crates/rune`; this repo's own work is in `crates/rune-kit` (components and kits), `crates/rune-soft` (drawing) and `crates/rune-win7-build` (compatibility).

## Docs

**[Component manual](https://owning01.github.io/rune-seven/manual/)** — real signatures, tokens for both kits, presets and recipes. It is the source of truth for the API.
