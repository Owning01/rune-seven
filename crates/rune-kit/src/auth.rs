//! Usuarios, PIN y roles para una app de mostrador.
//!
//! Guardar el PIN en claro es el error que evita este modulo. El campo
//! User::pin_hash guarda "sal_hex$digest_hex": una sal distinta por usuario y un
//! SHA-256 estirado 20 000 vueltas sobre "dominio | sal | PIN".
//!
//! Por que alcanza: el caso es un PIN de 4 digitos en una PC de local. El hash evita que
//! alguien lea el PIN mirando el archivo de usuarios, y el bloqueo de 30 s evita probar PINes
//! a teclon. No es criptografia: con acceso al archivo, un atacante puede probar los 10000
//! PINes en segundos. Un banco necesitaria Argon2id, tasa de intentos en servidor y secreto
//! fuera del archivo. Aqui no hay servidor, y eso se dice sin vueltas.
//!
//! El PIN por defecto 0000 es debil a proposito: seed_default lo crea sin validar y
//! set_pin lo rechaza como nuevo PIN. El primer arranque debe cambiarlo.

use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

const LOCK_ATTEMPTS: u32 = 5;
const LOCK_SECONDS: u64 = 30;

/// Tope de usuarios vigilados en la tabla de intentos. Sin tope, una app abierta toda la
/// jornada crece con cada nombre inventado que alguien pruebe.
const MAX_TRACKED: usize = 1024;
const STRETCH_ROUNDS: u32 = 20_000;
const DOMAIN: &[u8] = b"rune-auth-pin-v1";

/// Permisos de un usuario. Un Viewer solo mira; un Cashier no cierra caja.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    Admin,
    Manager,
    Cashier,
    Viewer,
}

impl Role {
    /// Puede crear y modificar datos.
    pub fn can_edit(&self) -> bool {
        matches!(self, Role::Admin | Role::Manager)
    }

    /// Puede borrar datos. Solo Admin.
    pub fn can_delete(&self) -> bool {
        matches!(self, Role::Admin)
    }

    /// Puede ver precios. Viewer no.
    pub fn can_see_prices(&self) -> bool {
        matches!(self, Role::Admin | Role::Manager | Role::Cashier)
    }

    /// Puede cerrar la caja del dia.
    pub fn can_close_cash(&self) -> bool {
        matches!(self, Role::Admin | Role::Manager)
    }

    /// Etiqueta para la interfaz en espanol.
    pub fn label_es(&self) -> &'static str {
        match self {
            Role::Admin => "Administrador",
            Role::Manager => "Encargado",
            Role::Cashier => "Cajero",
            Role::Viewer => "Observador",
        }
    }
}

/// Un usuario persistible. pin_hash contiene sal y digest, nunca el PIN.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct User {
    pub name: String,
    pub pin_hash: String,
    pub role: Role,
    pub active: bool,
}

/// Resultado de una operacion de autenticacion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthError {
    UnknownUser,
    WrongPin,
    Disabled,
    Locked { seconds_left: u32 },
    WeakPin,
    /// El nombre ya existe; add no pisa un usuario por accidente.
    DuplicateUser,
    /// Nombre vacio o con separadores de linea.
    InvalidName,
}

/// Estado de intentos de un usuario. No se persiste: se reinicia al arrancar.
#[derive(Clone, Copy, Debug, Default)]
struct Attempt {
    failed: u32,
    locked_until: u64,
}

/// Usuarios, sesion actual y bloqueos por PIN.
pub struct Auth {
    users: Vec<User>,
    attempts: HashMap<String, Attempt>,
    current: Option<String>,
    clock: Box<dyn Fn() -> u64>,
}

impl Default for Auth {
    fn default() -> Self {
        Self::new()
    }
}

impl Auth {
    /// Reloj del sistema, en segundos desde el epoch Unix.
    pub fn new() -> Auth {
        Auth::with_clock(system_seconds)
    }

    /// Reloj inyectado. Los tests avanzan el tiempo sin dormir.
    pub fn with_clock(clock: impl Fn() -> u64 + 'static) -> Auth {
        Auth {
            users: Vec::new(),
            attempts: HashMap::new(),
            current: None,
            clock: Box::new(clock),
        }
    }

