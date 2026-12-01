//! Licencias offline: SHA-256 y HMAC propios, sin dependencias.
//!
//! La firma cubre usuario, maquina, vencimiento y edicion. check valida la firma,
//! la maquina y la fecha con un reloj inyectado por el llamador.
//!
//! Alcance real: la clave es compartida, asi que viaja dentro del exe —la app tiene que
//! verificar sin red— y quien abra el binario con un editor hexadecimal la extrae. HMAC
//! frena la copia casual y el cambio de la fecha a mano; no frena a quien quiere emitir sus
//! propias licencias. Para eso hace falta firma asimetrica con la clave publica en el exe.

use std::fmt;

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98,
    0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786,
    0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8,
    0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13,
    0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819,
    0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a,
    0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
    0xc67178f2,
];

const HEX: &[u8; 16] = b"0123456789abcdef";

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

fn compress(state: &mut [u32; 8], chunk: &[u8]) {
    let mut w = [0u32; 64];
    for (i, slot) in w.iter_mut().enumerate().take(16) {
        let j = i * 4;
        *slot = ((chunk[j] as u32) << 24)
            | ((chunk[j + 1] as u32) << 16)
            | ((chunk[j + 2] as u32) << 8)
            | (chunk[j + 3] as u32);
    }
    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
    for i in 0..64 {
        if i >= 16 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let big_s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
        let choose = (e & f) ^ ((!e) & g);
        let t1 = h.wrapping_add(big_s1).wrapping_add(choose).wrapping_add(K[i]).wrapping_add(w[i]);
        let big_s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
        let majority = (a & b) ^ (a & c) ^ (b & c);
        let t2 = big_s0.wrapping_add(majority);
        h = g;
        g = f;
        f = e;
        e = d.wrapping_add(t1);
        d = c;
        c = b;
        b = a;
        a = t1.wrapping_add(t2);
    }
    state[0] = state[0].wrapping_add(a);
    state[1] = state[1].wrapping_add(b);
    state[2] = state[2].wrapping_add(c);
    state[3] = state[3].wrapping_add(d);
    state[4] = state[4].wrapping_add(e);
    state[5] = state[5].wrapping_add(f);
    state[6] = state[6].wrapping_add(g);
    state[7] = state[7].wrapping_add(h);
}

pub(crate) fn sha256(bytes: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher.finish()
}

/// SHA-256 incremental: hashea un archivo por bloques sin cargarlo entero en memoria.
///
/// `update` acepta cualquier corte; el estado se guarda entre llamadas. Un exe de 8 MB se
/// verifica con un buffer de 64 KB y 128 compresiones, sin reservar los 8 MB.
#[derive(Clone)]
pub struct Sha256 {
    state: [u32; 8],
    buffer: [u8; 64],
    filled: usize,
    len: u64,
}

impl Default for Sha256 {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha256 {
    /// Estado inicial del SHA-256 (constantes de la FIPS 180-4).
    pub fn new() -> Sha256 {
        Sha256 {
            state: [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19],
            buffer: [0; 64],
            filled: 0,
            len: 0,
        }
    }

    /// Agrega bytes al hash. Se puede llamar las veces que haga falta.
    pub fn update(&mut self, mut bytes: &[u8]) {
        self.len = self.len.wrapping_add(bytes.len() as u64);
        if self.filled > 0 {
            let take = (64 - self.filled).min(bytes.len());
            self.buffer[self.filled..self.filled + take].copy_from_slice(&bytes[..take]);
            self.filled += take;
            bytes = &bytes[take..];
            if self.filled == 64 {
                compress(&mut self.state, &self.buffer);
                self.filled = 0;
            }
        }
        let (chunks, rest) = bytes.as_chunks::<64>();
        for chunk in chunks {
            compress(&mut self.state, chunk);
        }
        if !rest.is_empty() {
            self.buffer[..rest.len()].copy_from_slice(rest);
            self.filled = rest.len();
        }
    }

    /// Cierra el hash y devuelve los 32 bytes.
    pub fn finish(mut self) -> [u8; 32] {
        let bit_len = self.len.wrapping_mul(8);
        self.buffer[self.filled] = 0x80;
        self.filled += 1;
        if self.filled > 56 {
            self.buffer[self.filled..].fill(0);
            compress(&mut self.state, &self.buffer);
            self.filled = 0;
        }
        self.buffer[self.filled..56].fill(0);
        self.buffer[56..64].copy_from_slice(&bit_len.to_be_bytes());
        compress(&mut self.state, &self.buffer);
        let mut out = [0u8; 32];
        for (i, word) in self.state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        out
    }

    /// Cierra el hash en hexadecimal minusculo.
    pub fn finish_hex(self) -> String {
        hex(&self.finish())
    }
}

/// SHA-256 de un archivo, leido por bloques de 64 KB. Devuelve el hexadecimal minusculo.
pub fn sha256_file(path: impl AsRef<std::path::Path>) -> std::io::Result<String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            return Ok(hasher.finish_hex());
        }
        hasher.update(&buffer[..read]);
    }
}

