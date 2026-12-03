# rune-kit

Generic, themable components for Rune. Every component reads semantic tokens from a `Kit`; a theme supplies them. Nothing here is app-specific.

**[Manual](https://owning01.github.io/rune-seven/manual/)** — every component with its real signature, both kits and the recipes. It is the source of truth for the API.

Design notes and the crate split: [docs/kit.md](../../docs/kit.md).

## Use

```rust
use rune_kit::*;

let k = Kit::modern(cx.system_dark());
let mut layer = Vec::new();                       // overlays go above everything
let body = col()
    .child(Button::new("Save").variant(ButtonVariant::Primary).on_press(|s: &mut App| s.save()).build(&k))
    .child(Select::new("model", &MODELS)
        .current(Some(&s.model))
        .open(s.open == Some("model"))
        .on_toggle(|s: &mut App| s.toggle("model"))
        .on_close(|s: &mut App| s.open = None)
        .on_choose(|s: &mut App, v: &str, _: &mut Tx| s.model = v.into())
        .build(&k, &mut layer));

rune_kit::root(body, layer)                       // the view's root
```

Select, menus and popovers are controlled: `open`, `on_toggle` and `on_close` live in the app.

## What's inside

| Area | Modules |
| :--- | :--- |
| Controls | accordion, badge, breadcrumbs, button (`actions`), calendar, chart, checkbox, combobox, command_bar, dialog, empty_state, feedback, field, form, keybind, list, menu, pagination, popover, progress, radio, rolling_text, scroll_bar, segmented, select, shortcut_recorder, slider, stat_card, status_bar, switch, table, tabs, text_input, titlebar, toast, tree |
| Look | kit, kit::modern, kit::neutral, palette, palettes, typography, glyphs, css, high_contrast |
| Desktop app | app_logic, persistence, store, auth, license, license_app, update, single_instance, win7_app_shell |
| Content | markdown, mermaid, syntax, date, i18n, format, csv, crud, budget, notes, wizard, command_palette, settings_panel |
| Declarative | blueprint — entities, fields, screens; the engine builds the rest |