    /// Crea el usuario admin con PIN 0000 si no existe.
    /// El PIN es debil a proposito; cambialo con set_pin en el primer arranque.
    pub fn seed_default(&mut self) {
        if self.users.iter().any(|u| u.name == "admin") {
            return;
        }
        self.users.push(User {
            name: "admin".to_owned(),
            pin_hash: hash_pin("0000", &new_salt("admin")),
            role: Role::Admin,
            active: true,
        });
    }

    /// Agrega un usuario. Rechaza PIN debil, nombre invalido y nombre repetido.
    pub fn add(&mut self, name: &str, pin: &str, role: Role) -> Result<(), AuthError> {
        check_name(name)?;
        check_pin(pin)?;
        if self.users.iter().any(|u| u.name == name) {
            return Err(AuthError::DuplicateUser);
        }
        self.users.push(User {
            name: name.to_owned(),
            pin_hash: hash_pin(pin, &new_salt(name)),
            role,
            active: true,
        });
        Ok(())
    }

    /// Verifica PIN, aplica el bloqueo y abre la sesion. Devuelve el rol.
    ///
    /// Un nombre que no existe cuesta lo mismo que un PIN equivocado y cuenta como intento.
    /// Antes respondia al instante y sin contar: el tiempo y la cantidad de pruebas decian
    /// que usuarios existen.
    pub fn login(&mut self, name: &str, pin: &str) -> Result<Role, AuthError> {
        let now = (self.clock)();
        if let Some(left) = self.remaining(name, now) {
            return Err(AuthError::Locked { seconds_left: left });
        }
        let found =
            self.users.iter().find(|u| u.name == name).map(|u| (u.pin_hash.clone(), u.role, u.active));
        let Some((stored, role, active)) = found else {
            dummy_verify(pin);
            self.record_failure(name, now);
            return Err(AuthError::UnknownUser);
        };
        if !active {
            return Err(AuthError::Disabled);
        }
        if verify_pin(pin, &stored) {
            self.attempts.remove(name);
            self.current = Some(name.to_owned());
            return Ok(role);
        }
        self.record_failure(name, now);
        Err(AuthError::WrongPin)
    }

    /// Cuenta un intento fallido y aplica el bloqueo.
    fn record_failure(&mut self, name: &str, now: u64) {
        if self.attempts.len() >= MAX_TRACKED && !self.attempts.contains_key(name) {
            self.attempts.retain(|_, attempt| attempt.locked_until > now || attempt.failed > 0);
            if self.attempts.len() >= MAX_TRACKED {
                self.attempts.clear();
            }
        }
        let attempt = self.attempts.entry(name.to_owned()).or_default();
        if attempt.locked_until != 0 && attempt.locked_until <= now {
            attempt.failed = 0;
            attempt.locked_until = 0;
        }
        attempt.failed += 1;
        if attempt.failed >= LOCK_ATTEMPTS {
            attempt.locked_until = now + LOCK_SECONDS;
            attempt.failed = 0;
        }
    }

    /// Usuario con sesion abierta, o None si no hay.
    pub fn current(&self) -> Option<&User> {
        let name = self.current.as_ref()?;
        self.users.iter().find(|u| u.name == *name)
    }

    /// Cierra la sesion. No borra usuarios ni bloqueos.
    pub fn logout(&mut self) {
        self.current = None;
    }

    /// Cambia el PIN con el anterior como prueba. Sal nueva, digest nuevo.
    ///
    /// Un PIN anterior equivocado cuenta como intento fallido: sin eso, esta pantalla era un
    /// oraculo para probar PINes sin bloqueo.
    pub fn set_pin(&mut self, name: &str, old: &str, new: &str) -> Result<(), AuthError> {
        check_pin(new)?;
        let now = (self.clock)();
        if let Some(left) = self.remaining(name, now) {
            return Err(AuthError::Locked { seconds_left: left });
        }
        let stored = match self.users.iter().find(|u| u.name == name) {
            Some(user) if !user.active => return Err(AuthError::Disabled),
            Some(user) => user.pin_hash.clone(),
            None => return Err(AuthError::UnknownUser),
        };
        if !verify_pin(old, &stored) {
            self.record_failure(name, now);
            return Err(AuthError::WrongPin);
        }
        self.attempts.remove(name);
        if let Some(user) = self.users.iter_mut().find(|u| u.name == name) {
            user.pin_hash = hash_pin(new, &new_salt(name));
        }
        Ok(())
    }

