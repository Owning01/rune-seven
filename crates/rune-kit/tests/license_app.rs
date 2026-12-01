//! Integracion con el archivo que emite scripts/make-license.ps1.
//!
//! El fixture lo genero el script con:
//!   -User Demo -Machine demo-machine -Expires 2000000000 -Edition "Estudio Rune"
//!   -Secret demo-secret
//!
//! El machine_id del fixture es fijo ("demo-machine") para que el test no dependa del
//! equipo que lo corre; por eso el estado esperado es WrongMachine y no Valid.

use rune_kit::{License, LicenseFile, LicenseStatus, days_left, status_at, verify};

const SECRET: &str = "demo-secret";
const EXPIRES: i64 = 2_000_000_000;
const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/licencia-demo.txt");

fn fixture() -> LicenseFile {
    let text = std::fs::read_to_string(FIXTURE).expect("leer tests/fixtures/licencia-demo.txt");
    LicenseFile::from_text(&text).expect("el fixture tiene el formato de una licencia")
}

#[test]
fn el_archivo_del_script_se_lee_y_su_firma_valida() {
    let file = fixture();
    assert_eq!(
        file.license,
        License {
            user: "Demo".to_owned(),
            machine: "demo-machine".to_owned(),
            expires: EXPIRES,
            edition: "Estudio Rune".to_owned(),
        }
    );
    assert!(verify(&file.license.payload(), &file.signature, SECRET), "HMACSHA256 del payload");
    assert!(!verify(&file.license.payload(), &file.signature, "otro-secreto"));
    assert_eq!(days_left(&file.license, EXPIRES - 30 * 86_400), 30);
    assert_eq!(days_left(&file.license, EXPIRES + 86_400), -1);
}

#[test]
fn la_licencia_del_script_queda_atada_al_equipo_que_firma() {
    let status = status_at(FIXTURE, SECRET, EXPIRES - 30 * 86_400);
    assert_eq!(status, LicenseStatus::WrongMachine, "demo-machine no es el equipo que corre el test");
    assert!(!status.allows_app());
    assert_eq!(status_at(FIXTURE, "otro-secreto", EXPIRES - 30 * 86_400), LicenseStatus::BadSignature);
}
