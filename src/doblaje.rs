//! La voz: si al lado del .dll hay un `delights-boys-voces.bin`, los chicos hablan con esa en lugar de la del juego.
//!
//! El archivo es el banco de sonidos de la voz que usan todos los chicos, ya cambiado. El juego lee el suyo de
//! `audio.rpf`, y toda lectura de Windows termina en `NtReadFile`: Vodka y `KERNELBASE` pasan a pedírsela a
//! [`read`], que llama a la de verdad y, solo si lo leído cae en ese banco, pone en su lugar lo mismo del otro.
//! Los archivos del juego no se tocan. Sin ese archivo no se hace nada de esto.

use std::cell::Cell;
use std::ffi::{OsString, c_void};
use std::fs::File;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use windows_sys::Win32::Storage::FileSystem::GetFinalPathNameByHandleW;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};

use crate::enganche::Import;

/// La voz que se cambia, en qué parte de `audio.rpf` está su banco y cuánto ocupa.
pub const VOICE: u32 = 0x2924_721d;
const AUDIO: &str = "audio.rpf";
const BANK: u64 = 0x6_0f31_5000;
const BANK_LEN: usize = 0x0119_83ec;
/// El comienzo del banco: la lista de sonidos y dónde está cada uno. Es igual en los dos.
const INDEX_LEN: usize = 16 << 10;

/// Cómo terminó una lectura (`IO_STATUS_BLOCK`).
#[repr(C)]
struct Outcome {
    status: usize,
    bytes: usize,
}

/// `NtReadFile`.
type ReadFn = unsafe extern "system" fn(
    *mut c_void,
    *mut c_void,
    *const c_void,
    *const c_void,
    *mut Outcome,
    *mut u8,
    u32,
    *const i64,
    *const u32,
) -> i32;

/// La `NtReadFile` de verdad.
static REAL: AtomicUsize = AtomicUsize::new(0);
/// El banco de al lado del .dll.
static NEW: OnceLock<Vec<u8>> = OnceLock::new();
/// Si el banco del juego es el que se esperaba. Se mira la primera vez que el juego lo lee.
static FITS: OnceLock<bool> = OnceLock::new();

thread_local! {
    /// Este hilo está mirando el banco del juego: esa lectura va sin cambios.
    static LOOKING: Cell<bool> = const { Cell::new(false) };
}

/// Cada lectura de un archivo: la de verdad, y después lo nuevo si cayó en el banco.
unsafe extern "system" fn read(
    file: *mut c_void,
    event: *mut c_void,
    done: *const c_void,
    context: *const c_void,
    outcome: *mut Outcome,
    buffer: *mut u8,
    len: u32,
    offset: *const i64,
    key: *const u32,
) -> i32 {
    // SAFETY: si no es nulo, es el lugar del que hay que leer.
    let from = if offset.is_null() { None } else { u64::try_from(unsafe { *offset }).ok() };
    // SAFETY: `REAL` se guarda antes del primer enganche; va con los argumentos tal cual.
    let status = unsafe { std::mem::transmute::<usize, ReadFn>(REAL.load(Ordering::Relaxed))(file, event, done, context, outcome, buffer, len, offset, key) };
    // Casi ninguna lectura pasa de acá. 0 = terminó bien (la que queda pendiente se deja como está).
    if let Some(from) = from
        && from < BANK + BANK_LEN as u64
        && from + u64::from(len) > BANK
        && status == 0
        && !buffer.is_null()
        && !LOOKING.get()
        && let Some(new) = NEW.get()
        // SAFETY: el archivo del que se acaba de leer.
        && let Some(path) = unsafe { path_of(file) }
        && path.file_name().is_some_and(|n| n.eq_ignore_ascii_case(AUDIO))
        && *FITS.get_or_init(|| fits(&path, new))
    {
        // SAFETY: la lectura terminó: `outcome` está escrito y `buffer` tiene esos bytes.
        put(new, from, unsafe { std::slice::from_raw_parts_mut(buffer, (*outcome).bytes.min(len as usize)) });
    }
    status
}

/// Pone en lo que se leyó desde `from` la parte que le toca del banco nuevo.
fn put(new: &[u8], from: u64, got: &mut [u8]) {
    let (start, end) = (from.max(BANK), (from + got.len() as u64).min(BANK + new.len() as u64));
    if start < end {
        let len = (end - start) as usize;
        got[(start - from) as usize..][..len].copy_from_slice(&new[(start - BANK) as usize..][..len]);
    }
}