    /// Segundos que falta para desbloquear el PIN de name.
    /// None si el usuario no existe o no esta bloqueado.
    pub fn lockout_remaining(&self, name: &str) -> Option<u32> {
        self.remaining(name, (self.clock)())
    }

    /// Uno por usuario: nombre,sal,hash,rol,activo. Sin dependencias.
    /// nombre escapa la barra invertida, la coma y los saltos de linea; activo es 1 o 0.
    pub fn to_lines(&self) -> String {
        let mut out = String::new();
        for user in &self.users {
            let (salt, digest) = split_hash(&user.pin_hash);
            let line = format!(
                "{},{},{},{},{}",
                escape(&user.name),
                salt,
                digest,
                role_token(user.role),
                u8::from(user.active)
            );
            out.push_str(&line);
            out.push('\n');
        }
        out
    }

    /// Lee el formato de to_lines. Las lineas mal formadas se ignoran.
    /// Intentos y sesion no salen de aca: la sesion arranca cerrada y los bloqueos se
    /// restauran aparte con restore_lockouts.
    pub fn from_lines(lines: &str) -> Auth {
        let mut auth = Auth::with_clock(system_seconds);
        for line in lines.lines() {
            let Some(parts) = split_fields(line) else {
                continue;
            };
            if parts.len() != 5 {
                continue;
            }
            let Some(name) = unescape(&parts[0]) else {
                continue;
            };
            let Some(role) = role_from_token(&parts[3]) else {
                continue;
            };
            let active = parts[4] == "1";
            if parts[1].is_empty() || parts[2].is_empty() {
                continue;
            }
            let mut pin_hash = parts[1].clone();
            pin_hash.push('$');
            pin_hash.push_str(&parts[2]);
            auth.users.push(User { name, pin_hash, role, active });
        }
        auth
    }

    /// Escribe bloqueos y fallos para que sobrevivan al cierre. La sesion NO se guarda.
    ///
    /// El vencimiento va en segundos de reloj de pared para poder reconstruirlo en otro
    /// proceso; el bloqueo en curso usa el reloj monotono. Quien tenga acceso al equipo puede
    /// borrar el archivo: esto sube el costo de reiniciar la app para recuperar cinco
    /// intentos, no lo vuelve imposible.
    pub fn lockouts_to_lines(&self) -> String {
        let now_mono = (self.clock)();
        let now_epoch = epoch_seconds();
        let mut out = String::new();
        for (name, attempt) in &self.attempts {
            let deadline = if attempt.locked_until > now_mono {
                now_epoch.saturating_add(attempt.locked_until - now_mono)
            } else {
                0
            };
            if deadline == 0 && attempt.failed == 0 {
                continue;
            }
            out.push_str(&format!("{},{},{}\n", escape(name), deadline, attempt.failed));
        }
        out
    }

    /// Restaura lo que escribio lockouts_to_lines. Un vencimiento a mas de LOCK_SECONDS se
    /// recorta: un cambio de hora del sistema no debe bloquear un PIN para siempre.
    pub fn restore_lockouts(&mut self, lines: &str) {
        let now_mono = (self.clock)();
        let now_epoch = epoch_seconds();
        for line in lines.lines() {
            let Some(parts) = split_fields(line) else { continue };
            if parts.len() != 3 {
                continue;
            }
            let Some(name) = unescape(&parts[0]) else { continue };
            let Ok(deadline) = parts[1].parse::<u64>() else { continue };
            let Ok(failed) = parts[2].parse::<u32>() else { continue };
            let left = deadline.saturating_sub(now_epoch).min(LOCK_SECONDS);
            let locked_until = if left > 0 { now_mono.saturating_add(left) } else { 0 };
            if locked_until == 0 && failed == 0 {
                continue;
            }
            self.attempts.insert(name, Attempt { failed, locked_until });
        }
    }

    fn remaining(&self, name: &str, now: u64) -> Option<u32> {
        let attempt = self.attempts.get(name)?;
        let left = attempt.locked_until.saturating_sub(now);
        if left == 0 {
            None
        } else {
            Some(u32::try_from(left).unwrap_or(u32::MAX))
        }
    }
}

