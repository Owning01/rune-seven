//! Preset «restaurant»: salón, pedidos, cocina y caja en una sola pantalla.
//!
//! Pensado para un restaurante chico en Windows 7 SP1 a 96 DPI:
//! - 12 mesas fijas en una grilla 4×3; cada una muestra número, sector, ítems y total.
//! - Pedido de la mesa seleccionada con «+» / «−» / «Quitar», subtotal por fila y total.
//! - Carta de 8 platos: un clic agrega uno, y abre la mesa si estaba libre.
//! - Cocina: los pedidos abiertos ordenados por hora de apertura; un clic marca listo.
//! - Caja: «Cobrar» libera la mesa y suma la venta al historial del día.
//!
//! Flujo de estados de una mesa:
//! Libre (agregar un plato) → Ocupada (Cerrar mesa) → PorCobrar (Cobrar) → Libre.
//! «Cerrar mesa» cierra el pedido para que no se sigan agregando platos y deja la mesa
//! esperando el cobro; «Cobrar» funciona también desde Ocupada.
//!
//! Teclado (lo cubre «el_teclado_...» en los tests):
//! «1»..«9» eligen mesa, las flechas recorren la grilla de 4 columnas, «Enter» agrega el
//! primer plato de la carta, «Supr» quita el último ítem, «F2» cobra y «Ctrl+D» cambia el
//! tema. «Enter» y las flechas se atienden antes que el foco de un botón, para que el salón
//! se maneje siempre igual.
//!
//! Persistencia: %APPDATA%\bodegon-rune\datos.cfg, un formato de líneas propio
//! (clave=valor con campos separados por «;»), sin serde. Se escribe a un temporal y se
//! renombra encima, y un archivo que no parsea cae al estado de fábrica y lo dice en la
//! barra de estado. El estado de fábrica trae cinco mesas abiertas de ejemplo (una por
//! cobrar) para que la pantalla se vea viva al primer arranque; vaciá «Datos::fabrica» para
//! arrancar en cero.
//!
//! Sin animaciones propias: el hover y el press son los del runtime, y no hay sombras ni
//! capas que cuesten en una PC de 2010 con render por software.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use rune::{
    Align, App, AppSpec, Color, Cx, El, Key, KeyEvent, PerfProfile, ScrollSpec, TextStyle, Tx,
    WindowOptions, col, el, row, text,
};
use rune_kit::{
    AppStorage, Badge, BadgeTone, Button, ButtonVariant, ControlSize, Divider, EmptyState, Kit, Kbd,
    StateColors, StatusBar, Switch, Win7Accent, WindowTitlebar, fmt_currency, fmt_number_es,
};

/// Carpeta de %APPDATA% donde vive datos.cfg.
const NOMBRE_APP: &str = "bodegon-rune";
/// Tamaño de la ventana. La app se puede achicar hasta MINIMO.
const WINDOW: (f32, f32) = (1024.0, 768.0);
/// Tamaño mínimo: abajo de 800×600 la grilla y la carta dejan de entrar.
const MINIMO: (f32, f32) = (800.0, 600.0);
/// Columnas de la grilla de mesas. 4 × 3 = 12 mesas.
const COLUMNAS: usize = 4;
/// Cantidad de mesas del salón.
const MESAS: usize = 12;

/// Acento del kit: cobalt, emerald, amber, crimson, slate, violet o teal.
/// new-win7-app.ps1 -Accent reescribe esta línea.
const ACCENT: Win7Accent = Win7Accent::Cobalt;

/// Un plato de la carta. Los precios están en pesos, sin centavos.
struct Plato {
    nombre: &'static str,
    precio: i64,
}

/// La carta fija: 8 platos, sin imágenes. El índice es el orden en que se guardan los ítems.
const CARTA: [Plato; 8] = [
    Plato { nombre: "Empanadas (3)", precio: 3600 },
    Plato { nombre: "Milanesa con papas", precio: 8900 },
    Plato { nombre: "Bife de chorizo", precio: 12500 },
    Plato { nombre: "Pasta del día", precio: 7400 },
    Plato { nombre: "Ensalada mixta", precio: 4500 },
    Plato { nombre: "Flan casero", precio: 3200 },
    Plato { nombre: "Café", precio: 1500 },
    Plato { nombre: "Gaseosa", precio: 2000 },
];

/// Sector del salón.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sector {
    Salon,
    Terraza,
}

impl Sector {
    fn nombre(self) -> &'static str {
        match self {
            Sector::Salon => "Salón",
            Sector::Terraza => "Terraza",
        }
    }
}

/// Estado de una mesa. PorCobrar es la mesa cerrada que espera la caja.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Estado {
    Libre,
    Ocupada,
    PorCobrar,
}

impl Estado {
    fn nombre(self) -> &'static str {
        match self {
            Estado::Libre => "Libre",
            Estado::Ocupada => "Ocupada",
            Estado::PorCobrar => "Por cobrar",
        }
    }

    /// El nombre que guarda datos.cfg.
    fn clave(self) -> &'static str {
        match self {
            Estado::Libre => "libre",
            Estado::Ocupada => "ocupada",
            Estado::PorCobrar => "cobrar",
        }
    }

    fn desde(texto: &str) -> Option<Estado> {
        match texto {
            "libre" => Some(Estado::Libre),
            "ocupada" => Some(Estado::Ocupada),
            "cobrar" => Some(Estado::PorCobrar),
            _ => None,
        }
    }
}

/// Planta fija del salón: capacidad y sector de cada mesa, en orden 1..12.
const PLANTA: [(u8, Sector); MESAS] = [
    (2, Sector::Salon), (4, Sector::Salon), (4, Sector::Salon), (6, Sector::Salon),
    (2, Sector::Salon), (4, Sector::Salon), (6, Sector::Salon), (8, Sector::Salon),
    (4, Sector::Terraza), (2, Sector::Terraza), (4, Sector::Terraza), (6, Sector::Terraza),
];

/// Una fila del pedido: el plato, cuántas unidades y el precio con el que se abrió.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ItemPedido {
    plato: usize,
    cantidad: u32,
    precio: i64,
}

impl ItemPedido {
    fn subtotal(&self) -> i64 {
        self.precio * i64::from(self.cantidad)
    }
}

/// El pedido abierto de una mesa.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Pedido {
    items: Vec<ItemPedido>,
    /// Minutos desde las 00:00 de la hora de apertura.
    abierto: u16,
    /// La cocina ya lo marcó listo.
    listo: bool,
}

impl Pedido {
    fn total(&self) -> i64 {
        self.items.iter().map(ItemPedido::subtotal).sum()
    }

    fn unidades(&self) -> u32 {
        self.items.iter().map(|item| item.cantidad).sum()
    }

    /// Suma una unidad del plato; si ya estaba en el pedido, sube la cantidad.
    fn agregar(&mut self, plato: usize) {
        match self.items.iter_mut().find(|item| item.plato == plato) {
            Some(item) => item.cantidad = item.cantidad.saturating_add(1),
            None => self.items.push(ItemPedido { plato, cantidad: 1, precio: precio_de(plato) }),
        }
        // Un plato nuevo vuelve a la cocina.
        self.listo = false;
    }
}

/// Mesa del salón. El pedido vive acá: una mesa libre no tiene pedido.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Mesa {
    numero: u32,
    capacidad: u8,
    sector: Sector,
    estado: Estado,
    pedido: Option<Pedido>,
}

/// Una venta del día, ya cobrada.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Venta {
    hora: u16,
    total: i64,
    unidades: u32,
}

/// Todo lo que se guarda en datos.cfg.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Datos {
    dark: bool,
    mesas: Vec<Mesa>,
    historial: Vec<Venta>,
}

/// El resultado de leer datos.cfg: datos, archivo ausente o archivo roto.
enum Carga {
    Datos(Datos),
    Nuevo,
    Corrupto,
}

