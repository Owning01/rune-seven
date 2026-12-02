//! Lo que una app declara: entidades con sus campos y pantallas. Nada de logica.
//!
//! El agente escribe esto y nada mas:
//!
//! ```ignore
//! pub fn app() -> Blueprint {
//!     Blueprint::new("Facturas", (1120.0, 720.0))
//!         .entity(Entity::new("clientes", "Clientes", "Cliente")
//!             .field(EntityField::text("nombre", "Nombre").required().width(0.40))
//!             .field(EntityField::money("saldo", "Saldo")))
//!         .screen(Screen::list("clientes"))
//! }
//! ```
//!
//! El motor ([`crate::blueprint::run`]) arma navegacion, tabla, formulario, validacion,
//! persistencia, ajustes y actualizacion. [`Blueprint::check`] devuelve los errores de la
//! declaracion con el nombre que el agente escribio, y un test lo comprueba.

use crate::Win7Accent;
use crate::validation::Rule;

/// La estetica del kit que dibuja la app.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum BlueprintStyle {
    /// Componentes de 2026: el default.
    #[default]
    Modern,
    /// Fidelidad Windows 7: bordes rectos, grises del sistema.
    Win7,
    /// Negro y blanco, bordes de un punto, radios chicos, sin brillo ni sombras.
    Vercel,
}

/// Una app entera.
#[derive(Clone, Debug)]
pub struct Blueprint {
    /// Titulo de la ventana.
    pub title: &'static str,
    /// Tamano inicial, en puntos.
    pub size: (f32, f32),
    /// Tamano minimo al redimensionar.
    pub min_size: (f32, f32),
    /// Estetica del kit: `Modern` (2026) o `Win7` (fidelidad al sistema).
    pub style: BlueprintStyle,
    /// Acento del kit.
    pub accent: Win7Accent,
    /// Paleta que tiñe el kit entero, por clave (`"kyoto-dusk"`). Manda sobre `accent` y `dark`:
    /// la paleta trae su propio fondo, su tinta y su acento.
    pub palette: Option<&'static str>,
    /// Arranca en oscuro. Se ignora cuando hay paleta.
    pub dark: bool,
    /// Nombre de la carpeta de datos en `%APPDATA%`. Si esta vacio, usa el titulo.
    pub app_key: &'static str,
    /// Las tablas de la app.
    pub entities: Vec<Entity>,
    /// Las pantallas, en el orden de la barra lateral.
    pub screens: Vec<Screen>,
    /// Carga filas de ejemplo cuando todavia no hay archivo. Util para ver la app armada.
    pub seed: bool,
    /// Version del formato de datos. Guardar un numero distinto no migra nada: sirve para que
    /// un cambio de esquema se note.
    pub schema: u32,
}

impl Blueprint {
    /// La app con su titulo y tamano; el resto, por defecto.
    pub fn new(title: &'static str, size: (f32, f32)) -> Blueprint {
        Blueprint {
            title,
            size,
            min_size: (760.0, 520.0),
            style: BlueprintStyle::Modern,
            accent: Win7Accent::Cobalt,
            palette: None,
            dark: false,
            app_key: "",
            entities: Vec::new(),
            screens: Vec::new(),
            seed: true,
            schema: 1,
        }
    }

    pub fn accent(mut self, accent: Win7Accent) -> Self {
        self.accent = accent;
        self
    }

    /// La estetica del kit.
    pub fn style(mut self, style: BlueprintStyle) -> Self {
        self.style = style;
        self
    }

    pub fn dark(mut self, dark: bool) -> Self {
        self.dark = dark;
        self
    }

    /// Tiñe la app con una de las paletas de `rune_kit::palettes`.
    ///
    /// ```ignore
    /// Blueprint::new("Facturación", (1100.0, 700.0)).palette("kyoto-dusk")
    /// ```
    pub fn palette(mut self, key: &'static str) -> Self {
        self.palette = Some(key);
        self
    }