/// SHA-256 en hexadecimal minusculo. Sin dependencias.
pub fn sha256_hex(bytes: &[u8]) -> String {
    hex(&sha256(bytes))
}

fn hmac(secret: &[u8], data: &[u8]) -> [u8; 32] {
    let long_key = if secret.len() > 64 { Some(sha256(secret)) } else { None };
    let key: &[u8] = match &long_key {
        Some(digest) => digest.as_slice(),
        None => secret,
    };
    let mut key_block = [0u8; 64];
    for (i, byte) in key.iter().enumerate() {
        key_block[i] = *byte;
    }
    let mut ipad = [0u8; 64];
    let mut opad = [0u8; 64];
    for i in 0..64 {
        let byte = key_block[i];
        ipad[i] = byte ^ 0x36;
        opad[i] = byte ^ 0x5c;
    }
    let mut inner = Vec::with_capacity(64 + data.len());
    inner.extend_from_slice(&ipad);
    inner.extend_from_slice(data);
    let inner_hash = sha256(&inner);
    let mut outer = Vec::with_capacity(96);
    outer.extend_from_slice(&opad);
    outer.extend_from_slice(&inner_hash);
    sha256(&outer)
}

/// Compara dos secuencias sin salir antes: recorre la longitud mayor y acumula XOR.
pub(crate) fn eq_const_time(a: &[u8], b: &[u8]) -> bool {
    let mut diff = 0u8;
    for i in 0..a.len().max(b.len()) {
        diff |= *a.get(i).unwrap_or(&0) ^ *b.get(i).unwrap_or(&0);
    }
    diff == 0 && a.len() == b.len()
}

/// HMAC-SHA256 del payload con secret, en hexadecimal minusculo.
pub fn sign(payload: &str, secret: &str) -> String {
    hex(&hmac(secret.as_bytes(), payload.as_bytes()))
}

/// Verifica la firma con comparacion en tiempo constante.
pub fn verify(payload: &str, signature: &str, secret: &str) -> bool {
    eq_const_time(sign(payload, secret).as_bytes(), signature.as_bytes())
}

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "C" {
    fn GetSystemWindowsDirectoryW(lp_buffer: *mut u16, size: u32) -> u32;
    fn GetVolumeInformationW(
        lp_root_path_name: *const u16,
        lp_volume_name_buffer: *mut u16,
        n_volume_name_size: u32,
        lp_volume_serial_number: *mut u32,
        lp_maximum_component_length: *mut u32,
        lp_file_system_flags: *mut u32,
        lp_file_system_name_buffer: *mut u16,
        n_file_system_name_size: u32,
    ) -> i32;
}

fn machine_name() -> Option<String> {
    std::env::var_os("COMPUTERNAME").and_then(|value| value.into_string().ok()).filter(|name| !name.is_empty())
}

#[cfg(windows)]
fn system_volume_serial() -> Option<u32> {
    let mut dir = [0u16; 260];
    // SAFETY: el buffer tiene 260 unidades y se pasa su longitud real.
    let len = unsafe { GetSystemWindowsDirectoryW(dir.as_mut_ptr(), dir.len() as u32) };
    if len == 0 || len as usize >= dir.len() {
        return None;
    }
    let path = String::from_utf16_lossy(&dir[..len as usize]);
    let mut chars = path.chars();
    let drive = chars.next()?;
    if chars.next()? != ':' || !drive.is_ascii_alphabetic() {
        return None;
    }
    let root: Vec<u16> = format!("{}:\\", drive).encode_utf16().chain(std::iter::once(0)).collect();
    let mut serial = 0u32;
    // SAFETY: root termina en cero; los parametros de salida no usados son nulos y
    // serial es un puntero valido a una variable local.
    let ok = unsafe {
        GetVolumeInformationW(
            root.as_ptr(),
            std::ptr::null_mut(),
            0,
            &mut serial,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            0,
        )
    };
    if ok == 0 { None } else { Some(serial) }
}

#[cfg(not(windows))]
fn system_volume_serial() -> Option<u32> {
    None
}

/// Identificador corto del equipo: COMPUTERNAME mas el volumen del sistema.
/// Si no hay volumen, usa solo el nombre. Nunca falla.
pub fn machine_id() -> String {
    let name = machine_name();
    let mut source = String::new();
    if let Some(name) = &name {
        source.push_str(name);
    }
    if let Some(serial) = system_volume_serial() {
        if !source.is_empty() {
            source.push(':');
        }
        source.push_str(&serial.to_string());
    }
    if source.is_empty() {
        return String::new();
    }
    sha256_hex(source.as_bytes())[..12].to_owned()
}

/// Datos que cubre la firma de una licencia.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct License {
    pub user: String,
    pub machine: String,
    pub expires: i64,
    pub edition: String,
}