fn precio_de(plato: usize) -> i64 {
    CARTA.get(plato).map_or(0, |p| p.precio)
}

/// «HH:MM» de un minuto del día.
fn hhmm(minuto: u16) -> String {
    format!("{:02}:{:02}", minuto / 60, minuto % 60)
}

/// «HH:MM» a minutos desde las 00:00.
fn minutos(texto: &str) -> Result<u16, ()> {
    let (hora, minuto) = texto.split_once(':').ok_or(())?;
    let hora: u16 = hora.parse().map_err(|_| ())?;
    let minuto: u16 = minuto.parse().map_err(|_| ())?;
    (hora < 24 && minuto < 60).then_some(hora * 60 + minuto).ok_or(())
}

/// Los pesos con el formato de la app: «$ 12.900».
fn fmt_precio(pesos: i64) -> String {
    fmt_currency(pesos as f64, "$", 0)
}

/// Hora local en minutos desde las 00:00. GetLocalTime de kernel32 ya aplica el horario de
/// verano, así que la cocina ordena con la hora real del equipo.
#[cfg(windows)]
fn ahora_min() -> u16 {
    // El orden y el tamaño de los campos son el SYSTEMTIME de Win32.
    #[repr(C)]
    struct TiempoSistema {
        _anio: u16,
        _mes: u16,
        _dia_semana: u16,
        _dia: u16,
        hora: u16,
        minuto: u16,
        _segundo: u16,
        _milisegundo: u16,
    }

    unsafe extern "system" {
        fn GetLocalTime(tiempo: *mut TiempoSistema);
    }

    let mut tiempo = TiempoSistema {
        _anio: 0, _mes: 0, _dia_semana: 0, _dia: 0, hora: 0, minuto: 0, _segundo: 0, _milisegundo: 0,
    };
    // SAFETY: GetLocalTime solo escribe el SYSTEMTIME de 16 bytes que le pasamos.
    unsafe { GetLocalTime(&mut tiempo) };
    (tiempo.hora % 24) * 60 + (tiempo.minuto % 60)
}

/// Fuera de Windows no hay hora local sin una dependencia extra: se usa UTC, que alcanza
/// para compilar y probar el preset en otra máquina.
#[cfg(not(windows))]
fn ahora_min() -> u16 {
    let segundos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    ((segundos / 60) % 1440) as u16
}

impl Datos {
    /// Las 12 mesas libres, con la planta de PLANTA.
    fn mesas() -> Vec<Mesa> {
        PLANTA
            .iter()
            .enumerate()
            .map(|(i, &(capacidad, sector))| Mesa {
                numero: i as u32 + 1,
                capacidad,
                sector,
                estado: Estado::Libre,
                pedido: None,
            })
            .collect()
    }

    /// Estado de fábrica: la planta vacía, cinco mesas abiertas de ejemplo (una por cobrar) y
    /// dos ventas.
    fn fabrica() -> Datos {
        let mut mesas = Datos::mesas();
        // (índice 0-based, estado, apertura, platos con cantidad, listo)
        let abiertas: [(usize, Estado, u16, [(usize, u32); 2], bool); 5] = [
            (1, Estado::Ocupada, 12 * 60 + 40, [(1, 1), (7, 2)], false),
            (4, Estado::Ocupada, 13 * 60 + 5, [(3, 2), (5, 1)], false),
            (7, Estado::Ocupada, 12 * 60 + 55, [(0, 3), (2, 2)], true),
            (9, Estado::Ocupada, 13 * 60 + 20, [(4, 1), (6, 2)], false),
            (11, Estado::PorCobrar, 12 * 60 + 20, [(2, 1), (7, 2)], true),
        ];
        for (indice, estado, abierto, platos, listo) in abiertas {
            let Some(mesa) = mesas.get_mut(indice) else { continue };
            mesa.estado = estado;
            mesa.pedido = Some(Pedido {
                items: platos
                    .into_iter()
                    .map(|(plato, cantidad)| ItemPedido { plato, cantidad, precio: precio_de(plato) })
                    .collect(),
                abierto,
                listo,
            });
        }
        Datos {
            dark: false,
            mesas,
            historial: vec![
                Venta { hora: 12 * 60 + 15, total: 8900, unidades: 2 },
                Venta { hora: 12 * 60 + 30, total: 5700, unidades: 1 },
            ],
        }
    }

    /// Serializa todo en líneas clave=valor, sin serde.
    fn a_texto(&self) -> String {
        let mut salida = String::with_capacity(1024);
        salida.push_str("resto=1\n");
        salida.push_str(if self.dark { "tema=oscuro\n" } else { "tema=claro\n" });
        for mesa in &self.mesas {
            match (&mesa.estado, &mesa.pedido) {
                (Estado::Ocupada | Estado::PorCobrar, Some(pedido)) => {
                    salida.push_str(&format!(
                        "mesa={};{};{};{}\n",
                        mesa.numero,
                        mesa.estado.clave(),
                        hhmm(pedido.abierto),
                        u8::from(pedido.listo)
                    ));
                    for item in &pedido.items {
                        salida.push_str(&format!(
                            "item={};{};{};{}\n",
                            mesa.numero, item.plato, item.cantidad, item.precio
                        ));
                    }
                }
                _ => salida.push_str(&format!("mesa={};libre\n", mesa.numero)),
            }
        }
        for venta in &self.historial {
            salida.push_str(&format!("hist={};{};{}\n", hhmm(venta.hora), venta.total, venta.unidades));
        }
        salida
    }

    /// Lee a_texto. Cualquier línea desconocida, campo de más o de menos, número fuera de
    /// rango o mesa sin sus 12 líneas hace fallar el archivo entero: es preferible volver a
    /// fábrica antes que mostrar un salón a medias.
    fn de_texto(texto: &str) -> Result<Datos, ()> {
        let mut lineas = texto
            .lines()
            .map(str::trim)
            .filter(|linea| !linea.is_empty() && !linea.starts_with('#'));
        if lineas.next() != Some("resto=1") {
            return Err(());
        }
        let mut dark = false;
        let mut mesas = Datos::mesas();
        let mut vistas = [false; MESAS];
        let mut historial = Vec::new();
        for linea in lineas {
            let (clave, valor) = linea.split_once('=').ok_or(())?;
            match clave {
                "tema" => {
                    dark = match valor {
                        "claro" => false,
                        "oscuro" => true,
                        _ => return Err(()),
                    }
                }
                "mesa" => {
                    let campos: Vec<&str> = valor.split(';').collect();
                    let numero = numero_mesa(campos.first().copied())?;
                    if vistas[numero - 1] {
                        return Err(());
                    }
                    vistas[numero - 1] = true;
                    let estado = Estado::desde(campos.get(1).copied().ok_or(())?).ok_or(())?;
                    let mesa = mesas.get_mut(numero - 1).ok_or(())?;
                    if estado == Estado::Libre {
                        if campos.len() != 2 {
                            return Err(());
                        }
                        mesa.estado = Estado::Libre;
                        continue;
                    }
                    if campos.len() != 4 {
                        return Err(());
                    }
                    let listo = match campos[3] {
                        "0" => false,
                        "1" => true,
                        _ => return Err(()),
                    };
                    mesa.estado = estado;
                    mesa.pedido = Some(Pedido { items: Vec::new(), abierto: minutos(campos[2])?, listo });
                }
                "item" => {
                    let campos: Vec<&str> = valor.split(';').collect();
                    if campos.len() != 4 {
                        return Err(());
                    }
                    let numero = numero_mesa(Some(campos[0]))?;
                    let plato: usize = campos[1].parse().map_err(|_| ())?;
                    let cantidad: u32 = campos[2].parse().map_err(|_| ())?;
                    let precio: i64 = campos[3].parse().map_err(|_| ())?;
                    if plato >= CARTA.len() || cantidad == 0 || cantidad > 999 || !(0..=10_000_000).contains(&precio) {
                        return Err(());
                    }
                    let pedido = mesas.get_mut(numero - 1).ok_or(())?.pedido.as_mut().ok_or(())?;
                    pedido.items.push(ItemPedido { plato, cantidad, precio });
                }
                "hist" => {
                    let campos: Vec<&str> = valor.split(';').collect();
                    if campos.len() != 3 {
                        return Err(());
                    }
                    let total: i64 = campos[1].parse().map_err(|_| ())?;
                    let unidades: u32 = campos[2].parse().map_err(|_| ())?;
                    if total < 0 || unidades == 0 {
                        return Err(());
                    }
                    historial.push(Venta { hora: minutos(campos[0])?, total, unidades });
                }
                _ => return Err(()),
            }
        }
        if vistas.iter().any(|vista| !vista) {
            return Err(());
        }
        for mesa in &mesas {
            match (&mesa.estado, &mesa.pedido) {
                (Estado::Libre, Some(_)) => return Err(()),
                (Estado::Ocupada | Estado::PorCobrar, None) => return Err(()),
                (_, Some(pedido)) if pedido.items.is_empty() => return Err(()),
                _ => {}
            }
        }
        Ok(Datos { dark, mesas, historial })
    }

