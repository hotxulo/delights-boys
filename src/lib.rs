//! Delights Boys: bailarines hombres en el club Delights, como mod suelto para Vodka (o cualquier otro que cargue
//! los `.dll` de su carpeta `mods`).
//!
//! Vodka carga los mods antes de ubicar el juego en memoria. Desde [`DllMain`] se lee la configuración y se
//! pide aviso de cada módulo que se carga ([`loaded`]). Cuando aparece el `game_scarlett_master.exe` 1.0.2.1
//! se desvía la primera llamada de su arranque: [`started`] corre en el hilo principal del juego, con los
//! parches de Vodka ya puestos y antes de que exista otro hilo del juego. Ahí se engancha el mod
//! (`personajes::install`) y las dos funciones que leen el control, que le dan una vuelta por cuadro
//! (`personajes::tick`).
//!
//! Si el juego no es esa versión, no se toca nada y queda dicho en `delights-boys.log`.

mod configuracion;
mod doblaje;
mod enganche;
#[allow(clippy::all, clippy::pedantic)]
mod personajes;
mod registro;
mod voces;

use std::ffi::{CStr, OsString, c_void};
use std::os::windows::ffi::OsStringExt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use enganche::Regs;
use windows_sys::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleW, GetProcAddress};

/// Cuánto ocupa en memoria el `game_scarlett_master.exe` 1.0.2.1.
const IMAGE_SIZE: u32 = 0x0b06_d000;
/// La primera llamada de su arranque (`mainCRTStartup` a `__security_init_cookie`) y a dónde va.
const START_CALL: usize = 0x056a_1ecc;
const START_CALL_TO: usize = 0x056a_1edc;
/// Las dos funciones del juego que leen el control (mando; teclado y mouse), una vez por cuadro en el hilo
/// que crea los personajes, y cómo empiezan.
const PAD_READ: usize = 0x0221_1b40;
const PAD_READ_STARTS: [u8; 5] = [0x41, 0x56, 0x56, 0x57, 0x53];
const KEYS_READ: usize = 0x043a_1c30;
const KEYS_READ_STARTS: [u8; 6] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55];

/// Dónde quedó el juego en memoria (0 = todavía no está).
static TITLE: AtomicUsize = AtomicUsize::new(0);
static STARTED: AtomicBool = AtomicBool::new(false);
static TICK_OFF: AtomicBool = AtomicBool::new(false);
/// Dónde está este .dll.
static OWN_PATH: OnceLock<PathBuf> = OnceLock::new();

const DLL_PROCESS_ATTACH: u32 = 1;
const LDR_DLL_LOADED: u32 = 1;

/// Lo que manda `ntdll` con cada módulo (`LDR_DLL_LOADED_NOTIFICATION_DATA`).
#[repr(C)]
struct LoadedModule {
    flags: u32,
    full_name: *const c_void,
    base_name: *const c_void,
    base: *mut c_void,
    size: u32,
}
type OnLoaded = unsafe extern "system" fn(u32, *const LoadedModule, *mut c_void);
type RegisterFn = unsafe extern "system" fn(u32, OnLoaded, *mut c_void, *mut *mut c_void) -> i32;

/// La ruta de este .dll.
fn own_path(module: *mut c_void) -> Option<PathBuf> {
    let mut name = [0u16; 1024];
    // SAFETY: un lugar nuestro, con su largo.
    let len = unsafe { GetModuleFileNameW(module, name.as_mut_ptr(), name.len() as u32) } as usize;
    (len > 0 && len < name.len()).then(|| PathBuf::from(OsString::from_wide(&name[..len])))
}

/// Pide aviso de cada módulo que se cargue de acá en más.
fn watch_modules() -> Result<(), &'static str> {
    const NTDLL: [u16; 10] = [b'n' as u16, b't' as u16, b'd' as u16, b'l' as u16, b'l' as u16, b'.' as u16, b'd' as u16, b'l' as u16, b'l' as u16, 0];
    const REGISTER: &CStr = c"LdrRegisterDllNotification";
    // SAFETY: ntdll está siempre; los nombres terminan en cero.
    let found = unsafe { GetProcAddress(GetModuleHandleW(NTDLL.as_ptr()), REGISTER.as_ptr().cast()) };
    let Some(found) = found else { return Err("este Windows no tiene LdrRegisterDllNotification") };
    let mut cookie = std::ptr::null_mut();
    // SAFETY: la función de ntdll con su firma documentada; `loaded` vive lo que el proceso.
    let status = unsafe { std::mem::transmute::<_, RegisterFn>(found)(0, loaded, std::ptr::null_mut(), &mut cookie) };
    if status < 0 { Err("Windows no quiso avisar de los módulos que se cargan") } else { Ok(()) }
}

/// Cada módulo recién cargado: si es el juego, se desvía su arranque. Corre adentro del cargador de
/// Windows, así que no hace nada más que eso.
unsafe extern "system" fn loaded(reason: u32, module: *const LoadedModule, _: *mut c_void) {
    if reason != LDR_DLL_LOADED || module.is_null() || TITLE.load(Ordering::Acquire) != 0 {
        return;
    }
    // SAFETY: los datos que da ntdll, válidos durante el aviso.
    let (base, size) = unsafe { ((*module).base as usize, (*module).size) };
    if size != IMAGE_SIZE {
        // El juego es por lejos lo más grande que se carga.
        if size > 0x0800_0000 {
            tracing::warn!(tamaño = format_args!("{size:#x}"), "este juego no es la versión 1.0.2.1: el mod no hace nada");
        }
        return;
    }
    // SAFETY: el juego recién cargado, sin ningún hilo corriendo; la llamada se comprueba antes de cambiarla.
    match unsafe { enganche::redirect_call(base + START_CALL, base + START_CALL_TO, started) } {
        Ok(()) => {
            TITLE.store(base, Ordering::Release);
            tracing::info!("juego 1.0.2.1 encontrado");
        }
        Err(e) => tracing::warn!(error = %e, "el arranque del juego no es el que se conoce: el mod no hace nada"),
    }
}

