//! Punto de venta rápido para Windows 7 SP1 y equipos viejos.
//!
//! Una ventana borderless de 960×680 con barra de título nativa, catálogo determinista de 500
//! productos, ticket, descuento y cambio de perfil de renderizado en vivo. El layout de la
//! lista es O(1): cada frame construye 14 filas como máximo, con independencia del tamaño del
//! catálogo.
//!
//! Ergonomía de caja: todo lo que se repite tiene atajo, y cada acción deja una línea de
//! feedback en el ticket y en la barra de estado.
//!
//! - `F2` agrega el primero de la página · `F3` quita una unidad del último
//! - `F4` limpia el ticket · `F5` cobra · `F6` descuento · `F7` tema
//! - `Esc` limpia la búsqueda y el filtro de categoría · `Enter` cobra (botón por defecto)
//!
//! Verificación headless:
//! `win7-pos.exe --snap pos-filled.png --scene filled --scale 1` y `--scene retro`.

use rune::tok::motion;
use rune::{
    AppSpec, Color, Cx, El, Key, KeyEvent, PerfProfile, ScrollSpec, TextEdit, TextStyle, Tx,
    WindowOptions, col, el, row, text, text_input,
};
use rune_kit::{Keybind, Kit, StatCard, StatusBar, WindowTitlebar};

const WINDOW: (f32, f32) = (960.0, 680.0);
const ROWS: usize = 14;
const CATALOG_SIZE: usize = 500;

const TOTAL_VALUE: TextStyle = TextStyle::new(26.0, 650.0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Category {
    Bebidas,
    Almacen,
    Limpieza,
    Panaderia,
}

impl Category {
    fn label(self) -> &'static str {
        match self {
            Self::Bebidas => "Bebidas",
            Self::Almacen => "Almacén",
            Self::Limpieza => "Limpieza",
            Self::Panaderia => "Panadería",
        }
    }

    fn sku(self) -> &'static str {
        match self {
            Self::Bebidas => "BEB",
            Self::Almacen => "ALM",
            Self::Limpieza => "LIM",
            Self::Panaderia => "PAN",
        }
    }

    fn names(self) -> &'static [&'static str] {
        match self {
            Self::Bebidas => &[
                "Agua mineral", "Agua saborizada", "Café molido", "Cerveza rubia", "Cerveza IPA",
                "Gaseosa cola", "Gaseosa naranja", "Jugo de manzana", "Jugo de naranja",
                "Limonada", "Mate cocido", "Té negro", "Té verde", "Vino tinto", "Vino blanco",
                "Sprite zero", "Agua tónica", "Bebida energética", "Mandarina", "Pomelo",
            ],
            Self::Almacen => &[
                "Arroz integral", "Arroz largo", "Aceite de girasol", "Aceite de oliva",
                "Azúcar orgánica", "Azúcar blanca", "Fideos spaghetti", "Fideos penne",
                "Harina 000", "Harina 0000", "Lentejas", "Frijoles", "Garbanzos", "Sal fina",
                "Sal gruesa", "Tomate en lata", "Atún en lata", "Mayonesa", "Salsa de tomate",
                "Mermelada",
            ],
            Self::Limpieza => &[
                "Detergente líquido", "Detergente en polvo", "Lavandina", "Suavizante",
                "Jabón de tocador", "Jabón líquido", "Shampoo", "Acondicionador",
                "Pasta dentífrica", "Papel higiénico", "Papel de cocina", "Servilletas",
                "Bolsas de basura", "Esponja multiuso", "Estropajo", "Limpiador multiuso",
                "Limpiavidrios", "Desinfectante", "Guantes de goma", "Cepillo de baño",
            ],
            Self::Panaderia => &[
                "Pan de masa madre", "Pan integral", "Pan blanco", "Pan de centeno",
                "Medialunas", "Croissant", "Facturas", "Empanadas", "Pizza porción",
                "Faina", "Galletitas de agua", "Galletitas dulces", "Torta de chocolate",
                "Budín de limón", "Muffins", "Bagels", "Pan de hamburguesa", "Pan de hot dog",
                "Pretzels", "Pan de queso",
            ],
        }
    }
}

const VARIANTS: [&str; 5] = ["Clásico", "Familiar", "Económico", "Premium", "Natural"];

/// Catálogo determinista: mismo SKU, nombre y precio en cada ejecución y en cada equipo.
fn make_catalog() -> Vec<Product> {
    (0..CATALOG_SIZE)
        .map(|i| {
            let category = match i % 4 {
                0 => Category::Bebidas,
                1 => Category::Almacen,
                2 => Category::Limpieza,
                _ => Category::Panaderia,
            };
            let names = category.names();
            let base = names[(i / 4) % names.len()];
            let variant = VARIANTS[(i / (4 * names.len())) % VARIANTS.len()];
            Product {
                sku: format!("{}-{:03}", category.sku(), i + 1),
                name: format!("{base} {variant}"),
                category,
                price_cents: 890 + (i as u32 * 137) % 15_000,
            }
        })
        .collect()
}

struct Product {
    sku: String,
    name: String,
    category: Category,
    price_cents: u32,
}

struct TicketLine {
    index: u16,
    qty: u16,
}