/// Segundos del reloj de pared. Solo se usa para guardar y restaurar bloqueos entre
/// procesos; el bloqueo en curso usa el reloj monotono.
#[allow(clippy::disallowed_methods)] // Guardar un bloqueo entre procesos necesita reloj de pared.
fn epoch_seconds() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Segundos monotonicos desde que arranco el proceso. No depende del reloj de pared:
/// un cambio de hora del sistema no altera un bloqueo. Los tests inyectan su reloj.
fn system_seconds() -> u64 {
    static ORIGIN: OnceLock<Instant> = OnceLock::new();
    ORIGIN.get_or_init(Instant::now).elapsed().as_secs()
}

fn check_name(name: &str) -> Result<(), AuthError> {
    if name.trim().is_empty()
        || name
            .chars()
            .any(|c| c.is_control() || c == ',' || c == '\\')
    {
        Err(AuthError::InvalidName)
    } else {
        Ok(())
    }
}

/// Al menos 4 digitos ASCII y no todos iguales.
fn check_pin(pin: &str) -> Result<(), AuthError> {
    let digits = pin.as_bytes();
    if digits.len() < 4
        || !digits.iter().all(|b| b.is_ascii_digit())
        || digits.iter().all(|b| *b == digits[0])
    {
        return Err(AuthError::WeakPin);
    }
    Ok(())
}

/// Deriva el digest del PIN: SHA-256 estirado sobre `dominio | sal | PIN`.
///
/// Por que SHA-256 y no un hash rapido: el archivo guarda la sal junto al digest, asi
/// que quien lo lea puede probar los 10 000 PIN de cuatro digitos. Con 20 000 vueltas
/// cada prueba cuesta 20 000 SHA-256, y la fuerza bruta deja de ser instantanea.
/// El estiramiento no convierte un PIN en un secreto fuerte: la defensa real contra el
/// teclado es el bloqueo a los 5 intentos; esto protege el archivo en reposo.
fn hash_pin(pin: &str, salt: &[u8; 8]) -> String {
    let mut seed = Vec::with_capacity(DOMAIN.len() + 9 + pin.len());
    seed.extend_from_slice(DOMAIN);
    seed.push(b'|');
    seed.extend_from_slice(salt);
    seed.push(b'|');
    seed.extend_from_slice(pin.as_bytes());
    let mut digest = crate::license::sha256(&seed);
    for _ in 0..STRETCH_ROUNDS {
        let mut round = [0u8; 40];
        round[..32].copy_from_slice(&digest);
        round[32..].copy_from_slice(salt);
        digest = crate::license::sha256(&round);
    }
    let mut out = hex(salt);
    out.push('$');
    out.push_str(&hex(&digest));
    out
}

/// Verifica contra un hash fijo: el camino "usuario inexistente" cuesta lo mismo que un PIN
/// equivocado, asi el tiempo de la respuesta no dice que nombres existen.
fn dummy_verify(pin: &str) {
    static DUMMY: OnceLock<String> = OnceLock::new();
    let stored = DUMMY.get_or_init(|| hash_pin("0000", &[0u8; 8]));
    let _ = verify_pin(pin, stored);
}

fn verify_pin(pin: &str, stored: &str) -> bool {
    let (salt_hex, _) = split_hash(stored);
    let Some(salt) = decode_hex(salt_hex) else {
        return false;
    };
    let salt: [u8; 8] = match salt.try_into() {
        Ok(s) => s,
        Err(_) => return false,
    };
    // La comparacion recorre siempre los mismos bytes: el tiempo no delata el prefijo.
    crate::license::eq_const_time(hash_pin(pin, &salt).as_bytes(), stored.as_bytes())
}

fn split_hash(stored: &str) -> (&str, &str) {
    match stored.split_once('$') {
        Some((salt, digest)) => (salt, digest),
        None => ("", ""),
    }
}