/// Si el banco del juego tiene los mismos sonidos en los mismos lugares que el nuevo.
fn fits(audio: &Path, new: &[u8]) -> bool {
    let mut index = vec![0; INDEX_LEN];
    LOOKING.set(true);
    let read = File::open(audio).and_then(|file| file.seek_read(&mut index, BANK));
    LOOKING.set(false);
    let same = read.is_ok_and(|n| n == INDEX_LEN) && index == new[..INDEX_LEN];
    if same {
        tracing::info!("voz: los chicos hablan con la de delights-boys-voces.bin");
    } else {
        tracing::warn!("voz: el audio de este juego no es el que se esperaba; quedan las voces del juego");
    }
    same
}

/// La ruta de un archivo abierto.
///
/// # Safety
/// `file` es un archivo abierto.
unsafe fn path_of(file: *mut c_void) -> Option<PathBuf> {
    let mut path = [0u16; 1024];
    // SAFETY: lo promete quien llama; el lugar es nuestro, con su largo.
    let len = unsafe { GetFinalPathNameByHandleW(file, path.as_mut_ptr(), path.len() as u32, 0) } as usize;
    (1..path.len()).contains(&len).then(|| PathBuf::from(OsString::from_wide(&path[..len])))
}

/// Deja lista la voz de `beside`, si está. Se llama una sola vez, cuando todos los chicos ya usan [`VOICE`].
pub fn install(beside: &Path) {
    let Ok(new) = std::fs::read(beside) else { return tracing::info!("voz: la del juego") };
    if new.len() != BANK_LEN {
        return tracing::warn!(bytes = new.len(), "voz: delights-boys-voces.bin no es un archivo de voz válido; quedan las voces del juego");
    }
    match NEW.set(new).map_err(|_| "ya estaba puesta").and_then(|()| hook_reads()) {
        Ok(()) => tracing::info!("voz: lista la de delights-boys-voces.bin"),
        Err(why) => tracing::warn!("voz: {why}; quedan las voces del juego"),
    }
}

/// Pone [`read`] en lugar de `NtReadFile` para Vodka (lo que el juego pide por DirectStorage) y para `KERNELBASE`
/// (el `ReadFile` común).
fn hook_reads() -> Result<(), &'static str> {
    const NAME: &str = "NtReadFile";
    const NTDLL: [u16; 10] = wide(b"ntdll.dll");
    const KERNELBASE: [u16; 15] = wide(b"KERNELBASE.dll");
    // SAFETY: los dos módulos están siempre; los nombres terminan en cero.
    let real = unsafe { GetProcAddress(GetModuleHandleW(NTDLL.as_ptr()), c"NtReadFile".as_ptr().cast()) }.ok_or("este Windows no tiene NtReadFile")?;
    REAL.store(real as usize, Ordering::Release);
    let mut hooked = 0;
    for module in [std::ptr::null(), KERNELBASE.as_ptr()] {
        // SAFETY: el programa o un módulo de Windows, que no se descargan; `read` tiene la firma de `NtReadFile`.
        // Si otro mod ya se puso ahí, se lo deja.
        unsafe {
            if let Some(import) = Import::find(GetModuleHandleW(module) as usize, "ntdll.dll", NAME)
                && import.target() == real as usize
                && import.redirect(read as *const () as usize).is_ok()
            {
                hooked += 1;
            }
        }
    }
    if hooked > 0 { Ok(()) } else { Err("no se encontró por dónde lee los archivos este programa") }
}