    pub fn app_key(mut self, key: &'static str) -> Self {
        self.app_key = key;
        self
    }

    pub fn seed(mut self, seed: bool) -> Self {
        self.seed = seed;
        self
    }

    pub fn schema(mut self, schema: u32) -> Self {
        self.schema = schema;
        self
    }

    pub fn entity(mut self, entity: Entity) -> Self {
        self.entities.push(entity);
        self
    }

    pub fn screen(mut self, screen: impl Into<Screen>) -> Self {
        self.screens.push(screen.into());
        self
    }

    /// La carpeta de datos: la clave declarada o, si no hay, el titulo.
    pub fn store_key(&self) -> &'static str {
        if self.app_key.is_empty() { self.title } else { self.app_key }
    }

    /// La entidad con esa clave.
    pub fn entity_named(&self, key: &str) -> Option<&Entity> {
        self.entities.iter().find(|e| e.key == key)
    }

    /// El indice de la entidad con esa clave.
    pub fn entity_index(&self, key: &str) -> Option<usize> {
        self.entities.iter().position(|e| e.key == key)
    }

    /// Las claves de los campos de una entidad, en orden.
    pub fn keys_of(&self, entity: usize) -> Vec<&'static str> {
        self.entities
            .get(entity)
            .map(|e| e.fields.iter().map(|f| f.key).collect())
            .unwrap_or_default()
    }

    /// El titulo de una pantalla: el suyo o, en una tabla, el de su entidad.
    pub fn screen_title(&self, index: usize) -> &'static str {
        match self.screens.get(index) {
            Some(Screen::List(list)) => list
                .title
                .or_else(|| self.entity_named(list.entity).map(|e| e.title))
                .unwrap_or(list.entity),
            Some(screen) => screen.title(),
            None => "",
        }
    }

    /// Revisa la declaracion y devuelve todo lo que esta mal, con el nombre que el agente
    /// escribio. Vacio quiere decir que la app se puede montar.
    pub fn check(&self) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(key) = self.palette
            && crate::palettes::by_key(key).is_none()
        {
            let keys: Vec<&str> = crate::palettes::keys().collect();
            out.push(format!("la paleta «{key}» no existe; las que hay: {}", keys.join(", ")));
        }
        if self.title.trim().is_empty() {
            out.push("la app no tiene título".to_owned());
        }
        if self.size.0 < 320.0 || self.size.1 < 240.0 {
            out.push(format!("el tamaño de la ventana es muy chico: {:?}", self.size));
        }
        if self.screens.is_empty() {
            out.push("la app no tiene pantallas: agregá al menos un Screen".to_owned());
        }
        if self.entities.is_empty() {
            out.push("la app no tiene entidades: agregá al menos una Entity".to_owned());
        }
        let mut seen = Vec::new();
        for entity in &self.entities {
            if entity.key.trim().is_empty() {
                out.push("hay una entidad sin clave".to_owned());
            }
            if seen.contains(&entity.key) {
                out.push(format!("la entidad «{}» está declarada dos veces", entity.key));
            }
            seen.push(entity.key);
            if entity.fields.is_empty() {
                out.push(format!("la entidad «{}» no tiene campos", entity.title));
            }
            let mut fields = Vec::new();
            for field in &entity.fields {
                if field.key.trim().is_empty() {
                    out.push(format!("la entidad «{}» tiene un campo sin clave", entity.title));
                }
                if fields.contains(&field.key) {
                    out.push(format!("la entidad «{}» repite el campo «{}»", entity.title, field.key));
                }
                fields.push(field.key);
                if let FieldType::Choice(options) = field.kind
                    && options.is_empty()
                {
                    out.push(format!("el campo «{}» es una lista sin opciones", field.label));
                }
                if field.width < 0.0 || field.width > 1.0 {
                    out.push(format!("el campo «{}» tiene un ancho fuera de 0..=1", field.label));
                }
            }
            if let Some(order) = entity.order_by
                && !entity.fields.iter().any(|f| f.key == order)
            {
                out.push(format!("la entidad «{}» ordena por «{order}», que no es un campo", entity.title));
            }
            for (n, row) in entity.sample.iter().enumerate() {
                if row.len() != entity.fields.len() {
                    out.push(format!(
                        "el ejemplo {} de «{}» tiene {} valores y la entidad declara {} campos",
                        n + 1,
                        entity.title,
                        row.len(),
                        entity.fields.len()
                    ));
                }
            }
        }
        // Las relaciones y las cuentas se revisan en una segunda pasada, cuando ya se sabe que
        // entidades hay: una factura puede apuntar a clientes declarados mas abajo.
        for entity in &self.entities {
            for field in &entity.fields {
                match field.kind {
                    FieldType::Link { entity: target, display } => {
                        let Some(other) = self.entity_named(target) else {
                            out.push(format!(
                                "el campo «{}» de «{}» apunta a «{target}», que no es una entidad",
                                field.label, entity.title
                            ));
                            continue;
                        };
                        if other.field_named(display).is_none() {
                            out.push(format!(
                                "el campo «{}» de «{}» muestra «{display}», que no es un campo de «{}»",
                                field.label, entity.title, other.title
                            ));
                        }
                    }
                    FieldType::Computed(how) => {
                        // El producto guarda centavos por centavos y divide por 100: el primer
                        // operando tiene que ser una cantidad, no otro importe.
                        if let Computed::Product { a, b } = how
                            && entity.field_named(a).is_some_and(|f| f.kind == FieldType::Money)
                            && entity.field_named(b).is_some_and(|f| f.kind == FieldType::Money)
                        {
                            out.push(format!(
                                "la cuenta de «{}» en «{}» multiplica dos importes: el resultado sale cien veces más grande. La cantidad va como Number y el precio como Money",
                                field.label, entity.title
                            ));
                        }
                        for operand in how.operands() {
                            match entity.field_named(operand) {
                                None => out.push(format!(
                                    "el campo «{}» de «{}» calcula con «{operand}», que no es un campo",
                                    field.label, entity.title
                                )),
                                Some(source) if matches!(source.kind, FieldType::Computed(_)) => {
                                    out.push(format!(
                                        "el campo «{}» de «{}» calcula con «{}», que también es calculado: escribí la cuenta completa",
                                        field.label, entity.title, source.label
                                    ));
                                }
                                Some(source)
                                    if !matches!(
                                        source.kind,
                                        FieldType::Money | FieldType::Number
                                    ) =>
                                {
                                    out.push(format!(
                                        "el campo «{}» de «{}» calcula con «{}», que no es un número: marcá la cantidad como Number y el precio como Money",
                                        field.label, entity.title, source.label
                                    ));
                                }
                                Some(_) => {}
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        let mut screens = Vec::new();
        for screen in &self.screens {
            if screens.contains(&screen.key()) {
                out.push(format!("la pantalla «{}» está declarada dos veces", screen.title()));
            }
            screens.push(screen.key());
            match screen {
                Screen::List(list) => {
                    if self.entity_named(list.entity).is_none() {
                        out.push(format!(
                            "la pantalla «{}» usa la entidad «{}», que no existe",
                            screen.title(),
                            list.entity
                        ));
                    }
                }
                Screen::Dashboard(dash) => {
                    for metric in &dash.metrics {
                        out.extend(metric.1.check(self));
                    }
                    if let Some(chart) = &dash.chart {
                        out.extend(chart.metric().check(self));
                        if chart.date_field().is_some() && self.entity_named(chart.entity()).is_none() {
                            out.push(format!("el gráfico de «{}» usa una entidad que no existe", screen.title()));
                        }
                    }
                }
                Screen::Settings(_) | Screen::Custom(_) => {}
            }
        }
        out
    }
}

/// El genero gramatical del singular de una entidad, para que los textos concuerden.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Gender {
    #[default]
    Masculine,
    Feminine,
}

/// Una tabla: su clave, sus columnas y como se ordena.
#[derive(Clone, Debug)]
pub struct Entity {
    /// Identificador estable: es el nombre del archivo y la referencia desde las pantallas.
    pub key: &'static str,
    /// Titulo en la barra lateral y en la tabla.
    pub title: &'static str,
    /// Como se llama una fila ("Cliente"), para los botones y los mensajes.
    pub singular: &'static str,
    /// Genero del singular: decide "Nuevo cliente" contra "Nueva factura".
    pub gender: Gender,
    /// Las columnas, en el orden en que se ven.
    pub fields: Vec<EntityField>,
    /// Campo por el que se ordena al abrir.
    pub order_by: Option<&'static str>,
    /// Filas por pagina; 0 muestra todas.
    pub page_size: usize,
    /// Filas de ejemplo, una por fila y un valor por campo.
    pub sample: Vec<Vec<&'static str>>,
}

impl Entity {
    pub fn new(key: &'static str, title: &'static str, singular: &'static str) -> Entity {
        Entity {
            key,
            title,
            singular,
            gender: Gender::Masculine,
            fields: Vec::new(),
            order_by: None,
            page_size: 100,
            sample: Vec::new(),
        }
    }

    pub fn field(mut self, field: EntityField) -> Self {
        self.fields.push(field);
        self
    }

    pub fn order_by(mut self, key: &'static str) -> Self {
        self.order_by = Some(key);
        self
    }

    /// El singular es femenino: "Nueva factura", "Factura agregada".
    pub fn feminine(mut self) -> Self {
        self.gender = Gender::Feminine;
        self
    }

    /// "Nuevo cliente" / "Nueva factura".
    pub fn new_label(&self) -> String {
        let article = match self.gender {
            Gender::Masculine => "Nuevo",
            Gender::Feminine => "Nueva",
        };
        format!("{article} {}", self.singular.to_lowercase())
    }

    /// "Cliente agregado" / "Factura agregada", con la terminacion que pide el genero.
    pub fn done(&self, verb: &str) -> String {
        let ending = match self.gender {
            Gender::Masculine => "o",
            Gender::Feminine => "a",
        };
        let stem = verb.strip_suffix('o').unwrap_or(verb);
        format!("{} {stem}{ending}.", self.singular)
    }

    pub fn page_size(mut self, size: usize) -> Self {
        self.page_size = size;
        self
    }

    pub fn sample(mut self, rows: &[&[&'static str]]) -> Self {
        self.sample = rows.iter().map(|row| row.to_vec()).collect();
        self
    }

    /// El campo con esa clave.
    /// Resuelve los campos calculados de una fila, en el lugar, con las celdas que haya.
    ///
    /// Se llama al guardar y al sembrar los ejemplos: lo que se guarda es el resultado, no una
    /// formula. Devuelve el primer error, con el nombre del campo.
    /// Recalcula los campos calculados que tienen de donde. Devuelve cuantos resolvio.
    ///
    /// Es la carga de una tabla vieja o de un CSV de otro sistema: si ningun operando trae valor,
    /// el calculado se deja como vino (o vacio). Inventar un cero borraria el total que si traia
    /// el archivo.
    pub fn refresh_computed(&self, cells: &mut [String]) -> usize {
        let mut filled = 0;
        for (index, field) in self.fields.iter().enumerate() {
            let FieldType::Computed(how) = field.kind else {
                continue;
            };
            let has_input = how.operands().iter().any(|key| {
                self.index_of(key)
                    .and_then(|i| cells.get(i))
                    .is_some_and(|value| !value.trim().is_empty())
            });
            if !has_input {
                continue;
            }
            if let Ok(value) = how.value(self, cells)
                && let Some(cell) = cells.get_mut(index)
            {
                *cell = value;
                filled += 1;
            }
        }
        filled
    }

    pub fn resolve_computed(&self, cells: &mut [String]) -> Result<(), String> {
        for (index, field) in self.fields.iter().enumerate() {
            let FieldType::Computed(how) = field.kind else {
                continue;
            };
            let value = how.value(self, cells)?;
            if let Some(cell) = cells.get_mut(index) {
                *cell = value;
            }
        }
        Ok(())
    }

    pub fn field_named(&self, key: &str) -> Option<&EntityField> {
        self.fields.iter().find(|f| f.key == key)
    }

    pub fn index_of(&self, key: &str) -> Option<usize> {
        self.fields.iter().position(|f| f.key == key)
    }
}

/// Como se captura y se muestra un campo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldType {
    Text,
    /// Entero o decimal; se muestra tal cual.
    Number,
    /// Importe en pesos con dos decimales, escrito como 1.234,56. Se compara y se suma como
    /// numero, no como texto.
    Money,
    /// `AAAA-MM-DD`.
    Date,
    /// `true` / `false`.
    Bool,
    /// Una de las opciones declaradas.
    Choice(&'static [&'static str]),
    /// Una de las filas de otra entidad.
    ///
    /// Guarda el texto de `display` tal como estaba al elegirlo: si la fila del otro lado se
    /// renombra o se borra, esta conserva lo que decia. Una factura no cambia de cliente porque
    /// el cliente cambio de nombre.
    Link {
        /// La clave de la entidad de donde salen las opciones.
        entity: &'static str,
        /// El campo que se muestra y se guarda.
        display: &'static str,
    },
    /// Un numero que la app calcula al guardar; no se escribe a mano.
    Computed(Computed),
}

/// Una cuenta entre dos campos de la misma fila.
///
/// Es un enum cerrado y no una expresion: el compilador ve los campos, el agente no puede
/// escribir una formula rota, y el resultado se formatea como importe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Computed {
    /// `a` por `b` (cantidad por precio).
    Product { a: &'static str, b: &'static str },
    /// `a` mas `b`.
    Sum { a: &'static str, b: &'static str },
    /// `a` menos `b`.
    Difference { a: &'static str, b: &'static str },
}

impl Computed {
    /// Los dos campos que usa.
    pub fn operands(&self) -> [&'static str; 2] {
        match *self {
            Self::Product { a, b } | Self::Sum { a, b } | Self::Difference { a, b } => [a, b],
        }
    }

    /// El resultado como importe: `1.234,56`. Un operando vacio o ilegible cuenta como 0.
    pub fn value(&self, entity: &Entity, cells: &[String]) -> Result<String, String> {
        let number = |key: &str| {
            let index = entity
                .index_of(key)
                .ok_or_else(|| format!("la cuenta usa «{key}», que no es un campo de «{}»", entity.title))?;
            let raw = cells.get(index).map(String::as_str).unwrap_or("");
            Ok::<i64, String>(crate::csv::parse_money(raw).unwrap_or(0))
        };
        let [a, b] = self.operands();
        // Todo va en centavos, como el resto del kit: el producto de dos centavos se divide por
        // 100 en i128 para que una cantidad grande no desborde.
        let (a, b) = (number(a)?, number(b)?);
        let result = match *self {
            Self::Product { .. } => ((a as i128) * (b as i128) / 100).clamp(i64::MIN as i128, i64::MAX as i128) as i64,
            Self::Sum { .. } => a.saturating_add(b),
            Self::Difference { .. } => a.saturating_sub(b),
        };
        Ok(crate::csv::to_money(result))
    }
}

/// Una columna: clave, etiqueta, tipo y reglas.
#[derive(Clone, Debug)]
pub struct EntityField {
    pub key: &'static str,
    pub label: &'static str,
    pub kind: FieldType,
    /// No se puede guardar vacio.
    pub required: bool,
    /// No se puede repetir en otra fila.
    pub unique: bool,
    /// Texto de ayuda debajo del campo.
    pub hint: Option<&'static str>,
    /// Proporcion del ancho de la columna (0 = automatico).
    pub width: f32,
    /// Valor inicial en el formulario de alta.
    pub default: &'static str,
    /// Reglas extra (largo, rango, formato).
    pub rules: Vec<Rule>,
}

impl EntityField {
    fn new(key: &'static str, label: &'static str, kind: FieldType) -> EntityField {
        EntityField {
            key,
            label,
            kind,
            required: false,
            unique: false,
            hint: None,
            width: 0.0,
            default: "",
            rules: Vec::new(),
        }
    }

    pub fn text(key: &'static str, label: &'static str) -> EntityField {
        EntityField::new(key, label, FieldType::Text)
    }

    pub fn number(key: &'static str, label: &'static str) -> EntityField {
        EntityField::new(key, label, FieldType::Number)
    }

    pub fn money(key: &'static str, label: &'static str) -> EntityField {
        EntityField::new(key, label, FieldType::Money)
    }

    pub fn date(key: &'static str, label: &'static str) -> EntityField {
        EntityField::new(key, label, FieldType::Date)
    }

    pub fn boolean(key: &'static str, label: &'static str) -> EntityField {
        EntityField::new(key, label, FieldType::Bool)
    }

    pub fn choice(key: &'static str, label: &'static str, options: &'static [&'static str]) -> EntityField {
        EntityField::new(key, label, FieldType::Choice(options))
    }

    /// Una de las filas de `entity`, mostrando y guardando su campo `display`.
    pub fn link(key: &'static str, label: &'static str, entity: &'static str, display: &'static str) -> EntityField {
        EntityField::new(key, label, FieldType::Link { entity, display })
    }

    /// Un importe que la app calcula al guardar.
    pub fn computed(key: &'static str, label: &'static str, how: Computed) -> EntityField {
        EntityField::new(key, label, FieldType::Computed(how))
    }

    pub fn required(mut self) -> Self {
        self.required = true;
        self
    }

    pub fn unique(mut self) -> Self {
        self.unique = true;
        self
    }

    pub fn hint(mut self, hint: &'static str) -> Self {
        self.hint = Some(hint);
        self
    }

    pub fn width(mut self, share: f32) -> Self {
        self.width = share;
        self
    }

    pub fn default(mut self, value: &'static str) -> Self {
        self.default = value;
        self
    }

    pub fn rule(mut self, rule: Rule) -> Self {
        self.rules.push(rule);
        self
    }

    /// Convierte lo que el usuario escribio a lo que se guarda. Vacio si no es valido.
    pub fn normalize(&self, raw: &str) -> Option<String> {
        let raw = raw.trim();
        match self.kind {
            FieldType::Text | FieldType::Link { .. } | FieldType::Computed(_) => Some(raw.to_owned()),
            FieldType::Number => {
                let clean = raw.replace([' ', '\u{a0}'], "").replace(',', ".");
                let parsed: f64 = clean.parse().ok()?;
                let text = if parsed.fract() == 0.0 {
                    format!("{}", parsed as i64)
                } else {
                    format!("{parsed}")
                };
                Some(text)
            }
            FieldType::Money => crate::csv::parse_money(raw).map(crate::csv::to_money),
            FieldType::Date => crate::Date::parse_iso(raw).map(|d| d.iso()),
            FieldType::Bool => Some(if matches!(raw.to_ascii_lowercase().as_str(), "true" | "1" | "si" | "sí") {
                "true".to_owned()
            } else {
                "false".to_owned()
            }),
            FieldType::Choice(options) => options.iter().find(|o| **o == raw).map(|o| (*o).to_owned()),
        }
    }

    /// Lo que muestra una celda de la tabla.
    pub fn display(&self, value: &str) -> String {
        match self.kind {
            FieldType::Money => crate::csv::parse_money(value).map(crate::csv::to_money).unwrap_or_else(|| value.to_owned()),
            FieldType::Bool => {
                if value == "true" {
                    "Sí".to_owned()
                } else {
                    "No".to_owned()
                }
            }
            _ => value.to_owned(),
        }
    }

    /// El valor con el que arranca el formulario de alta.
    pub fn start(&self) -> String {
        if !self.default.is_empty() {
            return self.default.to_owned();
        }
        match self.kind {
            FieldType::Bool => "false".to_owned(),
            FieldType::Choice(options) => options.first().copied().unwrap_or("").to_owned(),
            FieldType::Date => crate::Date::today().iso(),
            _ => String::new(),
        }
    }
}

/// Una pantalla de la app.
#[derive(Clone, Debug)]
pub enum Screen {
    /// Tabla con busqueda, alta, edicion y baja de una entidad.
    List(ListScreen),
    /// Indicadores y un grafico.
    Dashboard(DashboardScreen),
    /// Tema, licencia y actualizacion.
    Settings(SettingsScreen),
    /// Una pantalla escrita a mano que convive con las demas.
    Custom(CustomScreen),
}

impl Screen {
    /// Una pantalla de tabla; se puede cambiar el titulo con [`ListScreen::title`].
    pub fn list(entity: &'static str) -> Screen {
        Screen::List(ListScreen { entity, title: None, icon: None })
    }

    /// Una pantalla de indicadores; se encadena con `metric` y `chart` antes de `screen`.
    pub fn dashboard(key: &'static str, title: &'static str) -> DashboardScreen {
        DashboardScreen { key, title, icon: None, metrics: Vec::new(), chart: None }
    }

    /// Una pantalla de ajustes; se encadena con `update` y `license` antes de `screen`.
    pub fn settings(title: &'static str) -> SettingsScreen {
        SettingsScreen { key: "ajustes", title, update: None, license: None }
    }

    pub fn key(&self) -> &'static str {
        match self {
            Screen::List(list) => list.entity,
            Screen::Dashboard(dash) => dash.key,
            Screen::Settings(set) => set.key,
            Screen::Custom(custom) => custom.key,
        }
    }

    pub fn title(&self) -> &'static str {
        match self {
            Screen::List(list) => list.title.unwrap_or(list.entity),
            Screen::Dashboard(dash) => dash.title,
            Screen::Settings(set) => set.title,
            Screen::Custom(custom) => custom.title,
        }
    }
}