    fn cargar_de(ruta: &Path) -> Carga {
        match fs::read_to_string(ruta) {
            Ok(texto) => match Datos::de_texto(&texto) {
                Ok(datos) => Carga::Datos(datos),
                Err(()) => Carga::Corrupto,
            },
            Err(error) if error.kind() == io::ErrorKind::NotFound => Carga::Nuevo,
            Err(_) => Carga::Corrupto,
        }
    }

    /// Escribe a un temporal, lo vuelca y lo renombra encima. En Windows 7 un antivirus o el
    /// indexador puede bloquear el rename; ahí se copia encima, que deja el mismo contenido.
    fn guardar_en(&self, ruta: &Path) -> io::Result<()> {
        if let Some(carpeta) = ruta.parent().filter(|carpeta| !carpeta.as_os_str().is_empty()) {
            fs::create_dir_all(carpeta)?;
        }
        let temporal = ruta_temporal(ruta);
        {
            let mut archivo = fs::File::create(&temporal)?;
            archivo.write_all(self.a_texto().as_bytes())?;
            // El volcado antes del rename es lo que evita dejar medio archivo en un corte.
            archivo.sync_all()?;
        }
        if fs::rename(&temporal, ruta).is_ok() {
            return Ok(());
        }
        let copiado = fs::copy(&temporal, ruta);
        let _ = fs::remove_file(&temporal);
        copiado.map(|_| ())
    }
}

/// datos.cfg pasa a datos.cfg.tmp, en la misma carpeta y volumen.
fn ruta_temporal(ruta: &Path) -> PathBuf {
    let mut nombre = ruta
        .file_name()
        .map(|nombre| nombre.to_os_string())
        .unwrap_or_else(|| "datos.cfg".into());
    nombre.push(".tmp");
    ruta.with_file_name(nombre)
}

fn numero_mesa(texto: Option<&str>) -> Result<usize, ()> {
    let numero: usize = texto.ok_or(())?.parse().map_err(|_| ())?;
    (1..=MESAS).contains(&numero).then_some(numero).ok_or(())
}

/// %APPDATA%\bodegon-rune\datos.cfg. AppStorage resuelve la carpeta (y el respaldo al
/// directorio actual si APPDATA no existe); el archivo es propio porque el formato de
/// prefs.cfg no admite claves repetidas como mesa=.
fn ruta_datos() -> PathBuf {
    let prefs = AppStorage::for_app(NOMBRE_APP);
    prefs.path().parent().map_or_else(|| PathBuf::from("datos.cfg"), |carpeta| carpeta.join("datos.cfg"))
}

/// Todo el estado de la ventana.
struct State {
    dark: bool,
    mesas: Vec<Mesa>,
    historial: Vec<Venta>,
    /// Índice 0-based de la mesa seleccionada.
    seleccion: usize,
    /// Última acción, error de disco o aviso de arranque. Es el texto de la barra de estado.
    aviso: String,
    /// None en las pruebas: así un clic no toca el %APPDATA% de la máquina.
    disco: Option<PathBuf>,
}

impl Default for State {
    fn default() -> State {
        let datos = Datos::fabrica();
        State {
            dark: datos.dark,
            mesas: datos.mesas,
            historial: datos.historial,
            seleccion: 1,
            aviso: "Primer arranque: datos de ejemplo".to_owned(),
            disco: None,
        }
    }
}

impl State {
    /// Arranca con datos.cfg. Si el archivo no parsea se usa el estado de fábrica y el motivo
    /// queda en la barra de estado.
    fn cargar() -> State {
        let ruta = ruta_datos();
        let carga = Datos::cargar_de(&ruta);
        State::desde_carga(carga, ruta)
    }

    /// El estado que deja una lectura de datos.cfg. Separado de cargar para poder probar la
    /// caída a fábrica sin tocar el %APPDATA% de la máquina.
    fn desde_carga(carga: Carga, ruta: PathBuf) -> State {
        match carga {
            Carga::Datos(datos) => State {
                dark: datos.dark,
                mesas: datos.mesas,
                historial: datos.historial,
                seleccion: 1,
                aviso: "Datos cargados de datos.cfg".to_owned(),
                disco: Some(ruta),
            },
            Carga::Nuevo => State {
                aviso: "Primer arranque: datos de ejemplo".to_owned(),
                disco: Some(ruta),
                ..State::default()
            },
            Carga::Corrupto => State {
                aviso: "datos.cfg ilegible: arranqué de fábrica".to_owned(),
                disco: Some(ruta),
                ..State::default()
            },
        }
    }

    /// Guarda el estado completo. Un error de escritura se ve en la barra de estado.
    fn guardar(&mut self) {
        let Some(ruta) = self.disco.clone() else { return };
        let datos = Datos { dark: self.dark, mesas: self.mesas.clone(), historial: self.historial.clone() };
        if datos.guardar_en(&ruta).is_err() {
            self.aviso = "No se pudo guardar datos.cfg".to_owned();
        }
    }

    fn recaudacion(&self) -> i64 {
        self.historial.iter().map(|venta| venta.total).sum()
    }

    fn seleccionar(&mut self, indice: usize) {
        if indice < self.mesas.len() {
            self.seleccion = indice;
        }
    }

    /// Recorre la grilla de 4 columnas como un cursor: dx y dy son -1, 0 o 1.
    fn mover(&mut self, dx: i32, dy: i32) {
        let columnas = COLUMNAS as i32;
        let filas = (MESAS / COLUMNAS) as i32;
        let columna = ((self.seleccion % COLUMNAS) as i32 + dx).clamp(0, columnas - 1);
        let fila = ((self.seleccion / COLUMNAS) as i32 + dy).clamp(0, filas - 1);
        self.seleccion = (fila * columnas + columna) as usize;
    }

    fn alternar_tema(&mut self) {
        self.dark = !self.dark;
        self.aviso = if self.dark { "Tema oscuro" } else { "Tema claro" }.to_owned();
        self.guardar();
    }

    /// Agrega un plato a la mesa. Si estaba libre, la abre con la hora de ahora.
    fn agregar(&mut self, indice: usize, plato: usize) {
        if plato >= CARTA.len() {
            return;
        }
        let ahora = ahora_min();
        let Some(mesa) = self.mesas.get_mut(indice) else { return };
        let numero = mesa.numero;
        if mesa.estado == Estado::PorCobrar {
            self.aviso = format!("Mesa {numero}: está por cobrar, no admite platos");
            return;
        }
        if mesa.pedido.is_none() {
            mesa.pedido = Some(Pedido { items: Vec::new(), abierto: ahora, listo: false });
        }
        mesa.estado = Estado::Ocupada;
        if let Some(pedido) = mesa.pedido.as_mut() {
            pedido.agregar(plato);
        }
        self.aviso = format!("Mesa {numero}: + {}", CARTA[plato].nombre);
        self.guardar();
    }