impl License {
    /// Serializacion canonica que se firma con sign.
    pub fn payload(&self) -> String {
        format!("{}\n{}\n{}\n{}", self.user, self.machine, self.expires, self.edition)
    }
}

/// Motivo por el que una licencia no es valida.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LicenseError {
    BadSignature,
    Expired { days_ago: i64 },
    WrongMachine,
}

impl fmt::Display for LicenseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LicenseError::BadSignature => f.write_str("firma de licencia no válida"),
            LicenseError::Expired { days_ago } => {
                let unit = if *days_ago == 1 { "día" } else { "días" };
                write!(f, "licencia vencida hace {days_ago} {unit}")
            }
            LicenseError::WrongMachine => f.write_str("la licencia corresponde a otro equipo"),
        }
    }
}

impl std::error::Error for LicenseError {}

/// Valida firma, maquina y vencimiento. expires y now son segundos Unix.
pub fn check(license: &License, signature: &str, secret: &str, now: i64) -> Result<(), LicenseError> {
    if !verify(&license.payload(), signature, secret) {
        return Err(LicenseError::BadSignature);
    }
    if license.machine != machine_id() {
        return Err(LicenseError::WrongMachine);
    }
    if license.expires < now {
        // El contrato publico dice cuantos dias pasaron desde el vencimiento, siempre >= 1:
        // una licencia que vencio hace una hora ya esta vencida hace un dia.
        let days_ago = now.saturating_sub(license.expires).div_euclid(86_400).max(1);
        return Err(LicenseError::Expired { days_ago });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vectores_nist_de_sha256() {
        assert_eq!(sha256_hex(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn hmac_contra_vectores_conocidos() {
        // RFC 4231, caso 2.
        assert_eq!(
            sign("what do ya want for nothing?", "Jefe"),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        // Valor fijado con el mismo algoritmo para una clave y un payload locales.
        assert_eq!(sign("hola", "clave"), "67c0066d5104af2bd88decc45269ddb529a0097b8da4cfbbe58ec2a5f63ca50d");
    }

    #[test]
    fn verify_acepta_y_rechaza() {
        let signature = sign("hola", "clave");
        assert!(verify("hola", &signature, "clave"));
        assert!(!verify("hola", &signature, "otra"));
        assert!(!verify("adios", &signature, "clave"));
        assert!(!verify("hola", "ABCD", "clave"));
    }

    #[test]
    fn comparacion_es_de_tiempo_constante() {
        assert!(eq_const_time(b"abc", b"abc"));
        assert!(!eq_const_time(b"abc", b"abd"));
        assert!(!eq_const_time(b"abc", b"ab"));
        assert!(!eq_const_time(b"ab", b"abc"));
    }

    fn licencia(expires: i64, machine: String) -> License {
        License { user: "Ana".to_owned(), machine, expires, edition: "pro".to_owned() }
    }

    #[test]
    fn check_acepta_licencia_valida() {
        let license = licencia(2_000_000_000, machine_id());
        let signature = sign(&license.payload(), "secreto");
        assert_eq!(check(&license, &signature, "secreto", 1_900_000_000), Ok(()));
    }

    #[test]
    fn check_rechaza_firma_mala() {
        let license = licencia(2_000_000_000, machine_id());
        assert_eq!(check(&license, "0000", "secreto", 1_900_000_000), Err(LicenseError::BadSignature));
    }

    #[test]
    fn sha256_incremental_da_lo_mismo_que_de_una_vez() {
        let data: Vec<u8> = (0..300u32).map(|i| (i * 7 + 3) as u8).collect();
        for len in [0usize, 1, 55, 56, 57, 63, 64, 65, 119, 120, 128, 300] {
            let want = sha256_hex(&data[..len]);
            for cut in [1usize, 7, 64, 65, 100] {
                let mut hasher = Sha256::new();
                for piece in data[..len].chunks(cut.max(1)) {
                    hasher.update(piece);
                }
                assert_eq!(hasher.finish_hex(), want, "len {len} con cortes de {cut}");
            }
        }
    }

    #[test]
    fn sha256_file_lee_por_bloques_y_borra_su_temporal() {
        let mut path = std::env::temp_dir();
        path.push(format!("rune-sha256-{}.bin", std::process::id()));
        let data: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&path, &data).unwrap();
        let got = sha256_file(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(got, sha256_hex(&data));
    }
    #[test]
    fn check_rechaza_otra_maquina() {
        let license = licencia(2_000_000_000, "otra-maquina".to_owned());
        let signature = sign(&license.payload(), "secreto");
        assert_eq!(check(&license, &signature, "secreto", 1_900_000_000), Err(LicenseError::WrongMachine));
    }

    #[test]
    fn check_rechaza_licencia_vencida() {
        let expires = 1_700_000_000;
        let license = licencia(expires, machine_id());
        let signature = sign(&license.payload(), "secreto");
        let now = expires + 86_400 * 3;
        assert_eq!(check(&license, &signature, "secreto", now), Err(LicenseError::Expired { days_ago: 3 }));
    }
}