struct State {
    catalog: Vec<Product>,
    filtered: Vec<u16>,
    search: TextEdit,
    last_query: String,
    category: Option<Category>,
    page: usize,
    cart: Vec<TicketLine>,
    discount: bool,
    profile: PerfProfile,
    animations: bool,
    shadows: bool,
    sales: u32,
    dark: bool,
    /// Lo último que hizo la cajera, para la línea de feedback del ticket.
    last_action: String,
}

impl Default for State {
    fn default() -> Self {
        let catalog = make_catalog();
        let filtered = (0..catalog.len() as u16).collect();
        State {
            catalog,
            filtered,
            search: TextEdit::new(""),
            last_query: String::new(),
            category: None,
            page: 0,
            cart: Vec::new(),
            discount: false,
            profile: PerfProfile::Balanced,
            animations: true,
            shadows: true,
            sales: 0,
            dark: false,
            last_action: String::new(),
        }
    }
}

impl State {
    /// Recalcula la ventana de resultados. Solo toca índices, nunca clona el catálogo.
    fn refresh(&mut self) {
        let query = self.search.text.to_lowercase();
        let query = query.trim();
        self.filtered.clear();
        for (i, product) in self.catalog.iter().enumerate() {
            if self.category.is_some_and(|category| category != product.category) {
                continue;
            }
            if !query.is_empty()
                && !product.name.to_lowercase().contains(query)
                && !product.sku.to_lowercase().contains(query)
            {
                continue;
            }
            self.filtered.push(i as u16);
        }
        let pages = self.filtered.len().div_ceil(ROWS).max(1);
        if self.page >= pages {
            self.page = pages - 1;
        }
    }

    fn set_category(&mut self, category: Option<Category>) {
        self.category = category;
        self.page = 0;
        self.refresh();
    }

    fn add(&mut self, index: u16) {
        if let Some(line) = self.cart.iter_mut().find(|line| line.index == index) {
            line.qty = line.qty.saturating_add(1);
        } else {
            self.cart.push(TicketLine { index, qty: 1 });
        }
        self.last_action = format!("+1 {}", self.catalog[index as usize].name);
    }

    /// Agrega el primer producto de la página visible: el gesto de caja más repetido.
    fn add_first_visible(&mut self) {
        let start = self.page * ROWS;
        match self.filtered.get(start).copied() {
            Some(index) => {
                let name = self.catalog[index as usize].name.clone();
                self.add(index);
                self.last_action = format!("Agregado: {name}");
            }
            None => self.last_action = "Sin resultados: ajuste la búsqueda".to_owned(),
        }
    }

    /// Quita una unidad del último ítem del ticket.
    fn remove_last(&mut self) {
        let Some(line) = self.cart.last() else {
            self.last_action = "El ticket está vacío".to_owned();
            return;
        };
        let index = line.index;
        let qty = line.qty;
        let name = self.catalog[index as usize].name.clone();
        self.change_qty(index, -1);
        self.last_action = if qty > 1 { format!("−1 {name}") } else { format!("Quitado: {name}") };
    }

    fn change_qty(&mut self, index: u16, delta: i32) {
        let Some(position) = self.cart.iter().position(|line| line.index == index) else {
            return;
        };
        let next = self.cart[position].qty as i32 + delta;
        if next <= 0 {
            self.cart.remove(position);
        } else {
            self.cart[position].qty = next as u16;
        }
    }

    fn item_count(&self) -> usize {
        self.cart.iter().map(|line| line.qty as usize).sum()
    }

    fn subtotal(&self) -> u32 {
        self.cart
            .iter()
            .map(|line| self.catalog[line.index as usize].price_cents * line.qty as u32)
            .sum()
    }

    fn total(&self) -> u32 {
        let subtotal = self.subtotal();
        if self.discount { subtotal * 9 / 10 } else { subtotal }
    }

    /// Limpia el ticket. Sin ítems no hay venta ni acción: la caja lo dice.
    fn clear(&mut self) {
        if self.cart.is_empty() {
            self.last_action = "El ticket ya está vacío".to_owned();
            return;
        }
        let count = self.item_count();
        self.cart.clear();
        self.last_action = format!("Ticket limpiado · {count} ítems");
    }

    fn checkout(&mut self) {
        if self.cart.is_empty() {
            self.last_action = "Nada que cobrar".to_owned();
            return;
        }
        let total = money(self.total());
        let count = self.item_count();
        self.sales += 1;
        self.cart.clear();
        self.last_action = format!("Cobrado {total} · {count} ítems");
    }

    /// Esc: vuelve al catálogo completo.
    fn clear_search(&mut self) {
        if self.search.text.is_empty() && self.category.is_none() {
            return;
        }
        self.search.text.clear();
        self.last_query.clear();
        self.set_category(None);
        self.last_action = "Búsqueda limpia".to_owned();
    }

    fn toggle_discount_flag(&mut self) {
        self.discount = !self.discount;
        self.last_action =
            if self.discount { "Descuento 10% activo" } else { "Descuento 10% anulado" }.to_owned();
    }

    fn page_count(&self) -> usize {
        self.filtered.len().div_ceil(ROWS).max(1)
    }
}

fn money(cents: u32) -> String {
    format!("${},{:02}", cents / 100, cents % 100)
}

fn profile_name(profile: PerfProfile) -> &'static str {
    match profile {
        PerfProfile::Full => "Full",
        PerfProfile::Balanced => "Balanced",
        PerfProfile::Retro => "Retro",
    }
}