/// Pantalla de tabla.
#[derive(Clone, Debug)]
pub struct ListScreen {
    pub entity: &'static str,
    /// Titulo en la barra lateral; sin el, el de la entidad.
    pub title: Option<&'static str>,
    pub icon: Option<&'static rune::Icon>,
}

/// Pantalla de indicadores.
#[derive(Clone, Debug)]
pub struct DashboardScreen {
    pub key: &'static str,
    pub title: &'static str,
    pub icon: Option<&'static rune::Icon>,
    pub metrics: Vec<(String, Metric)>,
    pub chart: Option<ChartSpec>,
}

impl DashboardScreen {
    pub fn metric(mut self, label: impl Into<String>, metric: Metric) -> Self {
        self.metrics.push((label.into(), metric));
        self
    }

    pub fn chart(mut self, chart: ChartSpec) -> Self {
        self.chart = Some(chart);
        self
    }
}

/// Un numero calculado sobre una entidad.
#[derive(Clone, Debug)]
pub enum Metric {
    Count { entity: &'static str },
    Sum { entity: &'static str, field: &'static str },
    Average { entity: &'static str, field: &'static str },
    CountWhere { entity: &'static str, field: &'static str, value: &'static str },
}

impl Metric {
    pub fn count(entity: &'static str) -> Metric {
        Metric::Count { entity }
    }

    pub fn sum(entity: &'static str, field: &'static str) -> Metric {
        Metric::Sum { entity, field }
    }

    pub fn average(entity: &'static str, field: &'static str) -> Metric {
        Metric::Average { entity, field }
    }

    pub fn count_where(entity: &'static str, field: &'static str, value: &'static str) -> Metric {
        Metric::CountWhere { entity, field, value }
    }

    pub fn entity(&self) -> &'static str {
        match self {
            Metric::Count { entity }
            | Metric::Sum { entity, .. }
            | Metric::Average { entity, .. }
            | Metric::CountWhere { entity, .. } => entity,
        }
    }

    pub fn field(&self) -> Option<&'static str> {
        match self {
            Metric::Sum { field, .. } | Metric::Average { field, .. } | Metric::CountWhere { field, .. } => Some(field),
            Metric::Count { .. } => None,
        }
    }