/// Un nombre ASCII para las funciones de Windows, terminado en cero.
const fn wide<const N: usize, const M: usize>(text: &[u8; N]) -> [u16; M] {
    let mut out = [0; M];
    let mut n = 0;
    while n < N {
        out[n] = text[n] as u16;
        n += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cambia_solo_lo_del_banco() {
        let new = [1, 2, 3, 4];
        for (from, expected) in [(BANK - 2, [9, 9, 1, 2, 3, 4, 9]), (BANK, [1, 2, 3, 4, 9, 9, 9]), (BANK + 3, [4, 9, 9, 9, 9, 9, 9]), (BANK - 6, [9, 9, 9, 9, 9, 9, 1]), (BANK - 7, [9; 7]), (BANK + 4, [9; 7]), (0, [9; 7])] {
            let mut got = [9; 7];
            put(&new, from, &mut got);
            assert_eq!(got, expected, "{from:#x}");
        }
    }

    /// `VODKA=<ruta de vodka.exe> cargo test --release -- --ignored vodka_lee`
    #[test]
    #[ignore = "necesita el vodka.exe"]
    fn vodka_lee_por_ahi() {
        use windows_sys::Win32::System::LibraryLoader::{DONT_RESOLVE_DLL_REFERENCES, LoadLibraryExW};
        let path: Vec<u16> = std::env::var("VODKA").expect("falta VODKA").encode_utf16().chain([0]).collect();
        // SAFETY: se carga sin correr nada de él.
        let module = unsafe { LoadLibraryExW(path.as_ptr(), std::ptr::null_mut(), DONT_RESOLVE_DLL_REFERENCES) };
        assert!(!module.is_null());
        // SAFETY: recién cargado, y no se descarga.
        unsafe {
            assert!(Import::find(module as usize, "ntdll.dll", "NtReadFile").is_some());
            assert!(Import::find(module as usize, "ntdll.dll", "NoExiste").is_none());
            assert!(Import::find(module as usize, "otro.dll", "NtReadFile").is_none());
        }
    }

    /// Con el `audio.rpf` de verdad (solo lo lee): se lo pide por los dos caminos, como lo pide el juego.
    /// `AUDIO_RPF=<ruta> VOCES=<delights-boys-voces.bin> cargo test --release -- --ignored con_el_audio`
    /// Va sola: si corre junto con `se_engancha_al_juego`, lee el audio que aquella ya cambió.
    #[test]
    #[ignore = "necesita el audio.rpf del juego"]
    fn con_el_audio_del_juego() {
        let var = |name: &str| PathBuf::from(std::env::var_os(name).unwrap_or_else(|| panic!("falta {name}")));
        let (file, voice) = (File::open(var("AUDIO_RPF")).unwrap(), var("VOCES"));
        let all = || {
            let mut bank = vec![0; BANK_LEN + 4096];
            for at in (0..bank.len()).step_by(64 << 10) {
                let end = (at + (64 << 10)).min(bank.len());
                file.seek_read(&mut bank[at..end], BANK - 2048 + at as u64).unwrap();
            }
            bank
        };
        let was = all();
        install(&voice);
        let now = all();
        assert_eq!(FITS.get(), Some(&true));
        assert!(now[2048..2048 + BANK_LEN] == std::fs::read(&voice).unwrap(), "en el banco, la voz nueva");
        assert!(now[..2048] == was[..2048] && now[2048 + BANK_LEN..] == was[2048 + BANK_LEN..], "alrededor, lo de siempre");
        // Pedazos sueltos, de cualquier tamaño y lugar.
        let mut dice = 99u64;
        let mut roll = |top: usize| {
            dice = dice.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(1);
            (dice >> 33) as usize % top
        };
        for _ in 0..3000 {
            let (at, len) = (roll(now.len() - 70_000), 1 + roll(69_000));
            let mut some = vec![0; len];
            assert_eq!(file.seek_read(&mut some, BANK - 2048 + at as u64).unwrap(), len);
            assert!(some == now[at..at + len]);
        }
        // `ReadFile`, que pasa por KERNELBASE.
        let mut some = vec![0u8; 100_000];
        let (mut got, mut place) = (0, windows_sys::Win32::System::IO::OVERLAPPED::default());
        let at = BANK + 5_000_000;
        place.Anonymous.Anonymous.Offset = at as u32;
        place.Anonymous.Anonymous.OffsetHigh = (at >> 32) as u32;
        // SAFETY: el archivo está abierto y el lugar es nuestro.
        let ok = unsafe { windows_sys::Win32::Storage::FileSystem::ReadFile(std::os::windows::io::AsRawHandle::as_raw_handle(&file), some.as_mut_ptr(), some.len() as u32, &mut got, &mut place) };
        assert!(ok != 0 && got as usize == some.len() && some == now[2048 + 5_000_000..][..some.len()]);
    }
}