/// Atajos de caja. `AppSpec::on_key` los recibe cuando ningún control enfocado tomó la
/// tecla: las letras siguen entrando al buscador y F2..F7 funcionan siempre.
fn shortcuts(state: &mut State, ev: &KeyEvent, _tx: &mut Tx) -> bool {
    match &ev.key {
        Key::Function(2) => state.add_first_visible(),
        Key::Function(3) => state.remove_last(),
        Key::Function(4) => state.clear(),
        Key::Function(5) => state.checkout(),
        Key::Function(6) => state.toggle_discount_flag(),
        Key::Function(7) => {
            state.dark = !state.dark;
            state.last_action = if state.dark { "Tema oscuro" } else { "Tema claro" }.to_owned();
        }
        Key::Escape => state.clear_search(),
        _ => return false,
    }
    true
}

/// Reacciona a la búsqueda sin reconstruir el catálogo ni recorrerlo en el view.
fn poll(state: &mut State, _time: f64, _tx: &mut Tx) -> bool {
    if state.search.text != state.last_query {
        state.last_query.clone_from(&state.search.text);
        state.refresh();
        true
    } else {
        false
    }
}

fn maybe_shadow(element: El, enabled: bool, k: &Kit) -> El {
    if enabled { k.elevate(element, &k.elevation.raised) } else { element }
}

fn kpi(label: &'static str, value: String, width: f32, k: &Kit) -> El {
    StatCard::new(label, value).build(k).w(width).h(92.0).key(label)
}

fn profile_button(
    current: PerfProfile,
    target: PerfProfile,
    label: &'static str,
    key: &'static str,
    k: &Kit,
    animated: bool,
) -> El {
    let active = current == target;
    let mut button = el().key(key).role("button").label(label).focusable(true)
        .checked(active)
        .w(62.0).h(26.0).radius(13.0).center()
        .fill(if active { k.c.bg_accent } else { k.c.layer_03 })
        .border(1.0, k.c.border_base)
        .focus_ring(2.0, 2.5, k.c.border_focus)
        .on_press(move |state: &mut State| state.profile = target);
    if animated {
        button = button.motion(motion::SNAPPY);
    }
    k.interactive(button.child(
        text(label).font(k.ty.small)
            .color(if active { k.c.text_inverse } else { k.c.text_muted }),
    ))
}

fn toggle(
    label: &'static str,
    key: &'static str,
    on: bool,
    k: &Kit,
    animated: bool,
    apply: fn(&mut State),
) -> El {
    let mut button = el().key(key).role("switch").label(label).focusable(true)
        .checked(on)
        .w(36.0).h(26.0).radius(6.0).center()
        .fill(if on { k.c.bg_accent } else { k.c.layer_03 })
        .border(1.0, k.c.border_base)
        .focus_ring(2.0, 2.5, k.c.border_focus)
        .on_press(move |state: &mut State| apply(state));
    if animated {
        button = button.motion(motion::SNAPPY);
    }
    k.interactive(button.child(
        text(label).font(k.ty.small)
            .color(if on { k.c.text_inverse } else { k.c.text_muted }),
    ))
}

fn toggle_animations(state: &mut State) {
    state.animations = !state.animations;
}

fn toggle_shadows(state: &mut State) {
    state.shadows = !state.shadows;
}

fn toggle_theme(state: &mut State) {
    state.dark = !state.dark;
}

fn top_bar(state: &State, k: &Kit, animated: bool) -> El {
    // Anchos fijos sumados a mano: con 960 pt la fila entra con margen y los
    // interruptores de calidad nunca se salen del borde derecho.
    row().key("topbar").h(96.0).px(16.0).gap(8.0).center_y()
        .fill(k.c.bg_base).border(1.0, k.c.border_muted)
        .child(
            col().w(126.0).gap(2.0)
                .child(text("Punto de Venta").font(k.ty.ui_medium).color(k.c.text_base))
                .child(text("Rune · CPU + GDI").font(k.ty.small).color(k.c.text_muted)),
        )
        .child(kpi("Catálogo", state.catalog.len().to_string(), 138.0, k))
        .child(kpi("Ítems en ticket", state.item_count().to_string(), 138.0, k))
        .child(kpi("Total", money(state.total()), 146.0, k))
        .child(el().grow(1.0))
        .child(
            row().key("quality").gap(4.0).center_y()
                .child(toggle("Anim", "toggle-anim", state.animations, k, animated, toggle_animations))
                .child(toggle("Somb", "toggle-shadow", state.shadows, k, animated, toggle_shadows)),
        )
}

/// Barra de título borderless con el selector de perfil y el control de tema.
fn titlebar(state: &State, k: &Kit, animated: bool) -> El {
    let profiles = row().key("title-profiles").gap(4.0).center_y()
        .child(profile_button(state.profile, PerfProfile::Full, "Full", "profile-full", k, animated))
        .child(profile_button(state.profile, PerfProfile::Balanced, "Balanced", "profile-balanced", k, animated))
        .child(profile_button(state.profile, PerfProfile::Retro, "Retro", "profile-retro", k, animated));

    let label = if state.dark { "Claro" } else { "Oscuro" };
    let theme = k.interactive(
        el().key("theme").role("button").label(label).focusable(true)
            .h(24.0).px(9.0).radius(k.radius.sm).center()
            .fill(k.c.bg_base).border(1.0, k.c.border_base)
            .focus_ring(2.0, 2.5, k.c.border_focus)
            .on_press(toggle_theme)
            .child(text(label).font(k.ty.small).color(k.c.text_muted)),
    );

    WindowTitlebar::new("Punto de Venta")
        .subtitle("Rasterizador software · Win32 GDI")
        .badge("Win7 SP1")
        .trailing(row().gap(6.0).center_y().child(profiles).child(theme))
        .build_for::<State>(k)
}