    fn check(&self, app: &Blueprint) -> Vec<String> {
        let mut out = Vec::new();
        match app.entity_named(self.entity()) {
            None => out.push(format!("una métrica usa la entidad «{}», que no existe", self.entity())),
            Some(entity) => {
                if let Some(field) = self.field()
                    && entity.index_of(field).is_none()
                {
                    out.push(format!("una métrica usa el campo «{field}», que no existe en «{}»", entity.title));
                }
            }
        }
        out
    }
}

/// Un grafico de barras por mes.
#[derive(Clone, Debug)]
pub struct ChartSpec {
    entity: &'static str,
    value: &'static str,
    date: &'static str,
}

impl ChartSpec {
    /// Suma `value` agrupando por mes de `date`.
    pub fn bars(entity: &'static str, value: &'static str, date: &'static str) -> ChartSpec {
        ChartSpec { entity, value, date }
    }

    pub fn entity(&self) -> &'static str {
        self.entity
    }

    pub fn value_field(&self) -> &'static str {
        self.value
    }

    pub fn date_field(&self) -> Option<&'static str> {
        Some(self.date)
    }

    fn metric(&self) -> Metric {
        Metric::Sum { entity: self.entity, field: self.value }
    }
}

/// Pantalla de ajustes.
#[derive(Clone, Debug)]
pub struct SettingsScreen {
    pub key: &'static str,
    pub title: &'static str,
    /// URL del `version.txt` de la app; None no muestra actualizacion.
    pub update: Option<&'static str>,
    /// Secreto de licencia; None no muestra licencia.
    pub license: Option<&'static str>,
}