    /// Suma o resta una unidad de una fila. Si la fila queda en cero se va, y si el pedido
    /// queda vacío la mesa vuelve a libre.
    fn cambiar(&mut self, indice: usize, fila: usize, delta: i32) {
        let Some(mesa) = self.mesas.get_mut(indice) else { return };
        let numero = mesa.numero;
        if mesa.estado == Estado::PorCobrar {
            self.aviso = format!("Mesa {numero}: está por cobrar");
            return;
        }
        let (vacia, aviso) = {
            let Some(pedido) = mesa.pedido.as_mut() else { return };
            let Some(item) = pedido.items.get_mut(fila) else { return };
            let cantidad = if delta < 0 {
                item.cantidad.saturating_sub(1)
            } else {
                item.cantidad.saturating_add(1)
            };
            item.cantidad = cantidad;
            let nombre = CARTA.get(item.plato).map_or("Plato", |plato| plato.nombre);
            pedido.items.retain(|item| item.cantidad > 0);
            pedido.listo = false;
            (pedido.items.is_empty(), format!("Mesa {numero}: {cantidad} × {nombre}"))
        };
        if vacia {
            mesa.estado = Estado::Libre;
            mesa.pedido = None;
            self.aviso = format!("Mesa {numero} quedó libre");
        } else {
            self.aviso = aviso;
        }
        self.guardar();
    }

    /// Quita una fila entera del pedido.
    fn quitar(&mut self, indice: usize, fila: usize) {
        let Some(mesa) = self.mesas.get_mut(indice) else { return };
        let numero = mesa.numero;
        if mesa.estado == Estado::PorCobrar {
            self.aviso = format!("Mesa {numero}: está por cobrar");
            return;
        }
        let vacia = {
            let Some(pedido) = mesa.pedido.as_mut() else { return };
            if fila >= pedido.items.len() {
                return;
            }
            let quitado = pedido.items.remove(fila);
            let nombre = CARTA.get(quitado.plato).map_or("Plato", |plato| plato.nombre);
            pedido.listo = false;
            self.aviso = format!("Mesa {numero}: quité {nombre}");
            pedido.items.is_empty()
        };
        if vacia {
            mesa.estado = Estado::Libre;
            mesa.pedido = None;
            self.aviso = format!("Mesa {numero} quedó libre");
        }
        self.guardar();
    }

    /// Supr: saca la última fila del pedido.
    fn quitar_ultimo(&mut self, indice: usize) {
        let filas = self
            .mesas
            .get(indice)
            .and_then(|mesa| mesa.pedido.as_ref())
            .map_or(0, |pedido| pedido.items.len());
        if filas > 0 {
            self.quitar(indice, filas - 1);
        }
    }

    /// Cierra el pedido: la mesa pasa a PorCobrar y ya no acepta platos.
    fn cerrar(&mut self, indice: usize) {
        let Some(mesa) = self.mesas.get_mut(indice) else { return };
        let numero = mesa.numero;
        if mesa.estado != Estado::Ocupada {
            self.aviso = format!("Mesa {numero}: no hay un pedido abierto");
            return;
        }
        let total = mesa.pedido.as_ref().map_or(0, Pedido::total);
        mesa.estado = Estado::PorCobrar;
        self.aviso = format!("Mesa {numero} cerrada: {} por cobrar", fmt_precio(total));
        self.guardar();
    }

    /// Cobra la mesa: va al historial del día y queda libre.
    fn cobrar(&mut self, indice: usize) {
        let Some(mesa) = self.mesas.get_mut(indice) else { return };
        let numero = mesa.numero;
        let Some(pedido) = mesa.pedido.take() else {
            self.aviso = format!("Mesa {numero}: no hay nada para cobrar");
            return;
        };
        if pedido.items.is_empty() {
            mesa.estado = Estado::Libre;
            self.aviso = format!("Mesa {numero} quedó libre");
            self.guardar();
            return;
        }
        let total = pedido.total();
        let unidades = pedido.unidades();
        self.historial.push(Venta { hora: ahora_min(), total, unidades });
        mesa.estado = Estado::Libre;
        self.aviso = format!("Mesa {numero} cobrada: {}", fmt_precio(total));
        self.guardar();
    }

    /// La cocina marcó listo el pedido.
    fn marcar_listo(&mut self, indice: usize) {
        let Some(mesa) = self.mesas.get_mut(indice) else { return };
        let numero = mesa.numero;
        let Some(pedido) = mesa.pedido.as_mut() else { return };
        if pedido.listo {
            return;
        }
        pedido.listo = true;
        self.aviso = format!("Mesa {numero}: lista para servir");
        self.guardar();
    }
}

/// Teclas del salón. Se usa en AppSpec::on_key y en el on_key del root, así también llega
/// cuando un botón tiene el foco.
fn tecla(s: &mut State, ev: &KeyEvent, _: &mut Tx) -> bool {
    // Ctrl+D (Cmd+D) primero: ningún control con foco lo puede tapar.
    if ev.key == Key::Command('d') {
        s.alternar_tema();
        return true;
    }
    if ev.mods.cmd || ev.mods.ctrl || ev.mods.alt {
        return false;
    }
    match &ev.key {
        Key::Text(texto) => {
            let mut caracteres = texto.chars();
            match (caracteres.next(), caracteres.next()) {
                (Some(caracter), None) if caracter.is_ascii_digit() => {
                    let numero = caracter.to_digit(10).unwrap_or(0) as usize;
                    if (1..=9).contains(&numero) {
                        s.seleccionar(numero - 1);
                        return true;
                    }
                    false
                }
                _ => false,
            }
        }
        Key::Left => {
            s.mover(-1, 0);
            true
        }
        Key::Right => {
            s.mover(1, 0);
            true
        }
        Key::Up => {
            s.mover(0, -1);
            true
        }
        Key::Down => {
            s.mover(0, 1);
            true
        }
        Key::Enter => {
            let mesa = s.seleccion;
            s.agregar(mesa, 0);
            true
        }
        Key::Delete => {
            let mesa = s.seleccion;
            s.quitar_ultimo(mesa);
            true
        }
        Key::Function(2) => {
            let mesa = s.seleccion;
            s.cobrar(mesa);
            true
        }
        _ => false,
    }
}

/// Kit::modern con el acento de ACCENT: hue y chroma del esquema, luminosidad OKLCH
/// calibrada a WCAG AA por modo, así que cambiar de acento nunca rompe el contraste.
fn kit(dark: bool) -> Kit {
    Kit::modern_with_accent(dark, ACCENT)
}

/// Un paso de la escala del kit sobre el cuerpo, para los textos con jerarquía.
fn fuente(k: &Kit, factor: f32, medium: bool) -> TextStyle {
    let base = if medium { k.ty.body_medium } else { k.ty.body };
    TextStyle { size: base.size * factor, line_height: base.line_height * factor, ..base }
}

fn tono_estado(estado: Estado) -> BadgeTone {
    match estado {
        Estado::Libre => BadgeTone::Success,
        Estado::Ocupada => BadgeTone::Accent,
        Estado::PorCobrar => BadgeTone::Warning,
    }
}

fn colores_estado(estado: Estado, k: &Kit) -> StateColors {
    match estado {
        Estado::Libre => k.c.success,
        Estado::Ocupada => k.c.info,
        Estado::PorCobrar => k.c.warning,
    }
}

