//! Punto de venta rápido para Windows 7 SP1 y equipos viejos.
//!
//! Una ventana borderless de 960×600 con barra de título nativa, catálogo
//! determinista de 500 productos, ticket, descuento y cambio de perfil de
//! renderizado en vivo. El layout de la lista es O(1): cada frame construye
//! 14 filas como máximo, con independencia del tamaño del catálogo.
//!
//! Verificación headless:
//! `win7-pos.exe --snap pos-filled.png --scene filled --scale 1` y `--scene retro`.

use rune::tok::motion;
use rune::{
    AppSpec, Color, Cx, El, PerfProfile, ScrollSpec, TextEdit, TextStyle, Tx, WindowOptions, col,
    el, row, text, text_input,
};
use rune_kit::{Kit, StatCard, StatusBar, WindowTitlebar};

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

    fn checkout(&mut self) {
        if !self.cart.is_empty() {
            self.sales += 1;
            self.cart.clear();
        }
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

fn toggle_discount(state: &mut State) {
    state.discount = !state.discount;
}

fn toggle_theme(state: &mut State) {
    state.dark = !state.dark;
}

fn top_bar(state: &State, k: &Kit, animated: bool) -> El {
    row().key("topbar").h(96.0).px(16.0).gap(10.0).center_y()
        .fill(k.c.bg_base).border(1.0, k.c.border_muted)
        .child(
            col().w(150.0).gap(2.0)
                .child(text("Punto de Venta").font(k.ty.ui_medium).color(k.c.text_base))
                .child(text("Rune · CPU + GDI").font(k.ty.small).color(k.c.text_muted)),
        )
        .child(kpi("Catálogo", state.catalog.len().to_string(), 150.0, k))
        .child(kpi("Ítems en ticket", state.item_count().to_string(), 150.0, k))
        .child(kpi("Total", money(state.total()), 160.0, k))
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
        .w(74.0).h(20.0).radius(4.0).center().fill(k.c.bg_accent)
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

    let search = text_input(&state.search, k.ty.ui)
        .key("search").single_line().h(28.0).grow(1.0).shrink()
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
            .child(el().w(74.0)))
        .child(list)
        .child(row().key("pager").h(24.0).gap(8.0).center_y()
            .child(pager_button("Anterior", "page-prev", state.page > 0, k, animated, page_prev))
            .child(pager_button("Siguiente", "page-next", state.page + 1 < pages, k, animated, page_next))
            .child(text(format!(
                "Página {} de {} · {} resultados",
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
        .w(24.0).h(24.0).radius(5.0).center()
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
    let mut lines = col().key("ticket-lines").gap(6.0);
    if state.cart.is_empty() {
        lines = lines.child(
            text("Ticket vacío · agregue productos desde el catálogo")
                .font(k.ty.ui).color(k.c.text_muted),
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

    let subtotal = row().key("subtotal").h(20.0).gap(8.0).center_y()
        .child(text("Subtotal").font(k.ty.ui).grow(1.0).color(k.c.text_muted))
        .child(text(money(state.subtotal())).font(k.ty.ui).color(k.c.text_base));

    let discount = row().key("discount-row").gap(8.0).center_y()
        .child(text("Descuento 10%").font(k.ty.ui).grow(1.0).color(k.c.text_base))
        .child(toggle("Sí", "discount", state.discount, k, animated, toggle_discount));

    let total = row().key("total-row").h(46.0).gap(8.0).center_y()
        .child(text("Total").font(k.ty.ui_medium).grow(1.0).color(k.c.text_base))
        .child(text(money(state.total())).font(TOTAL_VALUE).color(k.c.bg_accent));

    let mut checkout = el().key("checkout").role("button").label("Cobrar").focusable(true)
        .h(34.0).w_full().radius(k.radius.md).center()
        .fill(k.c.bg_accent)
        .focus_ring(2.0, 2.5, k.c.border_focus)
        .on_press(|state: &mut State| state.checkout());
    if animated {
        checkout = checkout.motion(motion::SNAPPY);
    }
    let checkout = k.interactive_with(
        checkout.child(text("Cobrar").font(k.ty.ui_medium).color(k.c.text_inverse)),
        k.c.contrast_hover,
        k.c.contrast_pressed,
    );

    let mut panel = col().key("ticket").h_full().grow(1.0).padding(12.0).gap(10.0)
        .fill(k.c.bg_base).border(1.0, k.c.border_base)
        .child(row().key("ticket-title").gap(8.0).center_y()
            .child(text("Ticket actual").font(k.ty.ui_medium).grow(1.0).color(k.c.text_base))
            .child(text(format!("Ventas: {}", state.sales))
                .font(k.ty.small).color(k.c.text_muted)))
        .child(lines.scroll(ScrollSpec { stick_bottom: false }).grow(1.0).shrink().min_h(0.0))
        .child(subtotal)
        .child(discount)
        .child(total)
        .child(checkout);
    panel = maybe_shadow(panel, shadows, k);
    panel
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
        .child(
            StatusBar::new()
                .left(format!(
                    "Perfil: {} · Ventas: {} · {} en ticket",
                    profile_name(state.profile),
                    state.sales,
                    state.item_count()
                ))
                .badge("Win7 SP1", k.c.info)
                .right("Rune · CPU + GDI · 96 DPI")
                .build(&k),
        )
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
    use rune::{Env, Runtime};

    fn new_runtime(mut state: State) -> Runtime<State> {
        // Sin animaciones de entrada, los botones son pickables en el primer frame.
        state.animations = false;
        state.shadows = false;
        let env = Env { system_dark: false, scale: 1.0 };
        let mut runtime = Runtime::new(state, view, WINDOW, env);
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