static SALT_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Sal de 8 bytes: reloj, PID, nombre y contador. Dos usuarios con el mismo PIN
/// no comparten digest.
fn new_salt(name: &str) -> [u8; 8] {
    let seed = system_seconds()
        .wrapping_mul(0x9e3779b97f4a7c15)
        ^ (std::process::id() as u64).wrapping_mul(0xbf58476d1ce4e5b9)
        ^ name_mix(name)
        ^ SALT_COUNTER
            .fetch_add(1, Ordering::Relaxed)
            .wrapping_mul(0x94d049bb133111eb);
    seed.to_le_bytes()
}

/// 64 bits del nombre, para que dos usuarios con el mismo reloj y PID no compartan sal.
fn name_mix(name: &str) -> u64 {
    let digest = crate::license::sha256(name.as_bytes());
    u64::from_le_bytes([
        digest[0], digest[1], digest[2], digest[3], digest[4], digest[5], digest[6], digest[7],
    ])
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn decode_hex(src: &str) -> Option<Vec<u8>> {
    if !src.len().is_multiple_of(2) {
        return None;
    }
    let bytes = src.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks(2) {
        let high = (pair[0] as char).to_digit(16)?;
        let low = (pair[1] as char).to_digit(16)?;
        out.push(u8::try_from(high * 16 + low).ok()?);
    }
    Some(out)
}

fn role_token(role: Role) -> &'static str {
    match role {
        Role::Admin => "admin",
        Role::Manager => "manager",
        Role::Cashier => "cashier",
        Role::Viewer => "viewer",
    }
}

fn role_from_token(token: &str) -> Option<Role> {
    match token {
        "admin" => Some(Role::Admin),
        "manager" => Some(Role::Manager),
        "cashier" => Some(Role::Cashier),
        "viewer" => Some(Role::Viewer),
        _ => None,
    }
}

fn escape(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    for c in src.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            ',' => out.push_str("\\,"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(c),
        }
    }
    out
}

fn unescape(src: &str) -> Option<String> {
    let mut out = String::with_capacity(src.len());
    let mut chars = src.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next()? {
            '\\' => out.push('\\'),
            ',' => out.push(','),
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            _ => return None,
        }
    }
    Some(out)
}