fn category_chip(
    category: Option<Category>,
    label: &'static str,
    key: &'static str,
    selected: bool,
    k: &Kit,
    animated: bool,
) -> El {
    let mut chip = el().key(key).role("button").label(label).focusable(true)
        .checked(selected)
        .h(28.0).px(10.0).radius(14.0).center()
        .fill(if selected { k.c.bg_accent } else { k.c.layer_03 })
        .border(1.0, k.c.border_base)
        .focus_ring(2.0, 2.5, k.c.border_focus)
        .on_press(move |state: &mut State| state.set_category(category));
    if animated {
        chip = chip.motion(motion::SNAPPY);
    }
    k.interactive(chip.child(
        text(label).font(k.ty.small)
            .color(if selected { k.c.text_inverse } else { k.c.text_muted }),
    ))
}

fn product_row(
    index: u16,
    product: &Product,
    k: &Kit,
    animated: bool,
) -> El {
    // Cobalto de alto contraste (WCAG AA) sobre blanco en el botón de alta.
    let mut add = el().key(format!("add-{index}")).role("button")
        .label(format!("Agregar {}", product.name)).focusable(true)
        .w(78.0).h(20.0).radius(4.0).center().fill(k.c.bg_accent)
        .on_press(move |state: &mut State| state.add(index));
    if animated {
        add = add.motion(motion::SNAPPY);
    }
    // Filas alternadas con una línea inferior de 1 px: nítidas a 96 DPI.
    row().key(format!("product-{index}")).h(22.0).px(8.0).gap(8.0).center_y()
        .radius(4.0)
        .fill(if index.is_multiple_of(2) { k.c.bg_base } else { k.c.layer_01 })
        .border_gradient(1.0, Color::TRANSPARENT, k.c.border_muted)
        .child(text(product.sku.clone()).font(k.ty.mono).w(62.0).color(k.c.text_muted))
        .child(text(product.name.clone()).font(k.ty.ui).grow(1.0).color(k.c.text_base))
        .child(text(product.category.label()).font(k.ty.small).w(74.0).color(k.c.text_muted))
        .child(text(money(product.price_cents)).font(k.ty.ui).w(64.0).color(k.c.text_base))
        .child(k.interactive(add).child(text("+ Agregar").font(k.ty.small).color(k.c.text_inverse)))
}

fn page_prev(state: &mut State) {
    state.page = state.page.saturating_sub(1);
}

fn page_next(state: &mut State) {
    let last = state.page_count() - 1;
    state.page = (state.page + 1).min(last);
}

fn pager_button(
    label: &'static str,
    key: &'static str,
    enabled: bool,
    k: &Kit,
    animated: bool,
    apply: fn(&mut State),
) -> El {
    let mut button = el().key(key).role("button").label(label).focusable(true)
        .w(64.0).h(24.0).radius(5.0).center()
        .fill(if enabled { k.c.bg_accent } else { k.c.layer_03 })
        .border(1.0, k.c.border_base)
        .focus_ring(2.0, 2.5, k.c.border_focus)
        .on_press(move |state: &mut State| apply(state));
    if animated {
        button = button.motion(motion::SNAPPY);
    }
    k.interactive(button.child(
        text(label).font(k.ty.small)
            .color(if enabled { k.c.text_inverse } else { k.c.text_muted }),
    ))
}

fn catalog_panel(
    state: &State,
    k: &Kit,
    animated: bool,
    shadows: bool,
) -> El {
    let mut filters = row().key("categories").gap(6.0).center_y();
    for (category, label, key) in [
        (None, "Todos", "chip-todos"),
        (Some(Category::Bebidas), "Bebidas", "chip-bebidas"),
        (Some(Category::Almacen), "Almacén", "chip-almacen"),
        (Some(Category::Limpieza), "Limpieza", "chip-limpieza"),
        (Some(Category::Panaderia), "Panadería", "chip-panaderia"),
    ] {
        filters = filters.child(category_chip(
            category, label, key, state.category == category, k, animated,
        ));
    }

    // La caja la dibuja el elemento: borde, fondo y relleno, como un campo Win7.
    let search = text_input(&state.search, k.ty.ui)
        .key("search").single_line().h(28.0).grow(1.0).shrink()
        .px(8.0).radius(k.radius.sm).fill(k.c.bg_base).border(1.0, k.c.border_base)
        .focus_ring(2.0, 1.0, k.c.border_focus)
        .placeholder("Buscar SKU o nombre…".to_owned(), k.c.text_muted)
        .color(k.c.text_base).caret(k.c.bg_accent, k.c.layer_03)
        .on_edit(|state: &mut State| &mut state.search);

    let start = state.page * ROWS;
    let mut list = col().key("product-rows").gap(2.0);
    for row_index in 0..ROWS {
        let slot = state.filtered.get(start + row_index).copied();
        let slot_view = match slot {
            Some(index) => product_row(index, &state.catalog[index as usize], k, animated),
            None => el().key(format!("empty-{row_index}")).h(22.0),
        };
        list = list.child(slot_view);
    }

    let pages = state.page_count();
    let panel = col().key("catalog").w(566.0).h_full().padding(10.0).gap(8.0)
        .fill(k.c.bg_base).border(1.0, k.c.border_base)
        .child(row().key("filter-bar").gap(8.0).center_y()
            .child(filters)
            .child(search))
        .child(row().key("table-head").h(20.0).px(8.0).gap(8.0).center_y()
            .radius(4.0).fill(k.c.layer_02)
            .child(text("SKU").font(k.ty.small).w(62.0).color(k.c.text_muted))
            .child(text("Producto").font(k.ty.small).grow(1.0).color(k.c.text_muted))
            .child(text("Categoría").font(k.ty.small).w(74.0).color(k.c.text_muted))
            .child(text("Precio").font(k.ty.small).w(64.0).color(k.c.text_muted))
            .child(el().w(78.0)))
        .child(list)
        .child(row().key("pager").h(24.0).gap(8.0).center_y()
            .child(pager_button("Anterior", "page-prev", state.page > 0, k, animated, page_prev))
            .child(pager_button("Siguiente", "page-next", state.page + 1 < pages, k, animated, page_next))
            .child(text(format!(
                "Página {} de {} · {} resultados · F2 agrega el primero",
                state.page + 1, pages, state.filtered.len()
            )).font(k.ty.small).grow(1.0).color(k.c.text_muted)))
        .child(row().key("catalog-footer").h(22.0).gap(8.0).center_y()
            .child(text(format!(
                "Rune · rasterizador software | Perfil: {} | Anim: {} | Sombras: {}",
                profile_name(state.profile),
                if state.animations { "on" } else { "off" },
                if state.shadows { "on" } else { "off" },
            )).font(k.ty.small).color(k.c.text_muted)));
    maybe_shadow(panel, shadows, k)
}