impl SettingsScreen {
    pub fn update(mut self, manifest_url: &'static str) -> Self {
        self.update = Some(manifest_url);
        self
    }

    pub fn license(mut self, secret: &'static str) -> Self {
        self.license = Some(secret);
        self
    }
}

/// Una pantalla escrita a mano que convive con las declaradas.
#[derive(Clone)]
pub struct CustomScreen {
    pub key: &'static str,
    pub title: &'static str,
    /// Recibe el estado de la app y devuelve lo que dibuja.
    pub view: fn(&crate::blueprint::AppState) -> rune::El,
}

impl std::fmt::Debug for CustomScreen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "CustomScreen {{ key: {:?}, title: {:?} }}", self.key, self.title)
    }
}

impl Screen {
    /// Una pantalla propia. La navegacion, el titulo y el estado siguen siendo del motor.
    pub fn custom(key: &'static str, title: &'static str, view: fn(&crate::blueprint::AppState) -> rune::El) -> Screen {
        Screen::Custom(CustomScreen { key, title, view })
    }

    /// El icono de la barra lateral, si se declaro.
    pub fn icon(&self) -> Option<&'static rune::Icon> {
        match self {
            Screen::List(list) => list.icon,
            Screen::Dashboard(dash) => dash.icon,
            Screen::Settings(_) | Screen::Custom(_) => None,
        }
    }
}
impl From<DashboardScreen> for Screen {
    fn from(screen: DashboardScreen) -> Screen {
        Screen::Dashboard(screen)
    }
}

impl From<SettingsScreen> for Screen {
    fn from(screen: SettingsScreen) -> Screen {
        Screen::Settings(screen)
    }
}

impl From<ListScreen> for Screen {
    fn from(screen: ListScreen) -> Screen {
        Screen::List(screen)
    }
}