/// El arranque del juego, en su hilo principal y antes de cualquier otro: se engancha todo.
unsafe extern "C" fn started(_: *mut Regs) {
    if STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    let base = TITLE.load(Ordering::Acquire);
    let done = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: la base del juego 1.0.2.1 y todavía sin otros hilos; `install` comprueba cada función.
        unsafe {
            personajes::install(base);
            // Solo si todos los chicos usan la voz que se cambia.
            if personajes::BOY_VOICE.load(Ordering::Acquire) == doblaje::VOICE
                && let Some(path) = OWN_PATH.get()
            {
                doblaje::install(&path.with_file_name("delights-boys-voces.bin"));
            }
            for (at, starts) in [(PAD_READ, &PAD_READ_STARTS[..]), (KEYS_READ, &KEYS_READ_STARTS[..])] {
                if let Err(e) = enganche::hook_entry(base + at, starts, frame) {
                    tracing::warn!(error = %e, "no se pudo enganchar la lectura del control");
                }
            }
        }
    }));
    match done {
        Ok(()) => tracing::info!(version = env!("CARGO_PKG_VERSION"), "mod enganchado"),
        Err(_) => tracing::error!("el mod falló al engancharse"),
    }
}

/// En cada lectura del control: una vuelta del mod (si no es el hilo que crea personajes, no hace nada).
unsafe extern "C" fn frame(_: *mut Regs) {
    if TICK_OFF.load(Ordering::Relaxed) {
        return;
    }
    if catch_unwind(personajes::tick).is_err() && !TICK_OFF.swap(true, Ordering::Relaxed) {
        tracing::error!("el mod falló en una vuelta y quedó apagado hasta el próximo arranque");
    }
}

/// # Safety
/// La llama el cargador de Windows.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllMain(module: *mut c_void, reason: u32, _: *mut c_void) -> i32 {
    if reason != DLL_PROCESS_ATTACH {
        return 1;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let Some(path) = own_path(module) else { return };
        let log = path.with_extension("log");
        let path = OWN_PATH.get_or_init(|| path);
        registro::start(&log);
        // Un Vodka compilado con el mod adentro lo configura por variables de entorno: ahí este sobra.
        if std::env::vars_os().any(|(name, _)| name != "DELIGHTS_PEDIDO_A" && name.to_string_lossy().ends_with("_PEDIDO_A")) {
            tracing::info!("este Vodka ya trae el mod adentro: el .dll no hace nada");
            return;
        }
        if !configuracion::apply(&path.with_extension("ini"), &log) {
            tracing::info!("apagado en la configuración (activado = 0)");
            return;
        }
        if let Err(e) = watch_modules() {
            tracing::warn!("{e}: el mod no hace nada");
        }
    }));
    1
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::LibraryLoader::{DONT_RESOLVE_DLL_REFERENCES, LoadLibraryExW};

    /// Todo el camino con el juego de verdad, cargado pero sin correr nada de él: el desvío del arranque y los
    /// enganches. El registro queda en `CARPETA`.
    /// `JUEGO=<game_scarlett_master.exe> CARPETA=<una carpeta> cargo test --release -- --ignored se_engancha`
    #[test]
    #[ignore = "necesita el juego"]
    fn se_engancha_al_juego() {
        let var = |name: &str| PathBuf::from(std::env::var_os(name).unwrap_or_else(|| panic!("falta {name}")));
        let own = var("CARPETA").join("delights-boys.dll");
        let log = own.with_extension("log");
        registro::start(&log);
        assert!(configuracion::apply(&own.with_extension("ini"), &log));
        OWN_PATH.set(own).unwrap();
        let path: Vec<u16> = std::os::windows::ffi::OsStrExt::encode_wide(var("JUEGO").as_os_str()).chain([0]).collect();
        // SAFETY: se carga sin correr nada de él.
        let module = unsafe { LoadLibraryExW(path.as_ptr(), std::ptr::null_mut(), DONT_RESOLVE_DLL_REFERENCES) } as usize;
        assert!(module != 0, "{}", std::io::Error::last_os_error());
        // Cargado así, Windows no avisa: se hace de cuenta.
        // SAFETY: los encabezados del módulo.
        let size = unsafe { *((module + *((module + 0x3c) as *const u32) as usize + 0x50) as *const u32) };
        let name = std::ptr::null();
        let notice = LoadedModule { flags: 0, full_name: name, base_name: name, base: module as *mut c_void, size };
        // SAFETY: los datos que daría ntdll.
        unsafe { loaded(LDR_DLL_LOADED, &notice, std::ptr::null_mut()) };
        assert_eq!(TITLE.load(Ordering::Acquire), module);
        // SAFETY: nadie corre el código del juego; `started` no mira los registros.
        unsafe {
            let call = std::slice::from_raw_parts((module + START_CALL) as *const u8, 5);
            assert!(call[0] == 0xe8 && !enganche::is_call_to(call, module + START_CALL, module + START_CALL_TO));
            started(std::ptr::null_mut());
            assert_eq!((*((module + PAD_READ) as *const u8), *((module + KEYS_READ) as *const u8)), (0xe9, 0xe9));
        }
    }
}