fn quantity_button(
    index: u16,
    sign: &'static str,
    label: &'static str,
    delta: i32,
    k: &Kit,
    animated: bool,
) -> El {
    let key = if delta < 0 {
        format!("qty-dec-{index}")
    } else {
        format!("qty-inc-{index}")
    };
    let mut button = el().key(key).role("button").label(label).focusable(true)
        .w(26.0).h(26.0).radius(5.0).center()
        .fill(if delta < 0 { k.c.layer_03 } else { k.c.bg_accent })
        .border(1.0, k.c.border_base)
        .focus_ring(2.0, 2.5, k.c.border_focus)
        .on_press(move |state: &mut State| state.change_qty(index, delta));
    if animated {
        button = button.motion(motion::SNAPPY);
    }
    k.interactive(button.child(text(sign).font(k.ty.ui_medium)
        .color(if delta < 0 { k.c.text_base } else { k.c.text_inverse })))
}

fn ticket_panel(
    state: &State,
    k: &Kit,
    animated: bool,
    shadows: bool,
) -> El {
    let empty = state.cart.is_empty();
    let mut lines = col().key("ticket-lines").gap(6.0);
    if empty {
        lines = lines.child(
            col().key("ticket-empty").gap(4.0)
                .child(text("Ticket vacío").font(k.ty.ui_medium).color(k.c.text_muted))
                .child(text("F2 agrega el primero de la página · Enter cobra")
                    .font(k.ty.small).color(k.c.text_faint)),
        );
    }
    for line in &state.cart {
        let index = line.index;
        let product = &state.catalog[index as usize];
        lines = lines.child(
            row().key(format!("line-{index}")).gap(6.0).center_y()
                .child(col().grow(1.0).gap(2.0)
                    .child(text(product.name.clone()).font(k.ty.ui).color(k.c.text_base))
                    .child(text(format!("{} c/u", money(product.price_cents)))
                        .font(k.ty.small).color(k.c.text_muted)))
                .child(text(line.qty.to_string()).font(k.ty.ui_medium).color(k.c.text_base))
                .child(quantity_button(index, "−", "Quitar una unidad", -1, k, animated))
                .child(quantity_button(index, "+", "Agregar una unidad", 1, k, animated)),
        );
    }

    let feedback_ink = if state.last_action.is_empty() { k.c.text_faint } else { k.c.success.icon };
    let feedback = if state.last_action.is_empty() {
        "Listo para vender".to_owned()
    } else {
        state.last_action.clone()
    };

    let subtotal = row().key("subtotal").h(20.0).gap(8.0).center_y()
        .child(text("Subtotal").font(k.ty.ui).grow(1.0).color(k.c.text_muted))
        .child(text(money(state.subtotal())).font(k.ty.ui).color(k.c.text_base));

    let discount = row().key("discount-row").gap(8.0).center_y()
        .child(text("Descuento 10%").font(k.ty.ui).grow(1.0).color(k.c.text_base))
        .child(toggle("Sí", "discount", state.discount, k, animated, |s: &mut State| {
            s.toggle_discount_flag();
        }));

    let total = row().key("total-row").h(46.0).gap(8.0).center_y()
        .child(text("Total").font(k.ty.ui_medium).grow(1.0).color(k.c.text_base))
        .child(text(money(state.total())).font(TOTAL_VALUE)
            .color(if empty { k.c.text_muted } else { k.c.bg_accent }));

    // Con el ticket vacío, Cobrar y Limpiar se ven apagados y no responden: el estado del
    // ticket es evidente sin leer el mensaje.
    let mut clear = el().key("clear-cart").role("button").label("Limpiar ticket")
        .focusable(!empty)
        .w(104.0).h(38.0).radius(k.radius.md).center()
        .fill(k.c.layer_03)
        .border(1.0, k.c.border_base)
        .focus_ring(2.0, 2.5, k.c.border_focus)
        .child(text("Limpiar").font(k.ty.ui_medium).color(k.c.text_muted));
    if !empty {
        clear = k.interactive(clear.on_press(|state: &mut State| state.clear()));
    }

    let mut checkout = el().key("checkout").role("button").label("Cobrar")
        .focusable(!empty)
        .h(38.0).w_full().radius(k.radius.md).center()
        .fill(if empty { k.c.layer_03 } else { k.c.bg_accent })
        .focus_ring(2.0, 2.5, k.c.border_focus)
        .default_button()
        .child(text("Cobrar").font(k.ty.ui_medium)
            .color(if empty { k.c.text_muted } else { k.c.text_inverse }));
    if !empty {
        checkout = k.interactive_with(
            checkout.on_press(|state: &mut State| state.checkout()),
            k.c.contrast_hover,
            k.c.contrast_pressed,
        );
    }

    let mut panel = col().key("ticket").h_full().grow(1.0).padding(12.0).gap(10.0)
        .fill(k.c.bg_base).border(1.0, k.c.border_base)
        .child(row().key("ticket-title").gap(8.0).center_y()
            .child(text("Ticket actual").font(k.ty.ui_medium).grow(1.0).color(k.c.text_base))
            .child(text(format!("Ventas: {}", state.sales))
                .font(k.ty.small).color(k.c.text_muted)))
        .child(row().h(16.0).gap(6.0).center_y()
            .child(text(feedback).key("ticket-feedback").font(k.ty.small).color(feedback_ink)))
        .child(lines.scroll(ScrollSpec { stick_bottom: false }).grow(1.0).shrink().min_h(0.0))
        .child(subtotal)
        .child(discount)
        .child(total)
        .child(row().key("ticket-actions").gap(8.0)
            .child(clear)
            .child(checkout.grow(1.0)));
    panel = maybe_shadow(panel, shadows, k);
    panel
}