/// Una tarjeta de la grilla: número, sector, ítems y total, con el color del estado.
fn tarjeta_mesa(s: &State, k: &Kit, indice: usize) -> El {
    let c = &k.c;
    let mesa = &s.mesas[indice];
    let (fondo, borde) = match mesa.estado {
        Estado::Libre => (c.bg_base, c.border_weak),
        Estado::Ocupada => (c.info.bg, c.info.border),
        Estado::PorCobrar => (c.warning.bg, c.warning.border),
    };
    let (unidades, total) = mesa.pedido.as_ref().map_or((0, 0), |p| (p.unidades(), p.total()));
    let punto = match mesa.estado {
        Estado::Libre => c.success.icon,
        Estado::Ocupada => c.info.icon,
        Estado::PorCobrar => c.warning.icon,
    };

    let mut tarjeta = col()
        .key(format!("mesa-{}", mesa.numero))
        .role("button")
        .label(format!("Mesa {} · {} · {} ítems", mesa.numero, mesa.estado.nombre(), unidades))
        .help(format!("Mesa {} · {} · {} personas · {} ítems · {}", mesa.numero, mesa.sector.nombre(), mesa.capacidad, unidades, fmt_precio(total)))
        .h(84.0)
        .grow(1.0)
        .min_w(0.0)
        .px(5.0)
        .py(5.0)
        .gap(0.0)
        .radius(k.radius.md)
        .fill(fondo)
        .border(1.0, if k.sheen { borde } else { Color::TRANSPARENT })
        .hover(c.hover)
        .press(c.pressed)
        .focusable(true)
        .focus_ring(2.0, 2.0, c.border_focus)
        .on_press(move |st: &mut State| st.seleccionar(indice));
    if indice == s.seleccion {
        // Anillo de foco de la seleccionada, dibujado afuera y sin mover la grilla.
        tarjeta = tarjeta.outline(2.0, 1.0, c.border_focus);
    }
    tarjeta
        .child(
            row()
                .w_full()
                .gap(4.0)
                .center_y()
                .child(text(mesa.numero.to_string()).font(fuente(k, 1.15, true)).color(c.text_base).grow(1.0))
                .child(el().size(7.0, 7.0).radius(3.5).fill(punto)),
        )
        .child(text(mesa.sector.nombre()).font(k.ty.text_xsmall).color(c.text_muted).truncate())
        .child(text(format!("{unidades} ítems")).font(k.ty.text_xsmall).color(c.text_base).truncate())
        .child(if total > 0 {
            text(fmt_number_es(total)).font(k.ty.small_medium).color(c.text_base).truncate()
        } else {
            text("—").font(k.ty.small_medium).color(c.text_faint)
        })
}

/// Una fila de la cocina: mesa, hora, ítems y total. Un clic la marca lista.
fn fila_cocina(s: &State, k: &Kit, indice: usize) -> El {
    let c = &k.c;
    let mesa = &s.mesas[indice];
    let Some(pedido) = mesa.pedido.as_ref() else { return col() };
    let listo = pedido.listo;
    let (fondo, borde) = if listo { (c.layer_01, c.border_weak) } else { (c.bg_base, c.border_base) };

    let mut fila = row()
        .key(format!("cocina-{}", mesa.numero))
        .role(if listo { "listitem" } else { "button" })
        .label(if listo {
            format!("Mesa {} lista", mesa.numero)
        } else {
            format!("Mesa {} en preparación: marcar listo", mesa.numero)
        })
        .w_full()
        .h(40.0)
        .px(7.0)
        .gap(6.0)
        .center_y()
        .radius(k.radius.sm)
        .fill(fondo)
        .border(1.0, if k.sheen { borde } else { Color::TRANSPARENT });
    if !listo {
        fila = fila
            .hover(c.hover)
            .press(c.pressed)
            .focusable(true)
            .focus_ring(2.0, 2.0, c.border_focus)
            .help("Marcar listo")
            .on_press(move |st: &mut State| st.marcar_listo(indice));
    }
    fila.child(
        col()
            .grow(1.0)
            .min_w(0.0)
            .gap(0.0)
            .child(text(format!("Mesa {} · {}", mesa.numero, hhmm(pedido.abierto))).font(k.ty.small_medium).color(c.text_base).truncate())
            .child(text(format!("{} ítems · {}", pedido.unidades(), fmt_precio(pedido.total()))).font(k.ty.text_xsmall).color(c.text_muted).truncate()),
    )
    .child(Badge::new(if listo { "Listo" } else { "En preparación" }).tone(if listo { BadgeTone::Success } else { BadgeTone::Warning }).build(k))
}

