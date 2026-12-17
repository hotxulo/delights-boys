//! La grabadora de voces no forma parte del mod suelto (necesita el decodificador de audio de Vodka):
//! esto es lo que `personajes` le pide, apagado.

use std::sync::LazyLock;
use std::time::Instant;

static START: LazyLock<Instant> = LazyLock::new(Instant::now);

pub fn on() -> bool {
    false
}

pub fn ms() -> u64 {
    u64::try_from(START.elapsed().as_millis()).unwrap_or(u64::MAX)
}

pub fn set_active(_active: bool) {}

pub fn speech(_ped: u64, _model: u32, _talking: bool) {}