/// Tecla y etiqueta de un atajo, para la barra de estado.
fn shortcut_hint(keys: &[&str], label: &'static str, k: &Kit) -> El {
    row().gap(4.0).center_y()
        .child(Keybind::new(keys).build(k))
        .child(text(label).font(k.ty.small).color(k.c.text_muted))
}

fn status_bar(state: &State, k: &Kit) -> El {
    StatusBar::new()
        .left(format!(
            "Perfil: {} · Ventas: {} · {} en ticket",
            profile_name(state.profile),
            state.sales,
            state.item_count()
        ))
        .badge("Win7 SP1", k.c.info)
        .child(shortcut_hint(&["F2"], "Agregar", k))
        .child(shortcut_hint(&["F4"], "Limpiar", k))
        .child(shortcut_hint(&["F5"], "Cobrar", k))
        .right("CPU + GDI · 96 DPI")
        .build(k)
}

fn view(state: &State, _cx: &mut Cx<State>) -> El {
    let k = Kit::win7(state.dark);
    // `Retro` describes reduced motion even when the app's own toggles are on.
    let animated = state.animations && state.profile != PerfProfile::Retro;
    let shadows = state.shadows && state.profile != PerfProfile::Retro;

    col().key("root").w_full().h_full().fill(k.c.page)
        // La ventana es borderless: un borde exterior de 1 px la separa del escritorio clásico.
        .border(1.0, k.c.border_strong)
        .child(titlebar(state, &k, animated))
        .child(top_bar(state, &k, animated))
        .child(row().key("body").grow(1.0).shrink().min_h(0.0).gap(10.0).px(12.0).pb(12.0)
            .child(catalog_panel(state, &k, animated, shadows))
            .child(ticket_panel(state, &k, animated, shadows)))
        .child(status_bar(state, &k))
}

/// Escenas headless para `--snap`: carrito cargado, modo retro y tema oscuro.
fn filled(state: &mut State) {
    state.add(0);
    state.add(1);
    state.add(1);
    state.add(37);
    state.discount = true;
    state.page = 1;
    state.refresh();
}

fn retro(state: &mut State) {
    state.profile = PerfProfile::Retro;
    state.animations = false;
    state.shadows = false;
    state.add(2);
    state.add(8);
    state.add(8);
    state.refresh();
}

fn dark(state: &mut State) {
    state.dark = true;
    state.add(0);
    state.add(3);
    state.refresh();
}