/// Rail izquierdo: título, grilla 4×3 y cocina.
fn rail_mesas(s: &State, k: &Kit) -> El {
    let c = &k.c;
    let abiertas = s.mesas.iter().filter(|mesa| mesa.estado != Estado::Libre).count();

    let mut grilla = col().key("grilla").w_full().gap(6.0);
    for fila in 0..(MESAS / COLUMNAS) {
        let mut renglon = row().key(format!("fila-{fila}")).w_full().gap(6.0);
        for columna in 0..COLUMNAS {
            renglon = renglon.child(tarjeta_mesa(s, k, fila * COLUMNAS + columna));
        }
        grilla = grilla.child(renglon);
    }

    let mut abiertos: Vec<usize> = (0..s.mesas.len())
        .filter(|&indice| s.mesas[indice].estado == Estado::Ocupada)
        .collect();
    abiertos.sort_by_key(|&indice| s.mesas[indice].pedido.as_ref().map_or(0, |pedido| pedido.abierto));
    let pendientes = abiertos
        .iter()
        .filter(|&&indice| !s.mesas[indice].pedido.as_ref().is_some_and(|pedido| pedido.listo))
        .count();

    let mut lista = col().key("cocina-lista").w_full().gap(4.0);
    if abiertos.is_empty() {
        lista = lista.child(text("Sin pedidos abiertos").key("cocina-vacia").font(k.ty.small).color(c.text_faint).py(8.0));
    }
    for indice in abiertos {
        lista = lista.child(fila_cocina(s, k, indice));
    }

    col()
        .key("rail")
        .w(260.0)
        .min_h(0.0)
        .gap(8.0)
        .child(
            row()
                .key("mesas-titulo")
                .w_full()
                .gap(6.0)
                .center_y()
                .child(text("Mesas").font(k.ty.ui_medium).color(c.text_base).grow(1.0))
                .child(Badge::new(format!("{abiertas} abiertas")).tone(if abiertas > 0 { BadgeTone::Accent } else { BadgeTone::Neutral }).build(k).key("mesas-badge")),
        )
        .child(grilla)
        .child(
            col()
                .key("cocina")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .gap(6.0)
                .child(
                    row()
                        .key("cocina-titulo")
                        .w_full()
                        .gap(6.0)
                        .center_y()
                        .child(text("Cocina").font(k.ty.ui_medium).color(c.text_base).grow(1.0))
                        .child(Badge::new(format!("{pendientes} en cocina")).tone(if pendientes > 0 { BadgeTone::Warning } else { BadgeTone::Success }).build(k).key("cocina-badge")),
                )
                .child(col().key("cocina-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(lista)),
        )
}

/// Una fila del pedido: nombre y subtotal arriba; cantidad y acciones abajo.
fn fila_item(s: &State, k: &Kit, indice: usize, fila: usize, item: &ItemPedido) -> El {
    let c = &k.c;
    let cerrada = s.mesas[indice].estado == Estado::PorCobrar;
    let plato = CARTA.get(item.plato).map_or("Plato", |plato| plato.nombre);

    col()
        .key(format!("item-{fila}"))
        .w_full()
        .gap(2.0)
        .px(9.0)
        .py(6.0)
        .radius(k.radius.sm)
        .fill(if k.sheen { c.bg_base } else { c.layer_02 })
        .border(1.0, if k.sheen { c.border_weak } else { Color::TRANSPARENT })
        .child(
            row()
                .w_full()
                .gap(6.0)
                .center_y()
                .child(text(plato).font(k.ty.ui).color(c.text_base).grow(1.0).truncate())
                .child(text(fmt_precio(item.subtotal())).key(format!("subtotal-{fila}")).font(k.ty.mono).color(c.text_base)),
        )
        .child(
            row()
                .w_full()
                .gap(4.0)
                .center_y()
                .child(text(format!("{} c/u", fmt_precio(item.precio))).font(k.ty.text_xsmall).color(c.text_muted).grow(1.0).truncate())
                .child(Button::new("−").control_size(ControlSize::Small).disabled(cerrada).on_press(move |st: &mut State| st.cambiar(indice, fila, -1)).build(k).key(format!("menos-{fila}")))
                .child(text(item.cantidad.to_string()).key(format!("cant-{fila}")).font(k.ty.ui_medium).color(c.text_base).w(18.0).align(Align::Center))
                .child(Button::new("+").control_size(ControlSize::Small).disabled(cerrada).on_press(move |st: &mut State| st.cambiar(indice, fila, 1)).build(k).key(format!("mas-{fila}")))
                .child(
                    Button::new("Quitar")
                        .control_size(ControlSize::Small)
                        .variant(ButtonVariant::GhostMuted)
                        .disabled(cerrada)
                        .on_press(move |st: &mut State| st.quitar(indice, fila))
                        .build(k)
                        .key(format!("quitar-{fila}")),
                ),
        )
}

/// Centro: cabecera de la mesa, filas del pedido y total grande.
fn centro_pedido(s: &State, k: &Kit) -> El {
    let c = &k.c;
    let Some(mesa) = s.mesas.get(s.seleccion) else { return col().key("centro").grow(1.0) };

    let detalle = match &mesa.pedido {
        Some(pedido) => format!("{} · {} personas · {}", mesa.sector.nombre(), mesa.capacidad, hhmm(pedido.abierto)),
        None => format!("{} · {} personas", mesa.sector.nombre(), mesa.capacidad),
    };
    // El detalle va en su propia línea: a 800 el título y el badge ya ocupan el ancho.
    let cabecera = col()
        .key("centro-cabecera")
        .w_full()
        .gap(1.0)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(text(format!("Mesa {}", mesa.numero)).key("mesa-titulo").font(fuente(k, 1.5, true)).color(c.text_base))
                .child(Badge::new(mesa.estado.nombre()).tone(tono_estado(mesa.estado)).build(k).key("mesa-estado")),
        )
        .child(text(detalle).key("mesa-detalle").font(k.ty.small).color(c.text_muted).truncate());

    let cuerpo = match &mesa.pedido {
        Some(pedido) if !pedido.items.is_empty() => {
            let mut lista = col().key("items").w_full().gap(5.0);
            for (fila, item) in pedido.items.iter().enumerate() {
                lista = lista.child(fila_item(s, k, s.seleccion, fila, item));
            }
            col().key("items-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(lista)
        }
        _ => EmptyState::new(format!("Mesa {} libre", mesa.numero))
            .description("Elegí un plato de la carta para abrirla.")
            .build(k)
            .key("vacio"),
    };

    let mut centro = col().key("centro").grow(1.0).min_w(0.0).min_h(0.0).gap(8.0).child(cabecera).child(cuerpo);
    if let Some(pedido) = &mesa.pedido {
        let mut pie = col()
            .key("pie")
            .w_full()
            .gap(2.0)
            .child(Divider::horizontal().build(k))
            .child(
                row()
                    .w_full()
                    .center_y()
                    .gap(8.0)
                    .py(4.0)
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(0.0)
                            .child(text("Total").font(k.ty.small).color(c.text_muted))
                            .child(text(format!("{} ítems", pedido.unidades())).font(k.ty.text_xsmall).color(c.text_faint)),
                    )
                    .child(text(fmt_precio(pedido.total())).key("total-mesa").font(fuente(k, 1.9, true)).color(c.text_base).align(Align::End)),
            );
        if mesa.estado == Estado::PorCobrar {
            pie = pie.child(
                row()
                    .w_full()
                    .gap(6.0)
                    .center_y()
                    .child(Kbd::new("F2").build(k).key("kbd-cobrar"))
                    .child(text("Mesa cerrada: cobrala para liberarla").font(k.ty.text_xsmall).color(c.text_muted).truncate()),
            );
        }
        centro = centro.child(pie);
    }
    centro
}

/// Una fila de la carta. Un clic agrega el plato a la mesa seleccionada.
fn fila_plato(s: &State, k: &Kit, plato: usize, definicion: &Plato) -> El {
    let c = &k.c;
    let cerrada = s.mesas.get(s.seleccion).is_some_and(|mesa| mesa.estado == Estado::PorCobrar);
    let tinta = if cerrada { c.text_faint } else { c.text_base };

    let mut fila = row()
        .key(format!("plato-{plato}"))
        .role("button")
        .label(format!("Agregar {}", definicion.nombre))
        .help(format!("Agregar {} · {}", definicion.nombre, fmt_precio(definicion.precio)))
        .w_full()
        .h(30.0)
        .px(8.0)
        .gap(6.0)
        .center_y()
        .radius(k.radius.sm)
        .fill(if k.sheen { c.bg_base } else { c.layer_02 })
        .border(1.0, if k.sheen { c.border_weak } else { Color::TRANSPARENT });
    if !cerrada {
        fila = fila
            .hover(c.hover)
            .press(c.pressed)
            .focusable(true)
            .focus_ring(2.0, 2.0, c.border_focus)
            .on_press(move |st: &mut State| st.agregar(st.seleccion, plato));
    }
    fila.child(text(definicion.nombre).font(k.ty.small).color(tinta).grow(1.0).truncate())
        .child(text(fmt_precio(definicion.precio)).font(k.ty.text_xsmall).color(c.text_muted))
        .child(text("+").font(k.ty.small_medium).color(if cerrada { c.icon_faint } else { c.icon_accent }).w(10.0).align(Align::Center))
}

/// Rail derecho: carta, cobro y cierre.
fn carta_acciones(s: &State, k: &Kit) -> El {
    let c = &k.c;
    let estado = s.mesas.get(s.seleccion).map_or(Estado::Libre, |mesa| mesa.estado);
    let total = s.mesas.get(s.seleccion).and_then(|mesa| mesa.pedido.as_ref()).map_or(0, Pedido::total);
    let indice = s.seleccion;

    let mut carta = col().key("carta").w_full().grow(1.0).min_h(0.0).gap(3.0);
    for (plato, definicion) in CARTA.iter().enumerate() {
        carta = carta.child(fila_plato(s, k, plato, definicion));
    }

    col()
        .key("derecha")
        .w(214.0)
        .min_h(0.0)
        .gap(8.0)
        .child(
            row()
                .key("carta-titulo")
                .w_full()
                .gap(6.0)
                .center_y()
                .child(text("Carta").font(k.ty.ui_medium).color(c.text_base).grow(1.0))
                .child(Badge::new("8 platos").build(k).key("carta-badge")),
        )
        .child(carta)
        .child(Divider::horizontal().build(k))
        .child(
            Button::new("Cobrar")
                .variant(ButtonVariant::Accent)
                .control_size(ControlSize::Large)
                .shortcut("F2")
                .help(if total > 0 { format!("Cobrar {} y liberar la mesa", fmt_precio(total)) } else { "La mesa no tiene un pedido para cobrar".to_owned() })
                .disabled(total == 0)
                .on_press(move |st: &mut State| st.cobrar(indice))
                .build(k)
                .key("cobrar"),
        )
        .child(
            Button::new("Cerrar mesa")
                .control_size(ControlSize::Regular)
                .disabled(estado != Estado::Ocupada)
                .help("Pasa la mesa a por cobrar")
                .on_press(move |st: &mut State| st.cerrar(indice))
                .build(k)
                .key("cerrar"),
        )
        .child(
            row()
                .key("atajos")
                .w_full()
                .gap(5.0)
                .center_y()
                .child(Kbd::new("F2").build(k).key("kbd-f2"))
                .child(text("cobrar").font(k.ty.text_xsmall).color(c.text_faint))
                .child(Kbd::new("Ctrl+D").build(k).key("kbd-tema"))
                .child(text("tema").font(k.ty.text_xsmall).color(c.text_faint)),
        )
}

fn view(s: &State, _: &mut Cx<State>) -> El {
    let k = kit(s.dark);
    let c = &k.c;

    // El título reescribe la clave de su trailing, así que el switch viaja dos filas
    // adentro: el test y el árbol de accesibilidad lo encuentran como «tema».
    let tema = row().center_y().child(
        row()
            .key("tema")
            .center_y()
            .child(Switch::new(s.dark).label("Oscuro").on_toggle(|st: &mut State| st.alternar_tema()).build(&k)),
    );
    let barra = WindowTitlebar::new("Bodegón Rune")
        .subtitle("Salón · 12 mesas")
        .badge("12 mesas")
        .trailing(tema)
        .build_for::<State>(&k);

    let estado = s.mesas.get(s.seleccion).map_or(Estado::Libre, |mesa| mesa.estado);
    let numero = s.mesas.get(s.seleccion).map_or(0, |mesa| mesa.numero);
    let barra_estado = StatusBar::new()
        .left(s.aviso.clone())
        .badge(format!("Mesa {numero} · {}", estado.nombre()), colores_estado(estado, &k))
        .right(format!("Hoy: {} pedidos · {}", s.historial.len(), fmt_precio(s.recaudacion())))
        .build(&k)
        .key("status-bar");

    col()
        .key("root")
        .w_full()
        .h_full()
        .padding(12.0)
        .gap(8.0)
        .fill(c.page)
        .child(barra)
        .child(
            row()
                .key("cuerpo")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .gap(10.0)
                .child(rail_mesas(s, &k))
                .child(centro_pedido(s, &k))
                .child(carta_acciones(s, &k)),
        )
        .child(barra_estado)
        // El root atiende las teclas antes que el foco de un botón; AppSpec::on_key cubre el
        // caso en que no hay nada con foco.
        .on_key(tecla)
}

/// Escenas para capturas y CI: «--list-scenes», «--scene oscuro», «--scene cobrar».
fn escena_oscura(s: &mut State) {
    s.dark = true;
}

fn escena_cobrar(s: &mut State) {
    // Desde fábrica y sin guardar: la captura no depende del datos.cfg de la máquina
    // ni lo modifica.
    let datos = Datos::fabrica();
    s.mesas = datos.mesas;
    s.historial = datos.historial;
    s.seleccion = 1;
    if let Some(mesa) = s.mesas.get_mut(1) {
        mesa.estado = Estado::PorCobrar;
    }
    s.aviso = "Mesa 2 cerrada: por cobrar".to_owned();
}

fn main() {
    // Si este proceso es el relanzador de una actualizacion, espera al proceso viejo y
    // abre la app nueva. Devuelve enseguida en un arranque normal.
    rune_kit::handle_relaunch();
    let spec = AppSpec {
        min_size: Some(MINIMO),
        on_key: Some(tecla),
        scenes: &[("oscuro", escena_oscura), ("cobrar", escena_cobrar)],
        ..AppSpec::new("Bodegón Rune", WINDOW, State::cargar, view)
    };
    App::new(spec)
        .window_options(WindowOptions { borderless: true, ..Default::default() })
        .perf_profile(PerfProfile::Balanced)
        .run();
}

#[cfg(test)]
mod tests {
    use rune::{Env, Mods, Runtime};

    use super::*;

    fn runtime() -> Runtime<State> {
        let mut rt = Runtime::new(State::default(), view, WINDOW, Env::new(false, 1.0));
        rt.frame(0.0);
        rt
    }

    /// Un clic completo sobre el centro de key, y unos frames para que el layout se asiente
    /// y lo que acaba de montarse ya sea clickeable.
    fn tap(rt: &mut Runtime<State>, key: &str) {
        let [x, y, w, h] = rt.presented(key).unwrap_or_else(|| panic!("sin elemento {key}")).0;
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        rt.pointer_move(cx, cy);
        rt.pointer_down(cx, cy);
        rt.pointer_up(cx, cy);
        for _ in 0..6 {
            rt.frame(1.0 / 60.0);
        }
    }

    fn texto(rt: &Runtime<State>, key: &str) -> String {
        rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.text).unwrap_or_default()
    }

    fn etiqueta(rt: &Runtime<State>, key: &str) -> String {
        rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.label).unwrap_or_default()
    }

    #[test]
    fn monta_las_doce_mesas_la_carta_y_la_cocina() {
        let rt = runtime();
        let els = rt.elements();
        let existe = |key: String| els.iter().any(|e| e.key.as_deref() == Some(key.as_str()));
        for numero in 1..=12 {
            assert!(existe(format!("mesa-{numero}")), "falta la mesa {numero}");
        }
        for plato in 0..8 {
            assert!(existe(format!("plato-{plato}")), "falta el plato {plato}");
        }
        for mesa in [2, 5, 8, 10] {
            assert!(existe(format!("cocina-{mesa}")), "falta la mesa {mesa} en cocina");
        }
        for key in ["root", "rail", "cuerpo", "centro", "derecha", "status-bar", "cobrar", "cerrar", "tema"] {
            assert!(existe(key.to_owned()), "falta {key}");
        }
        assert_eq!(els.iter().find(|e| e.key.as_deref() == Some("status-bar")).map(|e| e.role), Some("status"));

        // Grilla 4×3 real: la mesa 4 está a la derecha de la 1 y la 5 abajo de la 1.
        let [x1, y1, ancho, alto] = rt.presented("mesa-1").map(|(r, _)| r).unwrap_or([0.0; 4]);
        let [x4, y4, ..] = rt.presented("mesa-4").map(|(r, _)| r).unwrap_or([0.0; 4]);
        let [x5, y5, ..] = rt.presented("mesa-5").map(|(r, _)| r).unwrap_or([0.0; 4]);
        assert!(x4 > x1 && (y4 - y1).abs() < 0.5, "la mesa 4 comparte fila con la 1");
        assert!(y5 > y1 && (x5 - x1).abs() < 0.5, "la mesa 5 está abajo de la 1");
        assert!(ancho > 40.0 && alto > 60.0, "la tarjeta mide {ancho}×{alto}");
        assert_eq!(rt.state.mesas.len(), 12);
    }

    #[test]
    fn elegir_una_mesa_ocupada_cambia_el_pedido_mostrado() {
        let mut rt = runtime();
        assert_eq!(texto(&rt, "mesa-titulo"), "Mesa 2");
        tap(&mut rt, "mesa-5");
        assert_eq!(rt.state.seleccion, 4);
        assert_eq!(texto(&rt, "mesa-titulo"), "Mesa 5");
        assert_eq!(texto(&rt, "total-mesa"), "$ 18.000");
        assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Pasta del día")), "el pedido de la mesa 5 muestra su pasta");
        assert_eq!(texto(&rt, "mesa-detalle"), "Salón · 2 personas · 13:05");
    }

    #[test]
    fn agregar_un_plato_a_una_mesa_libre_la_abre_y_suma() {
        let mut rt = runtime();
        tap(&mut rt, "mesa-1");
        assert_eq!(rt.state.seleccion, 0);
        assert_eq!(rt.state.mesas[0].estado, Estado::Libre);
        tap(&mut rt, "plato-0");
        assert_eq!(rt.state.mesas[0].estado, Estado::Ocupada);
        let pedido = rt.state.mesas[0].pedido.as_ref().expect("la mesa 1 quedó abierta");
        assert_eq!(pedido.total(), 3600);
        assert_eq!(pedido.unidades(), 1);
        assert_eq!(texto(&rt, "total-mesa"), "$ 3.600");
        assert_eq!(etiqueta(&rt, "mesa-estado"), "Ocupada");
    }

    #[test]
    fn mas_y_menos_cambian_la_cantidad_y_el_total_cuadra() {
        let mut rt = runtime();
        let antes = rt.state.mesas[1].pedido.as_ref().expect("pedido de la 2").total();
        let cantidad = rt.state.mesas[1].pedido.as_ref().expect("pedido de la 2").items[0].cantidad;

        tap(&mut rt, "mas-0");
        let pedido = rt.state.mesas[1].pedido.as_ref().expect("pedido de la 2");
        assert_eq!(pedido.items[0].cantidad, cantidad + 1);
        assert_eq!(pedido.total(), antes + 8900, "la milanesa suma 8.900");
        assert_eq!(texto(&rt, "total-mesa"), fmt_precio(antes + 8900));
        assert_eq!(texto(&rt, "subtotal-0"), fmt_precio(8900 * i64::from(cantidad + 1)));

        tap(&mut rt, "menos-0");
        let pedido = rt.state.mesas[1].pedido.as_ref().expect("pedido de la 2");
        assert_eq!(pedido.items[0].cantidad, cantidad);
        assert_eq!(pedido.total(), antes);
        let suma: i64 = pedido.items.iter().map(ItemPedido::subtotal).sum();
        assert_eq!(pedido.total(), suma, "el total es la suma de los subtotales");
        assert_eq!(texto(&rt, "total-mesa"), fmt_precio(suma));
    }

    #[test]
    fn cobrar_libera_la_mesa_y_suma_al_historial_del_dia() {
        let mut rt = runtime();
        let ventas = rt.state.historial.len();
        let recaudado = rt.state.recaudacion();
        let total = rt.state.mesas[1].pedido.as_ref().expect("pedido de la 2").total();

        tap(&mut rt, "cobrar");
        assert_eq!(rt.state.mesas[1].estado, Estado::Libre);
        assert!(rt.state.mesas[1].pedido.is_none());
        assert_eq!(rt.state.historial.len(), ventas + 1);
        assert_eq!(rt.state.recaudacion(), recaudado + total);
        assert_eq!(rt.state.historial.last().map(|venta| venta.total), Some(total));
        assert!(etiqueta(&rt, "status-bar").contains("Mesa 2 cobrada"), "{}", etiqueta(&rt, "status-bar"));
        assert_eq!(texto(&rt, "empty-title"), "Mesa 2 libre");
    }

    #[test]
    fn cerrar_mesa_la_deja_por_cobrar_sin_perder_el_pedido() {
        let mut rt = runtime();
        let total = rt.state.mesas[1].pedido.as_ref().expect("pedido de la 2").total();
        tap(&mut rt, "cerrar");
        assert_eq!(rt.state.mesas[1].estado, Estado::PorCobrar);
        assert_eq!(rt.state.mesas[1].pedido.as_ref().map(Pedido::total), Some(total));
        assert_eq!(etiqueta(&rt, "mesa-estado"), "Por cobrar");

        // Una mesa cerrada no acepta platos nuevos ni cambios de cantidad.
        let items = rt.state.mesas[1].pedido.as_ref().expect("pedido").items.clone();
        tap(&mut rt, "plato-1");
        tap(&mut rt, "mas-0");
        assert_eq!(rt.state.mesas[1].pedido.as_ref().expect("pedido").items, items);

        tap(&mut rt, "cobrar");
        assert_eq!(rt.state.mesas[1].estado, Estado::Libre);
    }

    /// Una tecla y el frame que corre su handler.
    fn pulsa(rt: &mut Runtime<State>, key: Key) {
        rt.key(KeyEvent { key, mods: Mods::default() });
        rt.frame(0.0);
    }

    #[test]
    fn la_cocina_marca_listo_un_pedido_con_un_clic() {
        let mut rt = runtime();
        assert!(!rt.state.mesas[1].pedido.as_ref().expect("pedido de la 2").listo);
        tap(&mut rt, "cocina-2");
        assert!(rt.state.mesas[1].pedido.as_ref().expect("pedido de la 2").listo);
        assert_eq!(etiqueta(&rt, "cocina-2"), "Mesa 2 lista");
        assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Listo")), "el badge cambia a Listo");
    }

    #[test]
    fn el_teclado_selecciona_mueve_agrega_quita_y_cobra() {
        let mut rt = runtime();
        rt.on_key = Some(tecla);

        pulsa(&mut rt, Key::Text("5".to_owned()));
        assert_eq!(rt.state.seleccion, 4);
        pulsa(&mut rt, Key::Right);
        assert_eq!(rt.state.seleccion, 5);
        pulsa(&mut rt, Key::Down);
        assert_eq!(rt.state.seleccion, 9, "baja una fila en la grilla de 4");
        pulsa(&mut rt, Key::Up);
        assert_eq!(rt.state.seleccion, 5);

        // Enter agrega el primer plato a la mesa 6, que estaba libre.
        pulsa(&mut rt, Key::Enter);
        assert_eq!(rt.state.mesas[5].estado, Estado::Ocupada);
        assert_eq!(rt.state.mesas[5].pedido.as_ref().map(Pedido::total), Some(3600));

        // Supr quita el último ítem; era el único, así que la mesa vuelve a libre.
        pulsa(&mut rt, Key::Delete);
        assert_eq!(rt.state.mesas[5].estado, Estado::Libre);

        // Con el foco en la fila de un plato, las teclas del salón siguen mandando: el
        // on_key del root corre antes que la navegación de foco.
        tap(&mut rt, "plato-0");
        assert_eq!(rt.state.mesas[5].estado, Estado::Ocupada);
        pulsa(&mut rt, Key::Text("7".to_owned()));
        assert_eq!(rt.state.seleccion, 6);

        // F2 cobra la mesa seleccionada: la 2.
        pulsa(&mut rt, Key::Text("2".to_owned()));
        let ventas = rt.state.historial.len();
        pulsa(&mut rt, Key::Function(2));
        assert_eq!(rt.state.mesas[1].estado, Estado::Libre);
        assert_eq!(rt.state.historial.len(), ventas + 1);

        // Ctrl+D alterna el tema.
        let oscuro = rt.state.dark;
        rt.key(KeyEvent { key: Key::Command('d'), mods: Mods { cmd: true, ..Mods::default() } });
        rt.frame(0.0);
        assert_ne!(rt.state.dark, oscuro);
    }

    #[test]
    fn los_datos_dan_la_misma_ida_y_vuelta_y_un_archivo_roto_cae_a_fabrica() {
        let ruta = std::env::temp_dir().join(format!("resto-{}-datos.cfg", std::process::id()));
        let mut datos = Datos::fabrica();
        datos.dark = true;
        datos.mesas[0].estado = Estado::Ocupada;
        datos.mesas[0].pedido = Some(Pedido {
            items: vec![ItemPedido { plato: 2, cantidad: 3, precio: precio_de(2) }],
            abierto: 10 * 60 + 25,
            listo: true,
        });
        datos.guardar_en(&ruta).expect("guarda datos.cfg");

        match Datos::cargar_de(&ruta) {
            Carga::Datos(leido) => assert_eq!(leido, datos, "guardado y leído son lo mismo"),
            _ => panic!("se esperaba leer los datos guardados"),
        }
        assert_eq!(Datos::de_texto(&datos.a_texto()).expect("parsea"), datos);

        std::fs::write(&ruta, "resto=1\nmesa=1;ocupada\n").expect("escribe un archivo a medias");
        assert!(matches!(Datos::cargar_de(&ruta), Carga::Corrupto));

        std::fs::write(&ruta, "cualquier cosa\n").expect("escribe basura");
        assert!(matches!(Datos::cargar_de(&ruta), Carga::Corrupto));

        // La app arranca de fábrica con el aviso en la barra de estado, sin tocar el disco.
        let estado = State::desde_carga(Carga::Corrupto, ruta.clone());
        assert_eq!(estado.mesas, Datos::fabrica().mesas);
        assert!(estado.aviso.contains("ilegible"), "{}", estado.aviso);
        assert!(estado.disco.is_some());

        let _ = std::fs::remove_file(&ruta);
        let _ = std::fs::remove_file(ruta_temporal(&ruta));
    }
}