fn split_fields(line: &str) -> Option<Vec<String>> {
    let mut fields = Vec::new();
    let mut field = String::new();
    let mut escaped = false;
    for c in line.chars() {
        if escaped {
            field.push('\\');
            field.push(c);
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == ',' {
            fields.push(std::mem::take(&mut field));
        } else {
            field.push(c);
        }
    }
    if escaped {
        return None;
    }
    fields.push(field);
    Some(fields)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU64;

    /// Reloj de prueba: cada test tiene su propio contador, sin sleeps.
    fn auth_at(clock: &'static AtomicU64) -> Auth {
        Auth::with_clock(move || clock.load(Ordering::Relaxed))
    }

    impl Auth {
        fn clone_users(&self) -> Vec<User> {
            self.users.clone()
        }
    }

    #[test]
    fn login_correcto_e_incorrecto() {
        let clock = Box::leak(Box::new(AtomicU64::new(0)));
        let mut auth = auth_at(clock);
        auth.add("ana", "1234", Role::Cashier).unwrap();
        assert_eq!(auth.login("ana", "0000"), Err(AuthError::WrongPin));
        assert_eq!(auth.login("ana", "1234"), Ok(Role::Cashier));
        assert_eq!(auth.current().map(|u| u.name.as_str()), Some("ana"));
        assert_eq!(auth.login("nobody", "1234"), Err(AuthError::UnknownUser));
        auth.logout();
        assert!(auth.current().is_none());
    }

    #[test]
    fn usuario_deshabilitado_no_entra() {
        let clock = Box::leak(Box::new(AtomicU64::new(0)));
        let mut auth = auth_at(clock);
        auth.add("cerrado", "1234", Role::Viewer).unwrap();
        auth.users[0].active = false;
        assert_eq!(auth.login("cerrado", "1234"), Err(AuthError::Disabled));
        assert_eq!(auth.set_pin("cerrado", "1234", "5678"), Err(AuthError::Disabled));
    }

    #[test]
    fn bloqueo_a_los_cinco_intentos_y_liberacion_por_tiempo() {
        let clock = Box::leak(Box::new(AtomicU64::new(100)));
        let mut auth = auth_at(clock);
        auth.add("caja", "1234", Role::Cashier).unwrap();
        for _ in 0..4 {
            assert_eq!(auth.login("caja", "9999"), Err(AuthError::WrongPin));
        }
        assert_eq!(auth.lockout_remaining("caja"), None);
        assert_eq!(auth.login("caja", "9999"), Err(AuthError::WrongPin));
        assert_eq!(auth.lockout_remaining("caja"), Some(30));
        assert_eq!(
            auth.login("caja", "1234"),
            Err(AuthError::Locked { seconds_left: 30 })
        );

        clock.store(129, Ordering::Relaxed);
        assert_eq!(auth.lockout_remaining("caja"), Some(1));
        clock.store(130, Ordering::Relaxed);
        assert_eq!(auth.lockout_remaining("caja"), None);
        assert_eq!(auth.login("caja", "1234"), Ok(Role::Cashier));
        assert_eq!(auth.lockout_remaining("caja"), None);
    }

    #[test]
    fn cambio_de_pin() {
        let clock = Box::leak(Box::new(AtomicU64::new(0)));
        let mut auth = auth_at(clock);
        auth.add("ana", "1234", Role::Manager).unwrap();
        let old_hash = auth.users[0].pin_hash.clone();
        assert_eq!(auth.set_pin("ana", "0000", "5678"), Err(AuthError::WrongPin));
        assert_eq!(auth.set_pin("ana", "1234", "5678"), Ok(()));
        assert_ne!(auth.users[0].pin_hash, old_hash);
        assert_eq!(auth.login("ana", "1234"), Err(AuthError::WrongPin));
        assert_eq!(auth.login("ana", "5678"), Ok(Role::Manager));
        assert_eq!(auth.set_pin("nobody", "1234", "5678"), Err(AuthError::UnknownUser));
    }

    #[test]
    fn pin_debil_rechazado_y_default_semilla() {
        let clock = Box::leak(Box::new(AtomicU64::new(0)));
        let mut auth = auth_at(clock);
        for weak in ["1", "12", "123", "0000", "1111", "12a4", ""] {
            assert_eq!(auth.add("u", weak, Role::Viewer), Err(AuthError::WeakPin));
        }
        auth.seed_default();
        assert_eq!(auth.login("admin", "0000"), Ok(Role::Admin));
        assert_eq!(auth.set_pin("admin", "0000", "2222"), Err(AuthError::WeakPin));
        assert_eq!(auth.set_pin("admin", "0000", "4821"), Ok(()));
        assert_eq!(auth.login("admin", "0000"), Err(AuthError::WrongPin));
        assert_eq!(auth.login("admin", "4821"), Ok(Role::Admin));
        assert_eq!(auth.add("admin", "1234", Role::Viewer), Err(AuthError::DuplicateUser));
        assert_eq!(auth.add("a,b", "1234", Role::Viewer), Err(AuthError::InvalidName));
    }

    #[test]
    fn ida_y_vuelta_de_lineas() {
        let clock = Box::leak(Box::new(AtomicU64::new(0)));
        let mut auth = auth_at(clock);
        auth.add("ana", "1234", Role::Manager).unwrap();
        auth.add("caja 1", "5678", Role::Cashier).unwrap();
        let mut disabled = auth.clone_users();
        assert!(auth.login("ana", "1234").is_ok());
        let lines = auth.to_lines();
        assert_eq!(lines.lines().count(), 2);
        let restored = Auth::from_lines(&lines);
        assert_eq!(restored.to_lines(), lines);
        assert_eq!(restored.users.len(), 2);
        assert!(restored.current().is_none());
        assert_eq!(restored.lockout_remaining("ana"), None);
        disabled[1].active = false;
        let mut auth2 = auth_at(clock);
        auth2.users = disabled;
        assert_eq!(auth2.login("caja 1", "5678"), Err(AuthError::Disabled));
    }

    #[test]
    fn escape_de_nombre_con_coma() {
        let clock = Box::leak(Box::new(AtomicU64::new(0)));
        let mut auth = auth_at(clock);
        // El nombre con coma no se puede agregar por la API; se construye para probar
        // que el formato propio aguanta separadores escapados.
        auth.users.push(User {
            name: "apellido, nombre".to_owned(),
            pin_hash: hash_pin("1234", &new_salt("x")),
            role: Role::Viewer,
            active: true,
        });
        let lines = auth.to_lines();
        let mut restored = Auth::from_lines(&lines);
        assert_eq!(restored.users[0].name, "apellido, nombre");
        assert_eq!(restored.login("apellido, nombre", "1234"), Ok(Role::Viewer));
    }

    #[test]
    fn permisos_por_rol() {
        let cases = [
            (Role::Admin, true, true, true, true, "Administrador"),
            (Role::Manager, true, false, true, true, "Encargado"),
            (Role::Cashier, false, false, true, false, "Cajero"),
            (Role::Viewer, false, false, false, false, "Observador"),
        ];
        for (role, edit, delete, prices, cash, label) in cases {
            assert_eq!(role.can_edit(), edit, "{role:?}");
            assert_eq!(role.can_delete(), delete, "{role:?}");
            assert_eq!(role.can_see_prices(), prices, "{role:?}");
            assert_eq!(role.can_close_cash(), cash, "{role:?}");
            assert_eq!(role.label_es(), label);
        }
    }

        #[test]
    fn nombre_inexistente_cuenta_como_intento() {
        let clock = Box::leak(Box::new(AtomicU64::new(0)));
        let mut auth = auth_at(clock);
        auth.add("ana", "1234", Role::Cashier).unwrap();
        for _ in 0..LOCK_ATTEMPTS {
            assert_eq!(auth.login("fantasma", "9999"), Err(AuthError::UnknownUser));
        }
        assert_eq!(auth.lockout_remaining("fantasma"), Some(30));
        assert_eq!(
            auth.login("fantasma", "9999"),
            Err(AuthError::Locked { seconds_left: 30 }),
            "un nombre inventado no da intentos infinitos"
        );
    }

    #[test]
    fn pin_viejo_malo_tambien_bloquea() {
        let clock = Box::leak(Box::new(AtomicU64::new(0)));
        let mut auth = auth_at(clock);
        auth.add("ana", "1234", Role::Manager).unwrap();
        for _ in 0..LOCK_ATTEMPTS {
            assert_eq!(auth.set_pin("ana", "9999", "5678"), Err(AuthError::WrongPin));
        }
        assert_eq!(
            auth.set_pin("ana", "1234", "5678"),
            Err(AuthError::Locked { seconds_left: 30 }),
            "la pantalla de cambio de PIN no puede probar sin bloqueo"
        );
    }

    #[test]
    fn bloqueos_sobreviven_al_cierre() {
        let clock = Box::leak(Box::new(AtomicU64::new(100)));
        let mut auth = auth_at(clock);
        auth.add("caja", "1234", Role::Cashier).unwrap();
        for _ in 0..LOCK_ATTEMPTS {
            assert_eq!(auth.login("caja", "9999"), Err(AuthError::WrongPin));
        }
        let saved = auth.lockouts_to_lines();
        assert!(saved.contains("caja"), "{saved:?}");

        let mut reiniciada = auth_at(clock);
        reiniciada.add("caja", "1234", Role::Cashier).unwrap();
        assert_eq!(reiniciada.lockout_remaining("caja"), None, "sin restaurar no hay bloqueo");
        reiniciada.restore_lockouts(&saved);
        assert!(reiniciada.lockout_remaining("caja").is_some_and(|left| left > 0));
        assert!(reiniciada.login("caja", "1234").is_err(), "el bloqueo restaurado frena el PIN correcto");
    }

    #[test]
    fn lockouts_no_restauran_vencimientos_absurdos() {
        let clock = Box::leak(Box::new(AtomicU64::new(0)));
        let mut auth = auth_at(clock);
        auth.restore_lockouts("caja,99999999999,0\n");
        assert_eq!(auth.lockout_remaining("caja"), Some(LOCK_SECONDS as u32), "se recorta al tope");
    }
#[test]
    fn hash_tiene_sal_y_no_guarda_el_pin() {
        let salt_a = new_salt("ana");
        let salt_b = new_salt("ana");
        assert_ne!(salt_a, salt_b);
        let a = hash_pin("1234", &salt_a);
        let b = hash_pin("1234", &salt_b);
        assert_ne!(a, b);
        assert!(!a.contains("1234"));
        assert!(verify_pin("1234", &a));
        assert!(!verify_pin("4321", &a));
    }
}