type Scene = (&'static str, fn(&mut State));

static SCENES: &[Scene] = &[("filled", filled), ("retro", retro), ("dark", dark)];

fn main() {
    let spec = AppSpec {
        scenes: SCENES,
        poll: Some(poll),
        on_key: Some(shortcuts),
        ..AppSpec::new("Rune POS Win7", WINDOW, State::default, view)
    };
    // El selector en vivo controla movimiento y sombras; el perfil del rasterizador se fija
    // al arrancar. `RUNE_WIN7_PROFILE=retro` también lo selecciona desde fuera.
    rune::App::new(spec)
        .perf_profile(PerfProfile::Balanced)
        .window_options(WindowOptions {
            borderless: true,
            resizable: true,
            ..Default::default()
        })
        .run();
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Mods, Runtime};

    /// Las claves que deben caber enteras en la ventana, en las dos apariencias.
    const LAYOUT_KEYS: &[&str] = &[
        "win-titlebar", "topbar", "quality", "toggle-anim", "toggle-shadow",
        "body", "catalog", "filter-bar", "search", "product-rows",
        "table-head", "pager", "catalog-footer",
        "ticket", "ticket-title", "ticket-feedback", "ticket-lines", "subtotal",
        "discount-row", "total-row", "ticket-actions", "clear-cart", "checkout",
        "status-bar", "left", "right",
    ];

    fn new_runtime(mut state: State) -> Runtime<State> {
        // Sin animaciones de entrada, los botones son pickables en el primer frame.
        state.animations = false;
        state.shadows = false;
        let env = Env { system_dark: state.dark, scale: 1.0 };
        let mut runtime = Runtime::new(state, view, WINDOW, env);
        runtime.on_key = Some(shortcuts);
        runtime.frame(0.0);
        runtime
    }

    fn press(runtime: &mut Runtime<State>, key: &str) {
        match runtime.find(key) {
            Some((x, y)) => {
                runtime.pointer_down(x, y);
                runtime.pointer_up(x, y);
                for _ in 0..12 {
                    runtime.frame(1.0 / 60.0);
                }
            }
            None => panic!("No aparece el elemento key={key}"),
        }
    }

    fn press_key(runtime: &mut Runtime<State>, key: Key) {
        runtime.key(KeyEvent { key, mods: Mods::default() });
        for _ in 0..4 {
            runtime.frame(1.0 / 60.0);
        }
    }

    fn text_of(runtime: &Runtime<State>, key: &str) -> String {
        runtime
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .and_then(|e| e.text)
            .unwrap_or_default()
    }

    #[test]
    fn catalog_is_deterministic_and_filters_by_category_and_query() {
        let first = make_catalog();
        let second = make_catalog();
        assert_eq!(first.len(), 500);
        assert_eq!(first[0].sku, second[0].sku);
        assert_eq!(first[499].price_cents, second[499].price_cents);

        let mut runtime = new_runtime(State::default());
        press(&mut runtime, "chip-bebidas");
        assert_eq!(runtime.state.filtered.len(), 125);
        assert!(runtime.state.filtered.iter().all(|&index| {
            runtime.state.catalog[index as usize].category == Category::Bebidas
        }));

        runtime.state.search.text = "Limonada".to_owned();
        runtime.state.refresh();
        runtime.frame(0.0);
        assert!(!runtime.state.filtered.is_empty());
        assert!(runtime.state.filtered.iter().all(|&index| {
            runtime.state.catalog[index as usize].name.contains("Limonada")
        }));
    }

    #[test]
    fn pressing_add_updates_ticket_items_and_totals() {
        let mut runtime = new_runtime(State::default());
        assert_eq!(runtime.state.total(), 0);

        press(&mut runtime, "add-0");
        assert_eq!(runtime.state.item_count(), 1);
        assert_eq!(runtime.state.total(), runtime.state.catalog[0].price_cents);

        press(&mut runtime, "add-0");
        assert_eq!(runtime.state.item_count(), 2);
        assert_eq!(runtime.state.total(), runtime.state.catalog[0].price_cents * 2);

        press(&mut runtime, "qty-dec-0");
        assert_eq!(runtime.state.item_count(), 1);
    }

    #[test]
    fn discount_and_checkout_change_totals_and_sales() {
        let mut runtime = new_runtime(State::default());
        press(&mut runtime, "add-0");
        press(&mut runtime, "add-1");

        let subtotal = runtime.state.subtotal();
        assert_eq!(runtime.state.total(), subtotal);

        press(&mut runtime, "discount");
        assert_eq!(runtime.state.total(), subtotal * 9 / 10);

        press(&mut runtime, "checkout");
        assert!(runtime.state.cart.is_empty());
        assert_eq!(runtime.state.item_count(), 0);
        assert_eq!(runtime.state.sales, 1);
        assert_eq!(runtime.state.total(), 0);
        assert!(runtime.state.last_action.starts_with("Cobrado"), "{}", runtime.state.last_action);
    }

    #[test]
    fn keyboard_shortcuts_drive_the_register() {
        let mut runtime = new_runtime(State::default());
        assert!(runtime.state.cart.is_empty());

        press_key(&mut runtime, Key::Function(2));
        assert_eq!(runtime.state.item_count(), 1);
        assert!(runtime.state.last_action.contains("Agregado"));
        press_key(&mut runtime, Key::Function(2));
        assert_eq!(runtime.state.item_count(), 2);

        press_key(&mut runtime, Key::Function(3));
        assert_eq!(runtime.state.item_count(), 1);
        assert!(runtime.state.cart.iter().all(|line| line.qty >= 1));

        press_key(&mut runtime, Key::Function(4));
        assert!(runtime.state.cart.is_empty());
        assert!(runtime.state.last_action.contains("limpiado"), "{}", runtime.state.last_action);

        press_key(&mut runtime, Key::Function(2));
        press_key(&mut runtime, Key::Function(6));
        assert!(runtime.state.discount);
        press_key(&mut runtime, Key::Function(5));
        assert_eq!(runtime.state.sales, 1);
        assert!(runtime.state.last_action.starts_with("Cobrado"));

        press_key(&mut runtime, Key::Function(7));
        assert!(runtime.state.dark);
        press_key(&mut runtime, Key::Function(7));
        assert!(!runtime.state.dark);
    }

    #[test]
    fn escape_clears_the_search_and_the_category() {
        let mut runtime = new_runtime(State::default());
        press(&mut runtime, "chip-bebidas");
        runtime.state.search.text = "Agua".to_owned();
        runtime.state.refresh();
        runtime.frame(0.0);
        assert!(runtime.state.filtered.len() < 500);

        press_key(&mut runtime, Key::Escape);
        assert!(runtime.state.search.text.is_empty());
        assert_eq!(runtime.state.category, None);
        assert_eq!(runtime.state.filtered.len(), 500);
        assert_eq!(runtime.state.last_action, "Búsqueda limpia");
    }

    #[test]
    fn checkout_and_clear_are_disabled_until_the_ticket_has_lines() {
        let mut runtime = new_runtime(State::default());
        press(&mut runtime, "checkout");
        assert_eq!(runtime.state.sales, 0, "cobrar sin ítems no registra una venta");
        assert!(runtime.state.last_action.is_empty(), "un botón apagado no deja feedback");

        press(&mut runtime, "clear-cart");
        assert!(runtime.state.cart.is_empty());

        press(&mut runtime, "add-0");
        press(&mut runtime, "clear-cart");
        assert!(runtime.state.cart.is_empty());
        assert!(runtime.state.last_action.contains("limpiado"));

        press(&mut runtime, "add-0");
        press(&mut runtime, "checkout");
        assert_eq!(runtime.state.sales, 1);
        assert_eq!(runtime.state.item_count(), 0);
    }

    #[test]
    fn ticket_feedback_and_status_bar_report_the_last_action() {
        let mut runtime = new_runtime(State::default());
        assert_eq!(text_of(&runtime, "ticket-feedback"), "Listo para vender");

        press(&mut runtime, "add-1");
        let name = runtime.state.catalog[1].name.clone();
        assert!(text_of(&runtime, "ticket-feedback").contains(&name), "{}", text_of(&runtime, "ticket-feedback"));

        assert!(text_of(&runtime, "left").contains("Ventas: 0"));
        press(&mut runtime, "checkout");
        assert!(text_of(&runtime, "ticket-feedback").starts_with("Cobrado"));
        assert!(text_of(&runtime, "left").contains("Ventas: 1"));
    }

    #[test]
    fn layout_fits_the_window_in_both_themes() {
        for dark in [false, true] {
            for filled_ticket in [false, true] {
                let mut state = State { dark, ..State::default() };
                if filled_ticket {
                    filled(&mut state);
                }
                let runtime = new_runtime(state);
                let elements = runtime.elements();
                for key in LAYOUT_KEYS {
                    let e = elements
                        .iter()
                        .find(|e| e.key.as_deref() == Some(*key))
                        .unwrap_or_else(|| panic!("No aparece el elemento key={key}"));
                    let [x, y, w, h] = e.rect;
                    assert!(w > 0.0 && h > 0.0, "dark={dark} {key} mide {w}×{h}");
                    let [vx, vy, vw, vh] = e.visible;
                    assert!(
                        (vx - x).abs() <= 0.5 && (vy - y).abs() <= 0.5
                            && (vw - w).abs() <= 0.5 && (vh - h).abs() <= 0.5,
                        "dark={dark} {key} está recortado: rect={:?} visible={:?}", e.rect, e.visible
                    );
                    assert!(
                        x >= -0.5 && y >= -0.5 && x + w <= WINDOW.0 + 0.5 && y + h <= WINDOW.1 + 0.5,
                        "dark={dark} {key} se sale de la ventana: {:?}", e.rect
                    );
                }
                // El catálogo y el ticket reparten el ancho sin pisarse.
                let catalog = runtime.find("catalog").unwrap();
                let ticket = runtime.find("ticket").unwrap();
                assert!(catalog.0 < ticket.0, "dark={dark}: el ticket va a la izquierda del catálogo");
            }
        }
    }

    #[test]
    fn both_snapshot_scenes_render_with_runtime() {
        for &(name, apply) in SCENES {
            let mut state = State::default();
            apply(&mut state);
            let runtime = new_runtime(state);
            assert!(runtime.find("checkout").is_some(), "scene {name} sin botón Cobrar");
            assert!(runtime.find("topbar").is_some(), "scene {name} sin barra superior");
        }
    }

    #[test]
    fn titlebar_mounts_and_controls_work() {
        let mut runtime = new_runtime(State::default());
        for key in [
            "win-titlebar", "win-title", "win-subtitle", "win-badge",
            "win-min", "win-max", "win-close",
            "profile-full", "profile-balanced", "profile-retro", "theme",
        ] {
            assert!(runtime.find(key).is_some(), "sin el elemento key={key}");
        }

        press(&mut runtime, "profile-retro");
        assert_eq!(runtime.state.profile, PerfProfile::Retro);
        press(&mut runtime, "theme");
        assert!(runtime.state.dark);

        // Los botones de ventana solo piden acciones al shell: no tocan el carrito.
        for key in ["win-min", "win-max", "win-close"] {
            press(&mut runtime, key);
        }
        assert_eq!(runtime.state.item_count(), 0);
        assert_eq!(runtime.state.sales, 0);
    }

    #[test]
    fn dark_scene_renders_with_the_win7_dark_kit() {
        let mut state = State::default();
        dark(&mut state);
        let runtime = new_runtime(state);
        assert!(runtime.state.dark);
        assert!(runtime.find("win-titlebar").is_some());
        assert!(runtime.find("catalog").is_some());
    }
}
