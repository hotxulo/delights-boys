//! El mod en sí: cambia a las bailarinas del club por chicos y los viste.
//!
//! Todo va por direcciones del `game_scarlett_master.exe` 1.0.2.1 (Xbox Series); antes de enganchar cada
//! función se comprueba cómo empieza, y si no coincide no se toca. A grandes rasgos:
//!
//! 1. **Pedido** (`SPAWN`): cuando el club pide una bailarina, el pedido sale con el modelo y el aspecto de
//!    un chico de la lista (`DELIGHTS_PEDIDO_A`), sin repetir uno que ya esté. Así el juego mismo carga lo que
//!    hace falta.
//! 2. **Nacimiento** (`CREATE`): se le copian el tipo, la categoría y las etiquetas de las bailarinas, para que
//!    el script del club lo trate como a una de ellas (caminar, bailar, saludar, baile privado).
//! 3. **Ropa** (`strip_one`, `fill_stripper`): un segundo y medio después se le manda un pedido de ropa con su
//!    cabeza y su pelo, la tanga, los accesorios (`DELIGHTS_STRIP_CHICOS`) y el cuerpo marcado.
//! 4. **Retener** (`hold_pieces`): el juego borra las piezas de ropa cuando se descarga el último aspecto que
//!    las trae. A la tanga, los accesorios y el cuerpo se les suma un uso apenas aparecen, así quedan
//!    cargados toda la partida. Sin ninguna tanga cargada, el chico sigue con su ropa: nunca se lo viste sin.
//! 5. **Copias**: en el baile privado el club copia al bailarín; la copia que nace vacía se rearma con la
//!    receta del original (`rescue_copy`).
//!
//! Las opciones son variables `DELIGHTS_*`; en el mod suelto las pone `configuracion` desde el .ini. Los números
//! de versión de los comentarios (v15, v28…) son las versiones de prueba, antes de la primera pública.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fmt::Write as _;
use std::io::Write as _;
use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::enganche::{self, Regs};

/// Dónde el exe quiere estar cargado (para los mensajes).
const PREFERRED: usize = 0x1_4000_0000;
/// Aplica un pedido de ropa a un personaje: `(CPed*, pedido, Aviso*, Aviso*)`. Acá se engancha.
const APPLY: usize = 0x0277_82f0;
const APPLY_STARTS: [u8; 13] = [0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x80, 0x00, 0x00, 0x00];
/// La entrada de un pedido en la tabla, o nula: `(pedido) -> u8*`.
const ENTRY: usize = 0x0277_2490;
const ENTRY_STARTS: [u8; 5] = [0x0F, 0xB7, 0xC1, 0x3B, 0x05];
/// El componente de apariencia de un número de personaje (se lee igual que lo hace esta función).
const APPEARANCE_FN: usize = 0x050a_16e0;
const APPEARANCE_STARTS: [u8; 12] = [0x89, 0xC8, 0x25, 0x00, 0x00, 0x3E, 0x00, 0x3D, 0x00, 0x00, 0x06, 0x00];
/// Sus tablas: el paso por número (u32), la tabla de índices (u16) y el almacén (+0x70 el primero,
/// +0x78 el tamaño de cada uno).
const APPEARANCE_STRIDE: usize = 0x0abb_eecc;
const APPEARANCE_INDEX: usize = 0x0abb_eed8;
const APPEARANCE_STORE: usize = 0x0abb_eee8;
/// El componente que guarda el perfil del personaje: misma tabla que la apariencia, columna 0x12, y en el
/// almacén +0x120 (inicio) y +0x128 (paso), como lo busca `0x4e59150`.
const CHARACTER_COLUMN: u32 = 0x12;
const CHARACTER_START_AT: usize = 0x120;
const CHARACTER_EACH_AT: usize = 0x128;
/// En ese componente, el perfil: el registro de 0x130 bytes que `0x1a3430` busca por el hash de +0xa0 del
/// pedido. `AICondition__Ped__HasProfileTag` (`0x20e0350`) mira sus etiquetas: cantidad en +0x4c y lista de
/// u32 en +0x50. Su hash está en +0x118.
const PROFILE_AT: usize = 0x88;
const PROFILE_HASH_AT: usize = 0x118;
const PROFILE_TAG_COUNT_AT: usize = 0x4c;
const PROFILE_TAGS_AT: usize = 0x50;
/// joaat("gc_dancer"), la etiqueta de las bailarinas en las charlas del club.
const GC_DANCER: u32 = 0x75bb_9386;
/// El personaje del jugador (un `CPed*`).
const LOCAL_PLAYER: usize = 0x0ab5_6e38;
/// La lista de personajes: +0x00 el primero, +0x08 el tamaño de cada uno.
const PED_POOL: usize = 0x0abb_6918;
/// El modelo está en +0x20 del personaje, y en +0x21c del modelo va el joaat de su nombre.
const MODEL_AT: usize = 0x20;
const MODEL_HASH_AT: usize = 0x21c;
/// El número del personaje con el que se busca su apariencia.
const APPEARANCE_ID_AT: usize = 0x9c;
/// En el componente de apariencia: cuántas piezas y los bloques de a tres.
const PIECE_COUNT: usize = 0x160;
const PIECE_BLOCKS: usize = 0x168;
const PIECE_ENTRY: usize = 0x28;
/// En la entrada de un pedido: cuántas piezas (+0x4c) y dónde están (+0x50, pares de u32).
const REQUEST_COUNT_AT: usize = 0x4c;
const REQUEST_PIECES_AT: usize = 0x50;
const MAX_PIECES: u32 = 128;
/// Casillas de la lista que se miran como mucho.
const MAX_SLOTS: u64 = 4096;
/// Entradas de pedido que se vuelcan enteras al log, para ver cómo están armadas.
const RAW_DUMPS: u32 = 3;
/// Combinaciones distintas de pedidos que se anotan como mucho (para no llenar el log).
const MAX_COMBOS: usize = 4000;
/// Crea un personaje (todos pasan por acá): `(índice del modelo, &{u32, joaat del modelo, u32}, r8,
/// datos de creación, u8) -> CPed*`. El índice va en los 22 bits bajos de ecx.
const CREATE: usize = 0x00dc_3fb0;
const CREATE_STARTS: [u8; 14] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x60];
/// El modelo de un índice, como lo busca `0x4e929d0`: un bit de válido por índice (tabla en
/// `MODEL_VALID`) y un puntero al modelo cada `[MODEL_STEP]` bytes desde `[MODEL_STORE]`.
const MODEL_FN: usize = 0x04e9_29d0;
const MODEL_FN_STARTS: [u8; 12] = [0x81, 0xE1, 0xFF, 0xFF, 0x3F, 0x00, 0x81, 0xF9, 0xFF, 0xFF, 0x3F, 0x00];
const MODEL_STORE: usize = 0x076d_5c98;
const MODEL_STEP: usize = 0x076d_5ca0;
const MODEL_VALID: usize = 0x076d_5cc0;
const MODEL_INDEX_MASK: u32 = 0x3f_ffff;
/// El código del exe (.text): las direcciones de vuelta que se buscan en la pila caen acá.
const TEXT: std::ops::Range<usize> = 0x1000..0x05f4_0966;

/// Lo que viste a un personaje con un aspecto armado `(ped, &{u64, u32, u8 en +0xa}, u8, u32, …)`:
/// lo usa el aplicar ropa (`0x19e4e60` → acá) y otras cinco funciones.
const DRESS: usize = 0x0277_8520;
const DRESS_STARTS: [u8; 13] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48];
/// Arma el pedido de un personaje `(administrador, &datos, u16, …)`: copia los datos (que solo lee)
/// al pedido y pide que se cargue el modelo. En los datos: el índice del modelo en +0xc, la posición
/// en +0x40, la clave {aspecto, joaat, marcas} en +0x54 y un hash propio de cada modelo en +0xa0.
const SPAWN: usize = 0x00c5_0860;
const SPAWN_STARTS: [u8; 12] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53];
/// Pedidos que se anotan siempre al principio (después, solo los de los modelos que se cambian).
const SPAWNS_TO_LOG: u32 = 60;
/// Direcciones de vuelta que se anotan por creación, y cuánta pila se mira.
const CALLERS: usize = 10;
const STACK_WORDS: usize = 256;
/// Datos de creación que se vuelcan enteros (0x180 bytes), para ver cómo están armados.
const PARAM_DUMPS: u32 = 40;
/// Líneas de los hilos del juego que esperan a la vuelta por la lista, como mucho.
const MAX_QUEUE: usize = 20_000;

type EntryFn = unsafe extern "C" fn(u32) -> *mut u8;

static BASE: AtomicUsize = AtomicUsize::new(0);
static DUMPED: AtomicU32 = AtomicU32::new(0);
/// (modelo, piezas) de pedidos ya anotados, y cuántas veces se vieron.
static COMBOS: LazyLock<Mutex<HashMap<(u32, Vec<(u32, u32)>), u32>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
/// El código al que vuelve la creación de un personaje (para anotar qué personaje salió).
static CREATE_AFTER: AtomicUsize = AtomicUsize::new(0);
static PARAMS_DUMPED: AtomicU32 = AtomicU32::new(0);
/// Líneas para el archivo escritas desde los hilos del juego; la vuelta por la lista las guarda.
static QUEUE: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// El índice de cada modelo que se vio crear (joaat → índice).
static INDEX_OF: LazyLock<Mutex<HashMap<u32, u32>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
/// Los modelos con algún personaje vivo: esos están cargados y se pueden crear.
static ALIVE: LazyLock<Mutex<HashSet<u32>>> = LazyLock::new(|| Mutex::new(HashSet::new()));
/// Los cambios de modelo pedidos (`DELIGHTS_CAMBIO_MODELO` y `DELIGHTS_CAMBIO_ZONA`).
static SWAPS: OnceLock<Swaps> = OnceLock::new();
/// Los personajes vivos a los que se les cambió el modelo al crearlos.
static SWAPPED: LazyLock<Mutex<HashSet<u64>>> = LazyLock::new(|| Mutex::new(HashSet::new()));
/// Por modelo, los últimos aspectos (hash, marcas) con que el juego vistió a alguien de ese modelo:
/// están cargados, así que sirven para vestir a quien se cambie a ese modelo.
static LOOKS: LazyLock<Mutex<HashMap<u32, Vec<(u32, u32, std::time::Instant)>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static LOOK_TURN: AtomicU32 = AtomicU32::new(0);
const MAX_LOOKS: usize = 16;
/// Un aspecto visto hace más que esto puede ya no estar cargado: no se usa.
const LOOK_FRESH: std::time::Duration = std::time::Duration::from_secs(90);

/// El cambio de modelo en el armado del pedido (`DELIGHTS_PEDIDO_*`).
static SPAWN_SWAP: OnceLock<SpawnSwap> = OnceLock::new();
/// El código al que vuelve el armado del pedido (para devolver los datos como estaban).
static SPAWN_AFTER: AtomicUsize = AtomicUsize::new(0);
static SPAWN_TURN: AtomicU32 = AtomicU32::new(0);
static SPAWNS_LOGGED: AtomicU32 = AtomicU32::new(0);
/// `DELIGHTS_PEDIDO_CADA=N`: se cambia uno de cada N pedidos (1 = todos).
static SPAWN_EVERY: AtomicU32 = AtomicU32::new(1);
/// `DELIGHTS_PEDIDO_PRIMEROS=N` (versión 15): los primeros N pedidos van, en orden, a las primeras N
/// entradas (el chico del yate trae cargadas las piezas del kit y Mario su tanga); después se turnan
/// las demás desde un lugar al azar, sin volver a las primeras hasta dar toda la vuelta.
static SPAWN_FIRST: AtomicU32 = AtomicU32::new(0);
static SPAWN_COUNT: AtomicU32 = AtomicU32::new(0);
/// Índice de modelo sin escribir (`?` en `DELIGHTS_PEDIDO_A`): se busca en el almacén de modelos.
const INDEX_UNKNOWN: u32 = MODEL_INDEX_MASK;
/// Los índices encontrados en el almacén para las entradas con `?` (modelo → índice).
static MODEL_INDICES: LazyLock<Mutex<HashMap<u32, u32>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
/// Cuántas veces se buscaron (se repite unas pocas por si algún modelo se registra tarde).
static INDEX_SEARCHES: AtomicU32 = AtomicU32::new(0);

/// v20: los caños del escenario de Delights (x, y). Ahí el pedido queda de chica y se cambia al nacer.
static POLES: OnceLock<Vec<(f32, f32)>> = OnceLock::new();
const POLES_DEFAULT: [(f32, f32); 3] = [(-6371.1, 3560.2), (-6366.4, 3573.4), (-6370.5, 3586.7)];
const POLE_RADIUS: f32 = 1.0;
/// v24: los aspectos de chico que llevó hace poco un stripper vivo: (modelo, aspecto, cuándo).
static RECENT_LOOKS: Mutex<Vec<(u32, u32, Instant)>> = Mutex::new(Vec::new());
/// v24: de esos, los de hasta `RECENT_WINDOW` con el modelo todavía cargado (modelo, índice, aspecto), y
/// cuándo se miró. Lo arma `refresh_resident` en el hilo que crea personajes.
static RESIDENT: Mutex<(Vec<(u32, u32, u32)>, Option<Instant>)> = Mutex::new((Vec::new(), None));
const RECENT_WINDOW: Duration = Duration::from_secs(45);
/// v31: los chicos que esperan para los caños, uno por caño, con su modelo y su ropa cargados.
static POLE_BOYS: Mutex<Vec<PoleBoy>> = Mutex::new(Vec::new());
static POLES_PREPARED: AtomicBool = AtomicBool::new(false);
static POLE_TRIES: AtomicU32 = AtomicU32::new(0);
static PREPARING: Mutex<()> = Mutex::new(());
static ROTATED_MS: AtomicU64 = AtomicU64::new(0);

/// Uno que espera para un caño: su lugar en `DELIGHTS_PEDIDO_A`, la casilla del pedido de carga (memoria
/// nuestra que no se libera) y cuándo se lo usó.
struct PoleBoy {
    i: usize,
    slot: usize,
    used: Option<Instant>,
}
/// v24: si hay alguna tanga con bulto (`THONG_FIRST`) cargada y cuándo se miró (ms de `STRIP_EPOCH`).
static THONG_READY: AtomicBool = AtomicBool::new(true);
static THONG_CHECKED_MS: AtomicU64 = AtomicU64::new(0);
static RESIDENT_MS: AtomicU64 = AtomicU64::new(0);
/// v24: la última vez que un pedido se mandó a un chico que trae la tanga, y a cuál le toca.
static REFILL_MS: AtomicU64 = AtomicU64::new(0);
/// v27: nunca dos chicos iguales en el club. Cuándo se dio por última vez cada chico de `DELIGHTS_PEDIDO_A`
/// (por su lugar en la lista) y dónde: sale primero el que nunca salió y después el que hace más que no sale.
static LAST_GIVEN: Mutex<Vec<Option<(Instant, [f32; 3])>>> = Mutex::new(Vec::new());
/// v27: los chicos dados hace poco (lugar, cuándo, cuándo nació). Cuentan como ocupados mientras no nacen
/// (hasta `GIVEN_UNBORN`) y hasta que la foto de los vivos (`LIVE_BOYS`) es posterior a su nacimiento.
static GIVEN: Mutex<Vec<(usize, Instant, Option<Instant>)>> = Mutex::new(Vec::new());
const GIVEN_UNBORN: Duration = Duration::from_secs(20);
/// v27: los (modelo, aspecto) de los strippers vivos y cuándo se miró (lo arma `refresh_resident`).
static LIVE_BOYS: Mutex<(Vec<(u32, u32)>, Option<Instant>)> = Mutex::new((Vec::new(), None));
/// v27: todos los chicos nacidos (personaje → modelo, aspecto) mientras sigan vivos, aunque la tabla de
/// strippers los haya dejado (los «se deja … todavía sin ropa» siguen en el club).
/// v30: (su modelo, su aspecto, el modelo del chico que se ve).
static BOY_PEDS: LazyLock<Mutex<HashMap<u64, (u32, u32, u32)>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
/// v27: los últimos N de `DELIGHTS_PEDIDO_A` son de reserva (`DELIGHTS_PEDIDO_RESERVA`): solo salen si todos los
/// demás ya están en el club.
static SPAWN_RESERVE: AtomicU32 = AtomicU32::new(0);
/// v27: desde dónde de la lista se empieza con los que nunca salieron (al azar en cada partida).
static SPAWN_START: AtomicU32 = AtomicU32::new(0);
/// v28: el club pide bailarinas desde varios hilos a la vez y dos pedidos del mismo momento se llevaban
/// al mismo chico (los dos lo veían libre: turnos 8241 y 8242 con 978522e6, 8246 y 8247 con b8a99d7c).
/// Se elige de a uno: mirar quién está, elegir y anotarlo van con este candado (`choose_boy`, `pole_pick`).
static CHOOSE_LOCK: Mutex<()> = Mutex::new(());
/// v28: un pedido que el club repite sale en el mismo lugar (a 0,00 m); otra bailarina, a 0,7 m o más.
const SAME_SPOT_SQ: f32 = 0.25 * 0.25;
/// v27: si un chico está libre, ya en el club (vivo) o pedido y todavía sin nacer.
#[derive(Clone, Copy, PartialEq, Eq)]
enum BoyState {
    Free,
    Unborn,
    Alive,
}

/// Si `pos` es uno de los caños.
fn pole_at(pos: [f32; 3]) -> bool {
    POLES.get().is_some_and(|p| {
        p.iter().any(|&(x, y)| (pos[0] - x) * (pos[0] - x) + (pos[1] - y) * (pos[1] - y) <= POLE_RADIUS * POLE_RADIUS)
    })
}

/// El chico para la bailarina de un caño que está naciendo: uno de `DELIGHTS_PEDIDO_A` con el modelo cargado
/// y su índice. Hasta la v26 se elegía a propósito un aspecto que ya llevaba un stripper vivo (por el «sin
/// cabeza» de la v21), o sea un chico repetido en el piso. v27: nunca uno que ya está en el club. Primero
/// uno que se vio hace poco y tiene el modelo todavía cargado (`RESIDENT`, su aspecto seguramente sigue
/// cargado); si no, uno libre cuyo modelo lleva alguien vivo (`ALIVE`). Sin ninguno, `None` (queda chica).
/// v31: antes que nadie, los que esperan para esto (`POLE_BOYS`), y los modelos cargados se miran en el
/// momento. Devuelve (joaat, índice, aspecto, marcas, de dónde salió).
fn pole_pick(pos: [f32; 3]) -> Option<(u32, u32, u32, u32, &'static str)> {
    let s = SPAWN_SWAP.get()?;
    // Antes de `CHOOSE_LOCK`: la pregunta usa los candados del juego.
    let loaded_now: HashSet<u32> = if MODEL_LOADED_ON.load(Ordering::Acquire) {
        let base = BASE.load(Ordering::Acquire);
        let models: HashSet<(u32, u32)> = s.to.iter().filter_map(|t| Some((t.model, target_index(t)?))).collect();
        models.into_iter().filter(|&(_, index)| model_loaded(base, index)).map(|m| m.0).collect()
    } else {
        HashSet::new()
    };
    let kept = kept_boys();
    let _one = CHOOSE_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let states = boy_states(s);
    let alive_models: HashSet<u32> = ALIVE.lock().map(|a| a.clone()).unwrap_or_default();
    // Lo que miró la vuelta de hace menos de 3 s.
    let recent: Vec<(u32, u32, u32)> = RESIDENT
        .lock()
        .ok()
        .filter(|r| r.1.is_some_and(|t| t.elapsed() < Duration::from_secs(3)))
        .map(|r| r.0.clone())
        .unwrap_or_default();
    let was_recent = |i: usize| recent.iter().any(|r| r.0 == s.to[i].model && r.2 == s.to[i].look);
    let model_ready = |i: usize| {
        let m = s.to[i].model;
        alive_models.contains(&m) || loaded_now.contains(&m) || recent.iter().any(|r| r.0 == m)
    };
    // v30: con el modelo cargado pero el aspecto no, el juego no le pone ropa y quedaba invisible: primero
    // uno con la receta guardada (`BOOK`); y si tampoco la tiene, después se le presta la de otro.
    let in_book = |i: usize| model_ready(i) && book_has(s.to[i].model, s.to[i].look);
    let waiting = |i: &usize| states.get(*i) == Some(&BoyState::Free) && s.to.get(*i).is_some_and(|t| loaded_now.contains(&t.model));
    let (i, from) = kept
        .into_iter()
        .find(waiting)
        .map(|i| (i, "preparado"))
        .or_else(|| fresh_boy(s, &states, &was_recent).map(|i| (i, "reciente")))
        .or_else(|| fresh_boy(s, &states, &in_book).map(|i| (i, "receta")))
        .or_else(|| fresh_boy(s, &states, &model_ready).map(|i| (i, "modelo_cargado")))?;
    let t = s.to.get(i)?;
    let index = target_index(t)?;
    note_given(i, pos);
    if let Ok(mut boys) = POLE_BOYS.lock() {
        if let Some(b) = boys.iter_mut().find(|b| b.i == i) {
            b.used = Some(Instant::now());
        }
    }
    Some((t.model, index, t.look, t.flags, from))
}

/// v31: los lugares de `DELIGHTS_PEDIDO_A` de los que esperan para los caños.
fn kept_boys() -> Vec<usize> {
    POLE_BOYS.lock().map(|b| b.iter().map(|b| b.i).collect()).unwrap_or_default()
}

/// v31: al crearse el primer personaje de la partida (todavía cargando), elige un chico por caño y lo pide.
/// Si el almacén de modelos no está, se vuelve a probar con el próximo personaje.
fn prepare_poles(base: usize) {
    if POLES_PREPARED.load(Ordering::Acquire) || !LOAD_PED_ON.load(Ordering::Acquire) {
        return;
    }
    let (Some(s), Some(poles)) = (SPAWN_SWAP.get(), POLES.get()) else { return };
    let Ok(_one) = PREPARING.try_lock() else { return };
    if poles.is_empty() || POLES_PREPARED.load(Ordering::Acquire) || POLE_TRIES.fetch_add(1, Ordering::Relaxed) >= 40 {
        return;
    }
    let started = Instant::now();
    resolve_model_indices(base, 1);
    let first = SPAWN_FIRST.load(Ordering::Relaxed) as usize;
    let mut chosen: Vec<usize> = Vec::new();
    {
        let _choosing = CHOOSE_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let states = boy_states(s);
        while chosen.len() < poles.len() {
            let Some(i) = fresh_boy(s, &states, &|i| i >= first && !chosen.contains(&i)) else { break };
            chosen.push(i);
        }
    }
    if chosen.is_empty() {
        return;
    }
    POLES_PREPARED.store(true, Ordering::Release);
    let mut boys = Vec::new();
    let mut said = String::new();
    for i in chosen {
        let slot = Box::leak(Box::new([0u16; 8])).as_mut_ptr() as usize;
        let asked = load_ped(base, slot, &s.to[i]);
        let _ = write!(said, " {:08x}:{:08x}{}", s.to[i].model, s.to[i].look, if asked { "" } else { "(no)" });
        boys.push(PoleBoy { i, slot, used: None });
    }
    if let Ok(mut b) = POLE_BOYS.lock() {
        *b = boys;
    }
    queue(format!("caños: en espera{said} ms={}", started.elapsed().as_millis()));
}

/// v31: el que esperaba para un caño ya salió y se fue: en su lugar se carga otro, para que en la próxima
/// visita no sean los mismos. Una vez por segundo, en el hilo que crea personajes.
fn rotate_poles(base: usize) {
    let ms = u64::try_from(STRIP_EPOCH.elapsed().as_millis()).unwrap_or(u64::MAX);
    if ms.saturating_sub(ROTATED_MS.load(Ordering::Relaxed)) < 1000 {
        return;
    }
    ROTATED_MS.store(ms, Ordering::Relaxed);
    let Some(s) = SPAWN_SWAP.get() else { return };
    let used: Vec<usize> = POLE_BOYS
        .lock()
        .map(|b| b.iter().filter(|b| b.used.is_some_and(|t| t.elapsed() > GIVEN_UNBORN * 2)).map(|b| b.i).collect())
        .unwrap_or_default();
    if used.is_empty() {
        return;
    }
    let first = SPAWN_FIRST.load(Ordering::Relaxed) as usize;
    let kept = kept_boys();
    let change = {
        let _choosing = CHOOSE_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let states = boy_states(s);
        used.into_iter()
            .find(|&i| states.get(i) == Some(&BoyState::Free))
            .and_then(|old| Some((old, fresh_boy(s, &states, &|i| i >= first && !kept.contains(&i))?)))
    };
    let Some((old, new)) = change else { return };
    let slot = POLE_BOYS.lock().ok().and_then(|mut boys| {
        let b = boys.iter_mut().find(|b| b.i == old)?;
        (b.i, b.used) = (new, None);
        Some(b.slot)
    });
    let Some(slot) = slot else { return };
    let asked = load_ped(base, slot, &s.to[new]);
    queue(format!("caños: en espera {:08x}:{:08x}{} (antes {:08x}:{:08x})", s.to[new].model, s.to[new].look, if asked { "" } else { "(no)" }, s.to[old].model, s.to[old].look));
}

/// v31: pide el modelo de un chico con su ropa y los deja cargados mientras la casilla no cambie.
fn load_ped(base: usize, slot: usize, t: &SpawnTarget) -> bool {
    let Some(index) = target_index(t) else { return false };
    let key = [t.look, t.model, t.flags];
    let (flags, place) = (0u32, Place([0.0; 4]));
    // SAFETY: función comprobada en `strip_install`, con los argumentos que le pasa el juego; `slot` es una
    // casilla nuestra que vive siempre y los demás son solo de lectura durante la llamada.
    unsafe {
        std::mem::transmute::<usize, LoadPedFn>(base + LOAD_PED)(slot as *mut u16, &index, &key, &flags, 6, 1, 1, &place);
    }
    read::<u16>(slot).is_some_and(|v| v & 0x3fff != 0)
}

/// v27: por lugar de `DELIGHTS_PEDIDO_A`, si ese chico ya está en el club: un stripper vivo con su modelo y
/// aspecto (la copia del privado también cuenta) o un pedido suyo que todavía no nació.
fn boy_states(s: &SpawnSwap) -> Vec<BoyState> {
    let mut states = vec![BoyState::Free; s.to.len()];
    let (live, seen_at) = LIVE_BOYS.lock().map(|l| l.clone()).unwrap_or_default();
    for (model, look) in live {
        for (i, t) in s.to.iter().enumerate() {
            if t.model == model && t.look == look {
                states[i] = BoyState::Alive;
            }
        }
    }
    if let Ok(mut given) = GIVEN.lock() {
        let now = Instant::now();
        // Sin nacer: hasta `GIVEN_UNBORN`. Nacido: hasta que la foto de los vivos lo incluye.
        given.retain(|g| match g.2 {
            None => now.duration_since(g.1) < GIVEN_UNBORN,
            Some(born) => !matches!(seen_at, Some(at) if at > born + Duration::from_secs(1)),
        });
        for g in given.iter() {
            if let Some(st) = states.get_mut(g.0) {
                if *st == BoyState::Free {
                    *st = if g.2.is_some() { BoyState::Alive } else { BoyState::Unborn };
                }
            }
        }
    }
    states
}

/// v27: anota que se le dio este chico a un pedido (o a un caño) en `pos`.
fn note_given(i: usize, pos: [f32; 3]) {
    let now = Instant::now();
    if let Ok(mut last) = LAST_GIVEN.lock() {
        if last.len() <= i {
            last.resize(i + 1, None);
        }
        last[i] = Some((now, pos));
    }
    if let Ok(mut given) = GIVEN.lock() {
        if given.len() >= 128 {
            given.remove(0);
        }
        given.push((i, now, None));
    }
}

/// v27: nació un stripper con este modelo y aspecto: el pedido más viejo de ese chico deja de esperar.
fn note_born(model: u32, look: u32) {
    let Some(s) = SPAWN_SWAP.get() else { return };
    let now = Instant::now();
    if let Ok(mut given) = GIVEN.lock() {
        let mine = |g: &(usize, Instant, Option<Instant>)| g.2.is_none() && s.to.get(g.0).is_some_and(|t| t.model == model && t.look == look);
        if let Some(g) = given.iter_mut().filter(|g| mine(g)).min_by_key(|g| g.1) {
            g.2 = Some(now);
        }
    }
}

/// v27: cuándo y dónde se dio por última vez cada chico.
fn last_given() -> Vec<Option<(Instant, [f32; 3])>> {
    LAST_GIVEN.lock().map(|v| v.clone()).unwrap_or_default()
}

/// v27: entre los chicos libres que cumplen `only`, el que nunca salió (desde un lugar al azar de la lista)
/// o, si salieron todos, el que hace más que no sale. Los de reserva (`DELIGHTS_PEDIDO_RESERVA`) solo si no
/// queda otro, y los que esperan para los caños (`POLE_BOYS`), al final. `None` si no hay ninguno libre.
fn fresh_boy(s: &SpawnSwap, states: &[BoyState], only: &dyn Fn(usize) -> bool) -> Option<usize> {
    let len = s.to.len();
    if len == 0 {
        return None;
    }
    let reserve = (SPAWN_RESERVE.load(Ordering::Relaxed) as usize).min(len - 1);
    let start = SPAWN_START.load(Ordering::Relaxed) as usize % len;
    let last = last_given();
    let free = |i: &usize| {
        states.get(*i) == Some(&BoyState::Free) && only(*i) && s.to.get(*i).and_then(target_index).is_some()
    };
    let kept = kept_boys();
    let turn = |i: &usize| (last.get(*i).copied().flatten().map(|l| l.0), (*i + len - start) % len);
    [0..len - reserve, len - reserve..len]
        .into_iter()
        .find_map(|pool| pool.filter(free).filter(|i| !kept.contains(i)).min_by_key(turn))
        .or_else(|| kept.iter().copied().filter(free).min_by_key(turn))
}

thread_local! {
    /// Por cada creación en curso en este hilo: la vuelta real, la línea a anotar, el modelo creado y
    /// lo que hay que devolver a los datos de creación cuando vuelve.
    static CREATE_CALLS: RefCell<Vec<(u64, String, u32, Vec<(usize, u32)>)>> = const { RefCell::new(Vec::new()) };
    /// Por cada armado de pedido en curso: la vuelta real y lo que hay que devolver a los datos.
    static SPAWN_CALLS: RefCell<Vec<(u64, Vec<(usize, u32)>)>> = const { RefCell::new(Vec::new()) };
    /// Las vueltas reales de 0x4372d0 en curso y dónde estaba el número pedido (`DELIGHTS_DIAG_NATIVOS`).
    static HANDLE_CALLS: RefCell<Vec<(u64, u64)>> = const { RefCell::new(Vec::new()) };
    /// Los comandos del script en curso cuya respuesta se anota (`DELIGHTS_DIAG_VALORES`).
    static NATIVE_CALLS: RefCell<Vec<NativeCall>> = const { RefCell::new(Vec::new()) };
    /// Las vueltas reales del pedido de la cosa en 0xc51630 en curso (`DELIGHTS_STRIP_MODELO`).
    static MODEL_ASK_CALLS: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
    /// Si la cosa que acaba de pedir 0xc51630 en este hilo es un chico bailarín.
    static MODEL_SWAP_NEXT: Cell<bool> = const { Cell::new(false) };
    /// La última cosa que devolvió 0x4372d0 en este hilo si es una bailarina (bit 63: chico), si no 0.
    static LAST_DANCER: Cell<u64> = const { Cell::new(0) };
    /// Las vueltas reales y dónde deja el resultado 0x3eb2130 (el juego de ropa), en curso.
    static OUTFIT_CALLS: RefCell<Vec<(u64, u64)>> = const { RefCell::new(Vec::new()) };
    /// Las vueltas reales y el personaje de 0x21467b0 (lo que pregunta A05C61368D6F8DCA), en curso.
    static FREE_CALLS: RefCell<Vec<(u64, u64)>> = const { RefCell::new(Vec::new()) };
    /// Las vueltas reales de `0x27946f0` desde el pedido de ropa del script, en curso: (vuelta, clave,
    /// hash de 64 bits del modelo, tipo).
    static KEY_CALLS: RefCell<Vec<(u64, u64, u64, u32)>> = const { RefCell::new(Vec::new()) };
    /// La clave de ropa propia que se le pasa al vestir a un chico en lugar del juego de chica.
    static OWN_KEY_COPY: std::cell::UnsafeCell<[u32; 4]> = const { std::cell::UnsafeCell::new([0; 4]) };
}

/// A quiénes se cambia en el pedido, por cuáles (turnándose) y en qué círculo (x, y, radio).
struct SpawnSwap {
    from: HashSet<u32>,
    to: Vec<SpawnTarget>,
    zone: Option<(f32, f32, f32)>,
}

/// Un modelo al que cambiar: su joaat, su índice, el aspecto con sus marcas y su hash de +0xa0 (0 si
/// no se sabe: queda el de antes).
#[derive(Clone, Copy, Debug)]
struct SpawnTarget {
    model: u32,
    index: u32,
    look: u32,
    flags: u32,
    da0: u32,
}

/// De qué modelo a cuáles (el primero que esté cargado) y, si hay, en qué círculo (x, y, radio).
struct Swaps {
    map: HashMap<u32, Vec<u32>>,
    zone: Option<(f32, f32, f32)>,
}

/// Una pieza de ropa puesta: los datos (hash, valor y otro número) y, de la definición, la
/// categoría y el hash del dibujo.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Piece {
    hash: u32,
    value: u32,
    extra: u32,
    category: u32,
    drawable: u64,
}

/// Comprueba el exe, engancha el aplicar ropa y arranca la vuelta por la lista de personajes.
///
/// # Safety
/// `base` es el exe cargado y todavía no corre ningún hilo del juego.
pub unsafe fn install(base: usize) {
    if std::env::var("DELIGHTS_PERSONAJES").is_ok_and(|v| v.trim() == "0") {
        return;
    }
    for (rva, starts) in [
        (APPLY, &APPLY_STARTS[..]),
        (ENTRY, &ENTRY_STARTS[..]),
        (APPEARANCE_FN, &APPEARANCE_STARTS[..]),
        (CREATE, &CREATE_STARTS[..]),
        (MODEL_FN, &MODEL_FN_STARTS[..]),
        (DRESS, &DRESS_STARTS[..]),
        (SPAWN, &SPAWN_STARTS[..]),
    ] {
        // SAFETY: el exe cargado; las RVA caen en su código.
        let found = unsafe { std::slice::from_raw_parts((base + rva) as *const u8, starts.len()) };
        if found != starts {
            tracing::warn!(
                at = format_args!("{:#x}", PREFERRED + rva),
                "personajes: el exe no es el 1.0.2.1 que se conoce; no hay registro"
            );
            return;
        }
    }
    // SAFETY: la promesa de quien llama; el prólogo se comprobó recién (6 bytes: 5 push).
    if let Err(e) = unsafe { enganche::hook_entry(base + APPLY, &APPLY_STARTS[..6], apply_entered) } {
        tracing::warn!(error = %e, "personajes: no se pudo enganchar el aplicar ropa; no hay registro");
        return;
    }
    BASE.store(base, Ordering::Release);
    let swaps = swaps_from_env();
    if !swaps.map.is_empty() {
        let mut list = String::new();
        for (from, to) in &swaps.map {
            let _ = write!(list, "{from:08x}->{} ", to.iter().map(|t| format!("{t:08x}")).collect::<Vec<_>>().join("/"));
        }
        tracing::info!(cambios = %list.trim_end(), zona = ?swaps.zone, "personajes: cambio de modelo pedido");
    }
    let _ = SWAPS.set(swaps);
    match enganche::after_stub(create_returned) {
        Ok(stub) => CREATE_AFTER.store(stub, Ordering::Release),
        Err(e) => tracing::warn!(error = %e, "personajes: no se va a anotar qué personaje sale de cada creación"),
    }
    // SAFETY: la promesa de quien llama; el prólogo se comprobó recién (6 bytes: push r15, r14, r12).
    if let Err(e) = unsafe { enganche::hook_entry(base + CREATE, &CREATE_STARTS[..6], create_entered) } {
        tracing::warn!(error = %e, "personajes: no se pudo enganchar la creación de personajes");
    }
    // SAFETY: como arriba (6 bytes: push r15, r14, r13).
    if let Err(e) = unsafe { enganche::hook_entry(base + DRESS, &DRESS_STARTS[..6], dress_entered) } {
        tracing::warn!(error = %e, "personajes: no se pudo enganchar el vestir personajes");
    }
    let spawn_swap = spawn_swap_from_env();
    if !spawn_swap.to.is_empty() {
        tracing::info!(de = ?spawn_swap.from, a = ?spawn_swap.to, zona = ?spawn_swap.zone, "personajes: cambio en el pedido");
        match enganche::after_stub(spawn_returned) {
            Ok(stub) => SPAWN_AFTER.store(stub, Ordering::Release),
            Err(e) => tracing::warn!(error = %e, "personajes: sin vuelta del pedido no se cambia nada en él"),
        }
    }
    let _ = SPAWN_SWAP.set(spawn_swap);
    let poles: Vec<(f32, f32)> = match std::env::var("DELIGHTS_STRIP_CANOS") {
        Ok(v) if v.trim() == "0" => Vec::new(),
        Ok(v) => v
            .split(';')
            .filter_map(|p| {
                let n: Vec<f32> = p.split(',').filter_map(|x| x.trim().parse().ok()).collect();
                (n.len() >= 2).then(|| (n[0], n[1]))
            })
            .collect(),
        Err(_) => POLES_DEFAULT.to_vec(),
    };
    if !poles.is_empty() {
        tracing::info!(canos = ?poles, "personajes: las bailarinas de los caños se cambian a chico al nacer (v20)");
    }
    let _ = POLES.set(poles);
    if std::env::var("DELIGHTS_PEDIDO_RECORDAR").is_ok_and(|v| v.trim() == "0") {
        SPAWN_REMEMBER.store(false, Ordering::Relaxed);
    }
    if let Some(n) = std::env::var("DELIGHTS_PEDIDO_CADA").ok().and_then(|v| v.trim().parse::<u32>().ok()) {
        SPAWN_EVERY.store(n.max(1), Ordering::Relaxed);
        tracing::info!(cada = n.max(1), "personajes: se cambia uno de cada tantos pedidos");
    }
    if let Some(n) = std::env::var("DELIGHTS_PEDIDO_PRIMEROS").ok().and_then(|v| v.trim().parse::<u32>().ok()) {
        SPAWN_FIRST.store(n, Ordering::Relaxed);
        tracing::info!(primeros = n, "personajes: los primeros pedidos van en orden (DELIGHTS_PEDIDO_PRIMEROS)");
    }
    if let Some(n) = std::env::var("DELIGHTS_PEDIDO_RESERVA").ok().and_then(|v| v.trim().parse::<u32>().ok()) {
        SPAWN_RESERVE.store(n, Ordering::Relaxed);
        tracing::info!(reserva = n, "personajes: los últimos chicos de la lista solo salen si están todos los demás (v27)");
    }
    let seed = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.subsec_nanos() ^ d.as_secs() as u32);
    SPAWN_TURN.store(seed % 9973, Ordering::Relaxed);
    SPAWN_START.store(seed.rotate_left(13) % 9973, Ordering::Relaxed);
    strip_install(base, SPAWN_SWAP.get().is_some_and(|s| !s.to.is_empty()));
    if std::env::var("DELIGHTS_DIAG_ESCENA").is_ok_and(|v| v.trim() == "1") {
        // SAFETY: el exe cargado; la RVA cae en su código.
        let found = unsafe { std::slice::from_raw_parts((base + SCENE_ADD) as *const u8, SCENE_ADD_STARTS.len()) };
        if found == SCENE_ADD_STARTS {
            // SAFETY: la promesa de quien llama; el prólogo se comprobó recién (5 bytes: 4 push).
            match unsafe { enganche::hook_entry(base + SCENE_ADD, &SCENE_ADD_STARTS[..5], scene_add_entered) } {
                Ok(()) => tracing::info!("personajes: se anota quién pone la pieza 0x23 (DELIGHTS_DIAG_ESCENA)"),
                Err(e) => tracing::warn!(error = %e, "personajes: no se pudo enganchar la pieza 0x23"),
            }
        } else {
            tracing::warn!("personajes: la pieza 0x23 no está donde se espera; sin diagnóstico");
        }
        // SAFETY: el exe cargado; la RVA cae en su código.
        let found = unsafe { std::slice::from_raw_parts((base + SCENE_UPDATE) as *const u8, SCENE_UPDATE_STARTS.len()) };
        if found == SCENE_UPDATE_STARTS {
            // SAFETY: la promesa de quien llama; el prólogo se comprobó recién (6 bytes: 3 push).
            if let Err(e) = unsafe { enganche::hook_entry(base + SCENE_UPDATE, &SCENE_UPDATE_STARTS[..6], scene_update_entered) } {
                tracing::warn!(error = %e, "personajes: no se pudo enganchar las escenas");
            }
        }
    }
    if std::env::var("DELIGHTS_DIAG_NATIVOS").is_ok_and(|v| v.trim() == "1") {
        // SAFETY: el exe cargado; la RVA cae en su código.
        let found = unsafe { std::slice::from_raw_parts((base + HANDLE_TO_ENTITY) as *const u8, HANDLE_TO_ENTITY_STARTS.len()) };
        if found != HANDLE_TO_ENTITY_STARTS {
            tracing::warn!("personajes: el paso de número a cosa no está donde se espera; sin diagnóstico de nativos");
        } else {
            match pdata_of(base) {
                Some((at, n)) => {
                    PDATA.store((at as u64) << 32 | n as u64, Ordering::Relaxed);
                    IMAGE_SIZE.store(image_size(base).unwrap_or(0), Ordering::Relaxed);
                }
                None => tracing::warn!("personajes: no se encontró el .pdata del exe; los comandos van sin lugar"),
            }
            match enganche::after_stub(handle_returned) {
                Ok(stub) => {
                    HANDLE_AFTER.store(stub, Ordering::Release);
                    // SAFETY: la promesa de quien llama; el prólogo se comprobó recién (6 bytes: 3 push).
                    match unsafe { enganche::hook_entry(base + HANDLE_TO_ENTITY, &HANDLE_TO_ENTITY_STARTS, handle_entered) } {
                        Ok(()) => {
                            tracing::info!("personajes: se cuentan los comandos del script que tocan bailarinas (DELIGHTS_DIAG_NATIVOS)");
                            install_outfit_hooks(base);
                            let values = std::env::var("DELIGHTS_DIAG_VALORES").unwrap_or_default();
                            if values.trim() == "1" || values.trim() == "2" {
                                FOCUS_ALL.store(values.trim() == "2", Ordering::Relaxed);
                                match enganche::after_stub(native_returned) {
                                    Ok(stub) => {
                                        NATIVE_AFTER.store(stub, Ordering::Release);
                                        tracing::info!("personajes: se anotan las respuestas de los comandos a la bailarina del privado (DELIGHTS_DIAG_VALORES)");
                                    }
                                    Err(e) => tracing::warn!(error = %e, "personajes: no se armó la vuelta de los comandos"),
                                }
                            }
                        }
                        Err(e) => {
                            HANDLE_AFTER.store(0, Ordering::Release);
                            tracing::warn!(error = %e, "personajes: no se pudo enganchar el paso de número a cosa");
                        }
                    }
                }
                Err(e) => tracing::warn!(error = %e, "personajes: no se armó la vuelta del paso de número a cosa"),
            }
        }
    }
    if std::env::var("DELIGHTS_STRIP_MODELO").is_ok_and(|v| v.trim() == "1") {
        // SAFETY: el exe cargado; las dos llamadas caen en su código.
        let (ask, lookup) = unsafe {
            (
                std::slice::from_raw_parts((base + MODEL_ASK_HELPER_CALL) as *const u8, 5),
                std::slice::from_raw_parts((base + MODEL_ASK_LOOKUP_CALL) as *const u8, 5),
            )
        };
        if !enganche::is_call_to(ask, base + MODEL_ASK_HELPER_CALL, base + MODEL_ASK_HELPER)
            || !enganche::is_call_to(lookup, base + MODEL_ASK_LOOKUP_CALL, base + MODEL_LOOKUP)
        {
            tracing::warn!("personajes: la pregunta por el modelo no está donde se espera; los chicos siguen con el suyo");
        } else {
            match enganche::after_stub(model_ask_returned) {
                Ok(stub) => {
                    MODEL_SWAP_AFTER.store(stub, Ordering::Release);
                    // SAFETY: la promesa de quien llama; las dos llamadas se comprobaron recién.
                    let done = unsafe {
                        enganche::redirect_call(base + MODEL_ASK_LOOKUP_CALL, base + MODEL_LOOKUP, model_lookup_entered).and_then(
                            |()| enganche::redirect_call(base + MODEL_ASK_HELPER_CALL, base + MODEL_ASK_HELPER, model_ask_entered),
                        )
                    };
                    match done {
                        Ok(()) => {
                            MODEL_SWAP_ON.store(true, Ordering::Release);
                            tracing::info!("personajes: al script se le dice que los chicos bailarines son del modelo de ella (DELIGHTS_STRIP_MODELO)");
                        }
                        Err(e) => {
                            MODEL_SWAP_AFTER.store(0, Ordering::Release);
                            tracing::warn!(error = %e, "personajes: no se pudo enganchar la pregunta por el modelo");
                        }
                    }
                }
                Err(e) => tracing::warn!(error = %e, "personajes: no se armó la vuelta de la pregunta por el modelo"),
            }
        }
    }
    // SAFETY: como arriba (6 bytes: push r15, r14, r13).
    if let Err(e) = unsafe { enganche::hook_entry(base + SPAWN, &SPAWN_STARTS[..6], spawn_entered) } {
        tracing::warn!(error = %e, "personajes: no se pudo enganchar el armado de pedidos de personajes");
    }
    // v29: `DELIGHTS_PERSONAJES_REGISTRO=corto` deja solo lo de los strippers (el entero llega a 60 MB por
    // partida) y `0` no escribe ninguno.
    let mode = std::env::var("DELIGHTS_PERSONAJES_REGISTRO").map(|v| v.trim().to_ascii_lowercase()).unwrap_or_default();
    LOG_SHORT.store(mode == "corto", Ordering::Relaxed);
    let path = if mode == "0" { None } else { log_path() };
    let file = path.as_ref().and_then(|p| {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        std::fs::OpenOptions::new().create(true).append(true).open(p).ok()
    });
    match (&path, &file) {
        (Some(p), Some(_)) => tracing::info!(archivo = %p.display(), "personajes: registro listo (DELIGHTS_PERSONAJES=0 lo apaga)"),
        _ if mode == "0" => {}
        _ => tracing::warn!("personajes: no se pudo crear el archivo del registro; va solo lo corto al log de Vodka"),
    }
    let out = file.map(std::io::BufWriter::new);
    if let Err(e) = std::thread::Builder::new().name("personajes".into()).spawn(move || scan_loop(base, out)) {
        tracing::warn!(error = %e, "personajes: no arrancó la vuelta por la lista");
    }
}

/// Dónde va el registro.
fn log_path() -> Option<std::path::PathBuf> {
    std::env::var_os("DELIGHTS_PERSONAJES_ARCHIVO").map(std::path::PathBuf::from)
}

/// La hora UTC (hh:mm:ss.mmm), para cruzar con el log de Vodka.
fn clock() -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let s = now.as_secs() % 86_400;
    format!("{:02}:{:02}:{:02}.{:03}", s / 3600, s / 60 % 60, s % 60, now.subsec_millis())
}

/// Antes de que el juego aplique un pedido a un personaje: anota su modelo y las piezas.
unsafe extern "C" fn apply_entered(regs: *mut Regs) {
    // SAFETY: los registros que guardó `enganche`.
    let regs = unsafe { &*regs };
    let base = BASE.load(Ordering::Relaxed);
    if base == 0 {
        return;
    }
    let ped = regs.rcx;
    let request = regs.rdx as u32;
    note_event(ped, request);
    let model = model_of(ped).unwrap_or(0);
    let player = read::<u64>(base + LOCAL_PLAYER) == Some(ped);
    // SAFETY: función del juego comprobada en `install`; solo busca la entrada en la tabla.
    let entry = unsafe { std::mem::transmute::<usize, EntryFn>(base + ENTRY)(request) } as usize;
    let mut pieces = Vec::new();
    if entry != 0 {
        if DUMPED.fetch_add(1, Ordering::Relaxed) < RAW_DUMPS {
            tracing::info!(
                modelo = format_args!("{model:#010x}"),
                pedido = format_args!("{request:#x}"),
                entrada = %hex_words(entry, 0x80),
                "personajes: entrada de pedido (cruda)"
            );
        }
        let count = read::<u32>(entry + REQUEST_COUNT_AT).unwrap_or(0).min(MAX_PIECES);
        if let Some(list) = read::<u64>(entry + REQUEST_PIECES_AT).filter(|&p| plausible(p)) {
            for i in 0..count as usize {
                match read::<[u32; 2]>(list as usize + i * 8) {
                    Some([hash, value]) => pieces.push((hash, value)),
                    None => break,
                }
            }
        }
    }
    let Ok(mut combos) = COMBOS.try_lock() else { return };
    let full = combos.len() >= MAX_COMBOS;
    let key = (model, pieces);
    if let Some(seen) = combos.get_mut(&key) {
        *seen += 1;
        return;
    }
    if full {
        return;
    }
    let mut list = String::new();
    for (hash, value) in &key.1 {
        let _ = write!(list, "{hash:08x}:{value:08x} ");
    }
    tracing::info!(
        modelo = format_args!("{model:#010x}"),
        jugador = player,
        cantidad = key.1.len(),
        piezas = %list.trim_end(),
        "personajes: pedido aplicado"
    );
    combos.insert(key, 1);
}

/// `DELIGHTS_CAMBIO_MODELO=de:a1/a2,...` y `DELIGHTS_CAMBIO_ZONA=x,y,radio`.
fn swaps_from_env() -> Swaps {
    let hex = |s: &str| u32::from_str_radix(s.trim().trim_start_matches("0x"), 16).ok();
    let mut map = HashMap::new();
    if let Ok(v) = std::env::var("DELIGHTS_CAMBIO_MODELO") {
        for pair in v.split(',') {
            let Some((from, to)) = pair.split_once(':') else { continue };
            let to: Vec<u32> = to.split('/').filter_map(hex).collect();
            if let (Some(from), false) = (hex(from), to.is_empty()) {
                map.insert(from, to);
            }
        }
    }
    let zone = std::env::var("DELIGHTS_CAMBIO_ZONA").ok().and_then(|v| {
        let n: Vec<f32> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
        (n.len() == 3).then(|| (n[0], n[1], n[2]))
    });
    Swaps { map, zone }
}

/// `DELIGHTS_PEDIDO_A=joaat:indice:aspecto:marcas[:da0]/...`, `DELIGHTS_PEDIDO_DE=joaat,...` (si no está,
/// las dos bailarinas del club) y `DELIGHTS_PEDIDO_ZONA=x,y,radio`.
fn spawn_swap_from_env() -> SpawnSwap {
    let hex = |s: &str| u32::from_str_radix(s.trim().trim_start_matches("0x"), 16).ok();
    let to: Vec<SpawnTarget> = std::env::var("DELIGHTS_PEDIDO_A")
        .unwrap_or_default()
        .split('/')
        .filter_map(|t| {
            let n: Vec<u32> = t
                .split(':')
                .enumerate()
                .map(|(i, s)| if i == 1 && s.trim() == "?" { Some(INDEX_UNKNOWN) } else { hex(s) })
                .collect::<Option<_>>()?;
            match n[..] {
                [model, index, look, flags] => Some(SpawnTarget { model, index, look, flags, da0: 0 }),
                [model, index, look, flags, da0] => Some(SpawnTarget { model, index, look, flags, da0 }),
                _ => None,
            }
        })
        .filter(|t| t.index <= INDEX_UNKNOWN)
        .collect();
    let from = match std::env::var("DELIGHTS_PEDIDO_DE") {
        Ok(v) => v.split([',', '/']).filter_map(hex).collect(),
        Err(_) => HashSet::from([0x7795_8696, 0xe61d_b54c]),
    };
    let zone = std::env::var("DELIGHTS_PEDIDO_ZONA").ok().and_then(|v| {
        let n: Vec<f32> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
        (n.len() == 3).then(|| (n[0], n[1], n[2]))
    });
    SpawnSwap { from, to, zone }
}

/// Antes de armar el pedido de un personaje: lo anota y, si es de un modelo a cambiar, cambia en los
/// datos el modelo, el aspecto y el hash de +0xa0 mientras dura el armado (el pedido se los copia).
unsafe extern "C" fn spawn_entered(regs: *mut Regs) {
    // SAFETY: los registros que guardó `enganche` y su lugar de vuelta en la pila.
    let regs = unsafe { &mut *regs };
    let stack_at = (&raw const regs.ret) as usize;
    let after = SPAWN_AFTER.load(Ordering::Relaxed);
    let data = regs.rdx as usize;
    let Ok(restore) = std::panic::catch_unwind(move || spawn_request(data, stack_at, after != 0)) else {
        return;
    };
    if restore.is_empty() {
        return;
    }
    SPAWN_CALLS.with(|c| c.borrow_mut().push((regs.ret, restore)));
    regs.ret = after as u64;
}

/// Cuando vuelve el armado del pedido: los datos quedan como estaban.
unsafe extern "C" fn spawn_returned(_rax: u64, slot: *mut u64) {
    let Some((ret, restore)) = SPAWN_CALLS.with(|c| c.borrow_mut().pop()) else {
        std::process::abort();
    };
    // SAFETY: el lugar de la vuelta real en la pila, que da el stub.
    unsafe { *slot = ret };
    for (at, value) in restore {
        // SAFETY: campos de los datos de esta misma llamada, que se cambiaron al entrar.
        unsafe { (at as *mut u32).write_unaligned(value) };
    }
}

/// Lo que se eligió para cada pedido (modelo y aspecto) en la última media hora: por cada uno, `Some(destino)`
/// o `None` (quedó como estaba), cuándo nació, cuándo se usó y dónde. `DELIGHTS_PEDIDO_RECORDAR=0` lo apaga.
static SPAWN_PICKS: LazyLock<Mutex<HashMap<(u32, u32), Vec<Remembered>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static SPAWN_REMEMBER: AtomicBool = AtomicBool::new(true);

struct Remembered {
    pick: Option<usize>,
    born: Instant,
    used: Instant,
    pos: [f32; 3],
}

/// Dentro de una misma tanda (el club pide a todas juntas al entrar) dos pedidos con el mismo modelo y
/// aspecto son dos bailarinas distintas.
const SAME_BURST: Duration = Duration::from_secs(3);

/// Qué se recuerda de un pedido del club (modelo y aspecto de la chica).
enum Recall {
    /// Bailarina nueva (no se pidió antes, o es de la misma tanda).
    New,
    /// La misma bailarina que antes, pero su chico está en el club ahora: es otra con el mismo aspecto.
    Taken,
    /// La misma bailarina que antes: lo que se le dio (`None` = quedó chica).
    Same(Option<usize>),
}

/// El club vuelve a pedir a la misma bailarina (mismo modelo y aspecto) cuando la rearma: sale la misma
/// persona que antes, chico o chica (la más cercana, si hay varias con ese aspecto). En la misma tanda,
/// en cambio, cada pedido repetido es otra bailarina. v27: el mismo chico solo si no está ya en el club
/// (`free`); hasta la v26 lo daba igual y salían dos iguales.
fn recall(model: u32, look: u32, pos: [f32; 3], free: &dyn Fn(usize) -> bool) -> Recall {
    if !SPAWN_REMEMBER.load(Ordering::Relaxed) {
        return Recall::New;
    }
    let Ok(mut picks) = SPAWN_PICKS.lock() else { return Recall::New };
    let now = Instant::now();
    picks.retain(|_, v| {
        v.retain(|r| now.duration_since(r.used) < Duration::from_secs(1800));
        !v.is_empty()
    });
    let Some(list) = picks.get_mut(&(model, look)) else { return Recall::New };
    if list.iter().any(|r| now.duration_since(r.born) < SAME_BURST) {
        return Recall::New;
    }
    let far = |r: &Remembered| {
        let d = [r.pos[0] - pos[0], r.pos[1] - pos[1], r.pos[2] - pos[2]];
        let d = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
        if d.is_nan() { f32::MAX } else { d }
    };
    let nearest = list
        .iter()
        .enumerate()
        .filter(|(_, r)| r.pick.is_some_and(|i| free(i)))
        .min_by(|a, b| far(a.1).total_cmp(&far(b.1)))
        .map(|(k, _)| k);
    if list.is_empty() {
        return Recall::New;
    }
    match nearest.and_then(|k| list.get_mut(k)) {
        Some(r) => {
            r.used = now;
            r.pos = pos;
            Recall::Same(r.pick)
        }
        None => Recall::Taken,
    }
}

/// Anota lo que se le dio a un pedido nuevo del club (a lo sumo 16 por modelo y aspecto).
fn remember(model: u32, look: u32, pick: Option<usize>, pos: [f32; 3]) {
    if !SPAWN_REMEMBER.load(Ordering::Relaxed) {
        return;
    }
    let Ok(mut picks) = SPAWN_PICKS.lock() else { return };
    let now = Instant::now();
    let list = picks.entry((model, look)).or_default();
    if list.len() >= 16 {
        list.remove(0);
    }
    list.push(Remembered { pick, born: now, used: now, pos });
}

/// v24: si no hay ninguna tanga con bulto cargada (según la vuelta de hace menos de 3 s) y hace más de
/// 10 s que no se mandó a nadie por eso, el pedido va a un chico de los modelos que la traen (el del yate
/// y Mario, los primeros `first` de la lista). v27: cualquiera de esos modelos que no esté en el club;
/// hasta la v26 eran siempre los mismos dos chicos, y salían repetidos.
fn thong_wanted(first: usize, len: usize) -> bool {
    if first == 0 || first > len || THONG_READY.load(Ordering::Relaxed) {
        return false;
    }
    let ms = u64::try_from(STRIP_EPOCH.elapsed().as_millis()).unwrap_or(u64::MAX);
    if ms.saturating_sub(THONG_CHECKED_MS.load(Ordering::Relaxed)) > 3_000 {
        return false;
    }
    let last = REFILL_MS.load(Ordering::Relaxed);
    last == 0 || ms.saturating_sub(last) >= 10_000
}

/// v27: el chico para un pedido del club, sin repetir nunca uno que ya está. Devuelve el lugar en la
/// lista y por qué:
/// 1. El club rearma a un bailarín con el aspecto de un chico (lo leyó de él): ese chico, si no está
///    (` mismo_chico`).
/// 2. La misma bailarina que antes (`recall`): el mismo chico, si no está (` recordado`).
/// 3. Los primeros `DELIGHTS_PEDIDO_PRIMEROS` pedidos, en orden (traen la tanga y el kit), si están libres.
/// 4. Sin tanga con bulto cargada: un chico libre de los modelos que la traen (` por_la_tanga`).
/// 5. El que nunca salió o hace más que no sale (`fresh_boy`).
/// 6. Si están todos (más bailarinas que chicos), el que salió hace más tiempo (` repetido_por_falta`).
///
/// Un chico pedido hace un momento en el mismo lugar (`SAME_SPOT_SQ`; hasta la v27, 1,5 m) y todavía sin
/// nacer cuenta como libre para 1 y 2: es el mismo pedido que el club repite.
fn choose_boy(s: &SpawnSwap, model: u32, look: u32, pos: [f32; 3], first: usize) -> (Option<usize>, String) {
    let len = s.to.len();
    if len == 0 {
        return (None, String::new());
    }
    let _one = CHOOSE_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let states = boy_states(s);
    let last = last_given();
    let near = |i: usize| {
        last.get(i).copied().flatten().is_some_and(|(_, p)| {
            let d = [p[0] - pos[0], p[1] - pos[1], p[2] - pos[2]];
            d[0] * d[0] + d[1] * d[1] + d[2] * d[2] < SAME_SPOT_SQ
        })
    };
    let usable = |i: usize| s.to.get(i).and_then(target_index).is_some();
    let free_or_retry = |i: usize| {
        usable(i) && (states[i] == BoyState::Free || (states[i] == BoyState::Unborn && near(i)))
    };
    let taken = states.iter().filter(|&&st| st != BoyState::Free).count();
    let tail = |why: &str| format!("{why} ocupados={taken}/{len}");
    // 1. Rearmado con el aspecto de un chico.
    if let Some(i) = (0..len)
        .filter(|&i| s.to[i].look == look && free_or_retry(i))
        .max_by_key(|&i| last.get(i).copied().flatten().map(|l| l.0))
    {
        note_given(i, pos);
        return (Some(i), tail(" mismo_chico"));
    }
    // 2. La misma bailarina que antes.
    let mut why = "";
    match recall(model, look, pos, &free_or_retry) {
        Recall::Same(Some(i)) => {
            note_given(i, pos);
            return (Some(i), tail(" recordado"));
        }
        Recall::Taken => why = " recordado_ocupado",
        Recall::Same(None) | Recall::New => {}
    }
    // 3. Los primeros, en orden.
    let n = SPAWN_COUNT.fetch_add(1, Ordering::Relaxed) as usize;
    let mut pick = (n < first && first < len && states.get(n) == Some(&BoyState::Free) && usable(n)).then_some(n);
    // 4. Sin tanga cargada: uno de los modelos que la traen.
    if pick.is_none() && thong_wanted(first, len) {
        let carriers: Vec<u32> = s.to.iter().take(first).map(|t| t.model).collect();
        pick = fresh_boy(s, &states, &|i| carriers.contains(&s.to[i].model));
        if pick.is_some() {
            let ms = u64::try_from(STRIP_EPOCH.elapsed().as_millis()).unwrap_or(u64::MAX);
            REFILL_MS.store(ms.max(1), Ordering::Relaxed);
            why = " por_la_tanga";
        }
    }
    // 5. El que hace más que no sale.
    if pick.is_none() {
        pick = fresh_boy(s, &states, &|_| true);
    }
    // 6. Están todos: primero uno pedido que todavía no nació (el más viejo; muchos pedidos no nacen
    // nunca), y si no, el vivo que se dio más lejos de acá.
    if pick.is_none() {
        let far = |i: usize| {
            last.get(i).copied().flatten().map_or(f32::MAX, |(_, p)| {
                let d = [p[0] - pos[0], p[1] - pos[1], p[2] - pos[2]];
                let d = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
                if d.is_nan() { f32::MAX } else { d }
            })
        };
        pick = (0..len)
            .filter(|&i| usable(i) && states[i] == BoyState::Unborn)
            .min_by_key(|&i| last.get(i).copied().flatten().map(|l| l.0));
        why = " repetido_por_falta_sin_nacer";
        if pick.is_none() {
            pick = (0..len).filter(|&i| usable(i)).max_by(|&a, &b| far(a).total_cmp(&far(b)));
            why = " repetido_por_falta_lejos";
        }
    }
    if let Some(i) = pick {
        note_given(i, pos);
    }
    remember(model, look, pick, pos);
    (pick, tail(why))
}

/// Anota un pedido y, si corresponde, cambia los datos; devuelve lo que hay que restituir al volver.
fn spawn_request(data: usize, stack_at: usize, can_patch: bool) -> Vec<(usize, u32)> {
    let mut restore = Vec::new();
    let Some([look, model, flags]) = read::<[u32; 3]>(data + 0x54) else { return restore };
    let index = read::<u32>(data + 0xc).unwrap_or(u32::MAX);
    let pos = read::<[f32; 3]>(data + 0x40).unwrap_or([f32::NAN; 3]);
    let swap = SPAWN_SWAP.get();
    let wanted = swap.is_some_and(|s| s.from.contains(&model));
    let first = SPAWNS_LOGGED.load(Ordering::Relaxed) < SPAWNS_TO_LOG;
    if !wanted && !first {
        return restore;
    }
    let mut line = format!(
        "pedido modelo={model:08x} indice={:#x} aspecto={look:08x}:{flags:08x} da0={:#x} pos={:.1},{:.1},{:.1} datos={data:#x}",
        index & MODEL_INDEX_MASK,
        read::<u32>(data + 0xa0).unwrap_or(u32::MAX),
        pos[0],
        pos[1],
        pos[2]
    );
    // v20: en los caños el pedido queda de chica (cambiado a un chico no nace) y se cambia al nacer.
    let pole = wanted && pole_at(pos);
    if pole {
        line.push_str(" caño_se_cambia_al_nacer");
    }
    if let (Some(s), true) = (swap, wanted && !pole && can_patch && plausible(data as u64)) {
        let inside = match s.zone {
            Some((x, y, r)) => (pos[0] - x) * (pos[0] - x) + (pos[1] - y) * (pos[1] - y) <= r * r,
            None => true,
        };
        let turn = if inside { SPAWN_TURN.fetch_add(1, Ordering::Relaxed) } else { 0 };
        let every = SPAWN_EVERY.load(Ordering::Relaxed);
        let first = SPAWN_FIRST.load(Ordering::Relaxed) as usize;
        // v27: sin repetir nunca un chico que ya está en el club (`choose_boy`). Con `DELIGHTS_PEDIDO_CADA`
        // (pruebas) los que no tocan quedan como estaban.
        let (choice, said) = if !inside || (every > 1 && turn % every != 0) {
            (None, String::new())
        } else {
            choose_boy(s, model, look, pos, first)
        };
        if !inside {
            line.push_str(" fuera_de_zona");
        } else if choice.is_none() {
            let _ = write!(line, " sin_cambio turno={turn}{said}");
        } else if let Some((t, index)) = choice.and_then(|c| s.to.get(c)).and_then(|t| Some((*t, target_index(t)?))) {
            let da0_before = read::<u32>(data + 0xa0).unwrap_or(0);
            let mut fields = vec![
                (data + 0xc, MODEL_INDEX_MASK, index),
                (data + 0x54, u32::MAX, t.look),
                (data + 0x58, u32::MAX, t.model),
                (data + 0x5c, u32::MAX, t.flags),
            ];
            if t.da0 != 0 {
                fields.push((data + 0xa0, u32::MAX, t.da0));
            }
            for (at, mask, new) in fields {
                if let Some(v) = read::<u32>(at) {
                    restore.push((at, v));
                    // SAFETY: un campo de los datos de este armado, que solo lee; se devuelve al volver.
                    unsafe { (at as *mut u32).write_unaligned((v & !mask) | (new & mask)) };
                }
            }
            let _ = write!(line, " cambiado_a={:08x} aspecto_nuevo={:08x}:{:08x} turno={turn}{said}", t.model, t.look, t.flags);
            note_pending(pos, t.model, t.look, turn, look);
            dump_da0(da0_before);
            dump_da0(t.da0);
        }
    }
    let _ = write!(line, " pila=[{}]", callers(BASE.load(Ordering::Relaxed), stack_at));
    if first {
        SPAWNS_LOGGED.fetch_add(1, Ordering::Relaxed);
        let _ = write!(line, " datos_crudos={}", hex_words(data, 0xc0));
    }
    queue(line);
    restore
}

/// Antes de crear un personaje: anota el modelo y quién lo pide y, si corresponde, lo cambia.
unsafe extern "C" fn create_entered(regs: *mut Regs) {
    // SAFETY: los registros que guardó `enganche` y su lugar de vuelta en la pila.
    let regs = unsafe { &mut *regs };
    let stack_at = (&raw const regs.ret) as usize;
    CREATE_THREAD.store(thread_id(), Ordering::Relaxed);
    let _ = std::panic::catch_unwind(|| prepare_poles(BASE.load(Ordering::Acquire)));
    let after = CREATE_AFTER.load(Ordering::Relaxed);
    let Ok((line, model, restore)) =
        std::panic::catch_unwind(AssertUnwindSafe(|| creation(regs, stack_at, after != 0)))
    else {
        return;
    };
    if after == 0 {
        queue(line);
        return;
    }
    if TYPE_AS_DANCER.load(Ordering::Relaxed) && (line.contains(" stripper=") || line.contains(" copia_de=")) {
        TYPE_NOTE.store(0, Ordering::Relaxed);
        STRIPPER_CREATING.store(thread_id(), Ordering::Release);
    }
    CREATE_CALLS.with(|c| c.borrow_mut().push((regs.ret, line, model, restore)));
    regs.ret = after as u64;
}

/// Al buscar la variante del tipo con que nace un personaje (`0x376f410`; rdx = &tipo base, r8 = los
/// datos que armó `0xb4b2c0` en su pila): si es un stripper que se está creando en este hilo, la base
/// pasa a ser la de las bailarinas. Solo se escribe ese número, que es de la pila de quien llama.
unsafe extern "C" fn type_resolve_entered(regs: *mut Regs) {
    let who = STRIPPER_CREATING.load(Ordering::Acquire);
    if who == 0 || who != thread_id() {
        return;
    }
    // SAFETY: los registros que guardó `enganche`.
    let regs = unsafe { &mut *regs };
    let (base_at, data) = (regs.rdx as usize, regs.r8 as usize);
    if !plausible(base_at as u64) || !plausible(data as u64) {
        return;
    }
    // SAFETY: `0xb4b2c0` (la única que llama) pasa en rdx y r8 dos lugares de su propia pila: el tipo
    // base (u32) y los datos (+0 u8 sexo, +4 u32 categoría, +8 u32).
    unsafe {
        let kind = (base_at as *const u32).read_unaligned();
        let sex = (data as *const u8).read();
        let category = (data as *const u32).add(1).read_unaligned();
        let other = (data as *const u32).add(2).read_unaligned();
        TYPE_NOTE.store(
            u64::from(kind) << 32
                | 1 << 31
                | u64::from(sex & 0x7f) << 24
                | u64::from(category & 0xff) << 16
                | u64::from(other & 0xffff),
            Ordering::Relaxed,
        );
        (base_at as *mut u32).write_unaligned(DANCER_TYPE_KEY);
    }
}

/// Cuando vuelve la creación: devuelve los datos de creación como estaban y anota el personaje que
/// salió (nulo si no se pudo).
unsafe extern "C" fn create_returned(rax: u64, slot: *mut u64) {
    let Some((ret, line, model, restore)) = CREATE_CALLS.with(|c| c.borrow_mut().pop()) else {
        std::process::abort();
    };
    // SAFETY: el lugar de la vuelta real en la pila, que da el stub.
    unsafe { *slot = ret };
    for (at, value) in restore {
        // SAFETY: campos de los datos de creación de esta misma llamada, que se cambiaron al entrar.
        unsafe { (at as *mut u32).write_unaligned(value) };
    }
    let me = thread_id();
    let typed = STRIPPER_CREATING.compare_exchange(me, 0, Ordering::AcqRel, Ordering::Relaxed).is_ok();
    let note = if typed { TYPE_NOTE.swap(0, Ordering::Relaxed) } else { 0 };
    let _ = std::panic::catch_unwind(|| {
        let type_note = match (typed, note) {
            (false, _) => String::new(),
            (true, 0) => " tipo_al_nacer=sin_pasar".to_string(),
            (true, n) => format!(
                " tipo_al_nacer=base:{:08x}->c254e0af,sexo:{},categoria:{},+8:{:#x}",
                n >> 32,
                n >> 24 & 0x7f,
                n >> 16 & 0xff,
                n & 0xffff
            ),
        };
        if rax != 0 && model != 0 {
            if let Ok(mut alive) = ALIVE.lock() {
                alive.insert(model);
            }
        }
        if rax != 0 {
            if let Ok(mut swapped) = SWAPPED.lock() {
                if line.contains(" cambiado_a=") {
                    swapped.insert(rax);
                } else {
                    swapped.remove(&rax);
                }
            }
        }
        // Qué ropa tiene ya al salir de la creación (si la trae armada de antes o se la ponen después).
        let mut after = String::new();
        if rax != 0 {
            let pieces = appearance(BASE.load(Ordering::Relaxed), rax).map(pieces_of);
            match pieces {
                Some(p) if line.contains(" cambiado_a=") => {
                    let _ = write!(after, " piezas_al_crear={} [{}]", p.len(), fmt_pieces(p.iter()));
                }
                Some(p) => {
                    let _ = write!(after, " piezas_al_crear={}", p.len());
                }
                None => after.push_str(" piezas_al_crear=sin_componente"),
            }
        }
        queue(format!("{line} ped={rax:#x}{after}{type_note}"));
        let pick = line.split(" stripper=").nth(1).and_then(|s| s.split(' ').next()).and_then(|s| s.parse::<u32>().ok());
        let copy_of = line
            .split(" copia_de=0x")
            .nth(1)
            .and_then(|s| s.split(' ').next())
            .and_then(|s| u64::from_str_radix(s, 16).ok());
        let look = line
            .split(" aspecto_chico=")
            .nth(1)
            .and_then(|s| s.split(' ').next())
            .and_then(|s| u32::from_str_radix(s, 16).ok())
            .unwrap_or(0);
        let girl_set = line
            .split(" juego_chica=")
            .nth(1)
            .and_then(|s| s.split(' ').next())
            .and_then(|s| u32::from_str_radix(s, 16).ok())
            .unwrap_or(0);
        note_created(rax, model, pick, look, copy_of, line.contains(" copia_chica"), girl_set);
    });
}

/// Cuando el juego viste a un personaje con un aspecto armado: quién, con qué clave y desde dónde.
unsafe extern "C" fn dress_entered(regs: *mut Regs) {
    // SAFETY: los registros que guardó `enganche` y su lugar de vuelta en la pila.
    let regs = unsafe { &mut *regs };
    let stack_at = (&raw const regs.ret) as usize;
    let (ped, key, mode, r9) = (regs.rcx, regs.rdx as usize, regs.r8 as u8, regs.r9 as u32);
    note_event(ped, NO_REQUEST);
    if let Ok(Some(own)) = std::panic::catch_unwind(|| own_dress(ped, key, mode)) {
        regs.rdx = own;
    }
    let _ = std::panic::catch_unwind(move || {
        let base = BASE.load(Ordering::Relaxed);
        let swapped = SWAPPED.lock().is_ok_and(|s| s.contains(&ped));
        let model = model_of(ped).unwrap_or(0);
        // La clave es la misma terna que llega a la creación en rdx: {aspecto, joaat, marcas}.
        if let (false, 0, Some([look, joaat, flags])) = (swapped, mode, read::<[u32; 3]>(key)) {
            // Solo los de gente común (marcas xx0404; los animales llevan xx0414 y los
            // protagonistas ff0f0403).
            if joaat == model && model != 0 && flags & 0xffff == 0x0404 && flags >> 16 & 0xff != 0x0f {
                remember_look(model, (look, flags));
            }
        }
        let before = appearance(base, ped).map_or(-1, |a| pieces_of(a).len() as i64);
        queue(format!(
            "viste ped={ped:#x} modelo={:08x} clave={:016x}:{:08x}:{:02x} modo={mode:#x} r9={r9:#x} cambiado={} piezas_antes={before} pila=[{}]",
            model_of(ped).unwrap_or(0),
            read::<u64>(key).unwrap_or(0),
            read::<u32>(key + 8).unwrap_or(0),
            read::<u8>(key + 0xa).unwrap_or(0),
            u8::from(swapped),
            callers(base, stack_at)
        ));
    });
}

/// Al vestir a alguien: anota las claves de ropa propia (la de cada stripper sirve para reconocer su
/// copia) y, si el script le pide a un chico bailarín un juego de ropa de chica, anota el pedido y
/// devuelve dónde está su propia clave, para vestirlo con esa.
fn own_dress(ped: u64, key: usize, mode: u8) -> Option<u64> {
    let [look, id, flags] = read::<[u32; 3]>(key)?;
    let slot = pool_index(ped);
    if flags == OWN_FLAGS {
        if let Some(i) = slot {
            OWN_KEY[i].store(u64::from(look) | u64::from(id) << 32, Ordering::Relaxed);
        }
        let stripper = STRIPPERS.try_lock().is_ok_and(|m| m.contains_key(&ped))
            || ROLE_PEDS.try_lock().is_ok_and(|m| m.contains_key(&ped));
        if mode == 2 && stripper {
            if let Ok(mut keys) = STRIPPER_KEYS.lock() {
                if keys.len() >= MAX_STRIPPER_KEYS && !keys.contains_key(&id) {
                    keys.clear();
                }
                keys.insert(id, (ped, model_of(ped).unwrap_or(0)));
            }
        }
        return None;
    }
    let model = model_of(ped).unwrap_or(0);
    if mode == 2 && flags & 0xffff == 0x0404 && id == model && ORIGINAL_DANCERS.contains(&model) {
        // Un juego que el script le pide a una chica (por ejemplo el de en tetas del privado).
        if let Ok(mut sets) = REQUESTED_SETS.lock() {
            if sets.len() < 256 {
                sets.insert(look);
            }
        }
        return None;
    }
    let i = slot?;
    if mode == 0 {
        // Alguien nuevo en ese lugar, con ropa de la gente común (v23: se anota esa clave, por si el
        // club le pide un juego de chica antes de que lo vistamos).
        OWN_KEY[i].store(0, Ordering::Relaxed);
        BIRTH_KEY[i].store(u64::from(look) | u64::from(id) << 32, Ordering::Relaxed);
        BIRTH_FLAGS[i].store(flags, Ordering::Relaxed);
        return None;
    }
    // La clave puede venir con el modelo de la bailarina (v17: el pedido de la ropa en tetas se arma
    // con su guardarropa) y con el bit 4 de las marcas.
    if mode != 2
        || flags & 0xffef != 0x0404
        || !(id == model || ORIGINAL_DANCERS.contains(&id))
        || !KEEP_OWN_LOOK.load(Ordering::Relaxed)
    {
        return None;
    }
    if watch_slot(ped).map(|w| w.1).or(birth_slot(ped)) != Some(true) {
        return None;
    }
    WANTED_SET[i].store(look, Ordering::Relaxed);
    if look == TOPLESS_SET.load(Ordering::Relaxed) || id != model {
        // El club la desviste (a ellas les saca el corpiño): al chico se le saca el chaleco.
        if let Ok(mut v) = VEST_OFF.lock() {
            if v.len() < 64 {
                v.push(ped);
            }
        }
    }
    let own = OWN_KEY[i].load(Ordering::Relaxed);
    if own == 0 {
        // v23: todavía no lo vestimos (espera la tanga). Pasar el juego de chica le ponía la cabeza, el
        // pelo y el cuerpo de ella, y después lo vestíamos encima: el del caño quedaba «mitad mujer»,
        // con 51 piezas, y su privado salía vacío. Se le deja la ropa con la que nació.
        let birth = BIRTH_KEY[i].load(Ordering::Relaxed);
        if birth >> 32 == u64::from(model) && birth as u32 != 0 {
            let birth_flags = BIRTH_FLAGS[i].load(Ordering::Relaxed);
            let at = OWN_KEY_COPY
                .try_with(|k| {
                    // SAFETY: el lugar es de este hilo y solo se usa acá, mientras dura esta llamada a vestir.
                    unsafe { *k.get() = [birth as u32, model, birth_flags, 0] };
                    k.get() as u64
                })
                .ok()?;
            queue(format!(
                "juego pedido ped={ped:#x} modelo={model:08x} juego={look:08x}:{flags:08x} a un chico todavía sin vestir: se le deja la ropa con la que nació {:08x}:{birth_flags:08x}",
                birth as u32
            ));
            return Some(at);
        }
        queue(format!(
            "juego pedido ped={ped:#x} modelo={model:08x} juego={look:08x}:{flags:08x} a un chico sin ropa propia anotada: pasa"
        ));
        return None;
    }
    let at = OWN_KEY_COPY
        .try_with(|k| {
            // SAFETY: el lugar es de este hilo y solo se usa acá, mientras dura esta llamada a vestir.
            unsafe { *k.get() = [own as u32, (own >> 32) as u32, OWN_FLAGS, 0] };
            k.get() as u64
        })
        .ok()?;
    queue(format!(
        "juego pedido ped={ped:#x} modelo={model:08x} juego={look:08x}:{flags:08x} -> se le deja su ropa {:08x}:{:08x} y se le contesta {look:08x}",
        own as u32,
        own >> 32
    ));
    Some(at)
}

/// Lo que hace la creación enganchada: devuelve la línea para el archivo, el modelo que se crea y los
/// campos de los datos de creación que hay que devolver (solo se tocan si `can_restore`).
fn creation(regs: &mut Regs, stack_at: usize, can_restore: bool) -> (String, u32, Vec<(usize, u32)>) {
    let base = BASE.load(Ordering::Relaxed);
    let index = regs.rcx as u32 & MODEL_INDEX_MASK;
    let model = model_of_index(base, index).unwrap_or(0);
    if model != 0 {
        if let Ok(mut known) = INDEX_OF.lock() {
            known.insert(model, index);
        }
    }
    let params = regs.r9 as usize;
    // En los datos de creación, desde +0x10 la orientación y en +0x40 la posición (así los copia
    // `0xb4a300` al personaje).
    let pos = read::<[f32; 3]>(params + 0x40).unwrap_or([f32::NAN; 3]);
    let mut line = format!(
        "crea modelo={model:08x} indice={index:#x} pos={:.1},{:.1},{:.1} datos={params:#x} datos_modelo={:#x}",
        pos[0],
        pos[1],
        pos[2],
        read::<u32>(params + 0xc).unwrap_or(u32::MAX)
    );
    if let Some([look, id, flags]) = plausible(regs.rdx).then(|| read::<[u32; 3]>(regs.rdx as usize)).flatten() {
        if let Some((pick, d, girl_set)) = take_pending(model, look, pos) {
            let _ = write!(line, " stripper={pick} a={d:.1} aspecto_chico={look:08x} juego_chica={girl_set:08x}");
        } else if flags == OWN_FLAGS {
            // La copia de un stripper (el club la arma para el baile privado). Hasta la v13 traía la
            // misma id de ropa propia; ahora el juego le arma un pedido nuevo (otra id) copiando lo
            // puesto sin lo de la persona (cabeza, ojos, pelo: por eso salía con la cara rota o pelada y
            // el club no la trataba como bailarina). Se la reconoce también por el modelo y el chico
            // elegido (nace sin d98 ni da0, como las copias del privado) y se la viste con la clave del
            // original, que desde la v18 lleva todo (v18).
            let by_id = STRIPPER_KEYS.lock().ok().and_then(|k| k.get(&id).copied()).filter(|o| o.1 == model).map(|o| o.0);
            let bare = read::<u64>(params + 0x98) == Some(0) && read::<u32>(params + 0xa0) == Some(0);
            let found = by_id.map(|o| (o, "por_id")).or_else(|| bare.then(|| private_original(model)).flatten());
            if let Some((original, why)) = found {
                let _ = write!(line, " copia_de={original:#x} original_por={why}");
                let own = pool_index(original).map_or(0, |o| OWN_KEY[o].load(Ordering::Relaxed));
                if own != 0 && COPY_OWN_KEY.load(Ordering::Relaxed) && own != (u64::from(look) | u64::from(id) << 32) {
                    // SAFETY: la copia de {u32, joaat, u32} que quien llama armó para esta llamada.
                    unsafe { (regs.rdx as *mut [u32; 3]).write_unaligned([own as u32, (own >> 32) as u32, OWN_FLAGS]) };
                    let _ = write!(line, " clave_del_original={:08x}:{:08x} traia={look:08x}:{id:08x}", own as u32, own >> 32);
                }
            }
        }
    }
    // r8: algo con, en +8, el personaje del que se copia el aspecto (puntero con 4 bits de marcas).
    let source_ref = regs.r8 as usize;
    let source = if source_ref == 0 {
        0
    } else {
        read::<u64>(source_ref + 8).map(|v| v & !0xf).filter(|&p| plausible(p)).unwrap_or(0)
    };
    let _ = write!(line, " r8={source_ref:#x} fuente={source:#x}");
    if source != 0 {
        let _ = write!(
            line,
            " fuente_modelo={:08x} fuente_piezas={}",
            model_of(source).unwrap_or(0),
            appearance(base, source).map(pieces_of).map_or(0, |p| p.len())
        );
    }
    // +0x98 (puntero) va a +0x50 del componente que arma `0xb4aad0`; +0xa0 es un hash que busca.
    let d98 = read::<u64>(params + 0x98).unwrap_or(0);
    let da0 = read::<u32>(params + 0xa0).unwrap_or(u32::MAX);
    let _ = write!(
        line,
        " d94={:#x} d164={:#x} d98={d98:#x} da0={da0:#x}",
        read::<u32>(params + 0x94).unwrap_or(u32::MAX),
        read::<u32>(params + 0x164).unwrap_or(u32::MAX)
    );
    // Sin d98 ni da0 nacen las copias del baile privado (y algunos protagonistas).
    if d98 == 0 && da0 == 0 && ORIGINAL_DANCERS.contains(&model) {
        let _ = write!(line, " copia_chica");
    }
    let mut made = model;
    let mut restore = Vec::new();
    let mut swap = swap_for(model, pos);
    // v20: la bailarina de un caño se pidió como chica; acá pasa a ser un chico ya cargado, con la clave
    // con que el juego viste a los chicos del club ({aspecto del chico, su joaat, las marcas de ella}).
    if swap.is_none() && ORIGINAL_DANCERS.contains(&model) && pole_at(pos) {
        let key = plausible(regs.rdx).then(|| read::<[u32; 3]>(regs.rdx as usize)).flatten().filter(|k| k[1] == model);
        match (key, key.and_then(|_| pole_pick(pos))) {
            (Some([girl_look, _, hers]), Some((to, to_index, look, own, from))) => {
                // v31: con las marcas de él, las mismas con que se pidió su ropa.
                let flags = if own != 0 { own } else { hers };
                swap = Some((to, to_index, (look, flags)));
                let pick = SPAWN_TURN.fetch_add(1, Ordering::Relaxed);
                let _ = write!(line, " caño stripper={pick} a=0.0 aspecto_chico={look:08x} juego_chica={girl_look:08x}");
                match from {
                    "preparado" => line.push_str(" chico_preparado"),
                    "reciente" => line.push_str(" chico_reciente_con_modelo_cargado"),
                    "receta" => line.push_str(" chico_con_receta_y_modelo_cargado"),
                    _ => line.push_str(" chico_libre_con_modelo_cargado"),
                }
            }
            (None, _) => line.push_str(" caño_sin_clave"),
            (_, None) => line.push_str(" caño_sin_chico_cargado"),
        }
    }
    if let Some((to, to_index, (look, flags))) = swap {
        regs.rcx = (regs.rcx & !u64::from(MODEL_INDEX_MASK)) | u64::from(to_index);
        made = to;
        let _ = write!(line, " cambiado_a={to:08x}");
        // rdx trae la clave con que después se lo viste, {aspecto, joaat, marcas} (una copia en la
        // pila de quien llama, que el personaje se guarda): va la de alguien de `to` recién vestido,
        // que está cargada. Con el aspecto de la mujer y el joaat del hombre no hay nada y queda sin
        // piezas.
        let key_at = regs.rdx as usize;
        if plausible(regs.rdx) && read::<u32>(key_at + 4) == Some(model) {
            // SAFETY: la copia de {u32, joaat, u32} que quien llama armó para esta llamada.
            unsafe { (key_at as *mut [u32; 3]).write_unaligned([look, to, flags]) };
            let _ = write!(line, " aspecto={look:08x}:{flags:08x}");
        }
        // En los datos de creación, el índice (+0xc), el joaat (+0x58) y el pedido de ropa (+0x164)
        // de la mujer: se cambian solo mientras dura la creación.
        if can_restore && plausible(params as u64) {
            let fields = [
                (params + 0xc, MODEL_INDEX_MASK, index, to_index),
                (params + 0x58, u32::MAX, model, to),
            ];
            for (at, mask, old, new) in fields {
                if let Some(v) = read::<u32>(at).filter(|v| v & mask == old) {
                    restore.push((at, v));
                    // SAFETY: un campo de los datos de creación de esta llamada; se devuelve al volver.
                    unsafe { (at as *mut u32).write_unaligned((v & !mask) | new) };
                }
            }
            if let Some(req) = read::<u32>(params + 0x164).filter(|&r| r != 0x1_ffff) {
                restore.push((params + 0x164, req));
                // SAFETY: como arriba.
                unsafe { ((params + 0x164) as *mut u32).write_unaligned(0x1_ffff) };
                let _ = write!(line, " pedido_quitado={req:#x}");
            }
            let _ = write!(line, " datos_cambiados={}", restore.len());
        }
        // Sin la fuente, para que el juego no copie el aspecto de otro (`DELIGHTS_CAMBIO_FUENTE=1` la deja).
        if source_ref != 0 && !std::env::var("DELIGHTS_CAMBIO_FUENTE").is_ok_and(|v| v.trim() == "1") {
            regs.r8 = 0;
            let _ = write!(line, " fuente_quitada");
        }
    }
    let _ = write!(line, " pila=[{}]", callers(base, stack_at));
    let dump = swap.is_some() || SWAPS.get().is_some_and(|s| s.map.contains_key(&model)) || model == 0;
    if (dump || PARAMS_DUMPED.load(Ordering::Relaxed) < 8) && PARAMS_DUMPED.fetch_add(1, Ordering::Relaxed) < PARAM_DUMPS {
        let _ = write!(line, " datos_crudos={}", hex_words(params, 0x180));
        if source_ref != 0 {
            let _ = write!(line, " r8_crudo={}", hex_words(source_ref, 0x40));
        }
        if plausible(d98) {
            let _ = write!(line, " d98_crudo={}", hex_words(d98 as usize, 0x80));
        }
    }
    (line, made, restore)
}

/// A qué modelo cambiar `model`, si se pidió, aparece en la zona y alguno de los pedidos está cargado
/// y se vio vestir hace poco: (joaat, índice, aspecto). Entre los que se pueden se va turnando, y
/// también los aspectos, para que no salgan todos iguales.
fn swap_for(model: u32, pos: [f32; 3]) -> Option<(u32, u32, (u32, u32))> {
    let swaps = SWAPS.get()?;
    let targets = swaps.map.get(&model)?;
    if let Some((x, y, r)) = swaps.zone {
        let (dx, dy) = (pos[0] - x, pos[1] - y);
        if !(dx * dx + dy * dy <= r * r) {
            return None;
        }
    }
    let alive = ALIVE.lock().ok()?;
    let known = INDEX_OF.lock().ok()?;
    let looks = LOOKS.lock().ok()?;
    let now = std::time::Instant::now();
    let ready: Vec<(u32, u32, Vec<(u32, u32)>)> = targets
        .iter()
        .filter(|t| alive.contains(t))
        .filter_map(|t| {
            let index = *known.get(t)?;
            let fresh: Vec<(u32, u32)> =
                looks.get(t)?.iter().filter(|l| now.duration_since(l.2) <= LOOK_FRESH).map(|l| (l.0, l.1)).collect();
            (!fresh.is_empty()).then_some((*t, index, fresh))
        })
        .collect();
    if ready.is_empty() {
        return None;
    }
    let turn = LOOK_TURN.fetch_add(1, Ordering::Relaxed) as usize;
    let (to, index, fresh) = &ready[turn % ready.len()];
    Some((*to, *index, fresh[turn / ready.len() % fresh.len()]))
}

/// Anota un aspecto con el que el juego acaba de vestir a alguien de su propio modelo.
fn remember_look(model: u32, look: (u32, u32)) {
    let Ok(mut looks) = LOOKS.lock() else { return };
    let list = looks.entry(model).or_default();
    list.retain(|l| (l.0, l.1) != look);
    list.push((look.0, look.1, std::time::Instant::now()));
    if list.len() > MAX_LOOKS {
        list.remove(0);
    }
}

/// El joaat del modelo de un índice, como lo busca `0x4e929d0`.
fn model_of_index(base: usize, index: u32) -> Option<u32> {
    if index >= MODEL_INDEX_MASK {
        return None;
    }
    let valid = read::<u64>(base + MODEL_VALID).filter(|&p| plausible(p))?;
    let bits = read::<u8>(valid as usize + (index >> 3) as usize)?;
    if bits >> (index & 7) & 1 == 0 {
        return None;
    }
    let store = read::<u64>(base + MODEL_STORE).filter(|&p| plausible(p))?;
    let step = read::<u32>(base + MODEL_STEP)?;
    let model = read::<u64>(store as usize + index as usize * step as usize).filter(|&p| plausible(p))?;
    read::<u32>(model as usize + MODEL_HASH_AT)
}

/// El índice de una entrada del pedido: el escrito, o el encontrado en el almacén si iba con `?`.
fn target_index(t: &SpawnTarget) -> Option<u32> {
    if t.index != INDEX_UNKNOWN {
        return Some(t.index);
    }
    MODEL_INDICES.lock().ok()?.get(&t.model).copied()
}

/// Busca en el almacén de modelos los índices de las entradas con `?` (en el hilo del registro, una
/// vez cargada la partida; se repite unas pocas veces por si falta alguno). Anota los que no están.
fn resolve_model_indices(base: usize, round: u64) {
    let tries = INDEX_SEARCHES.load(Ordering::Relaxed);
    if tries >= 4 || !(round == 1 || round % 15 == 0) {
        return;
    }
    let Some(swap) = SPAWN_SWAP.get() else { return };
    let known: HashSet<u32> = MODEL_INDICES.lock().map(|m| m.keys().copied().collect()).unwrap_or_default();
    let wanted: HashSet<u32> =
        swap.to.iter().filter(|t| t.index == INDEX_UNKNOWN && !known.contains(&t.model)).map(|t| t.model).collect();
    if wanted.is_empty() {
        INDEX_SEARCHES.store(4, Ordering::Relaxed);
        return;
    }
    let (Some(valid), Some(store), Some(step)) = (
        read::<u64>(base + MODEL_VALID).filter(|&p| plausible(p)),
        read::<u64>(base + MODEL_STORE).filter(|&p| plausible(p)),
        read::<u32>(base + MODEL_STEP).filter(|&s| (8..=0x1000).contains(&s)),
    ) else {
        return;
    };
    INDEX_SEARCHES.fetch_add(1, Ordering::Relaxed);
    let mut found: Vec<(u32, u32)> = Vec::new();
    let mut bits = 0u8;
    for i in 0..0x2_0000u32 {
        if i & 7 == 0 {
            match read::<u8>(valid as usize + (i >> 3) as usize) {
                Some(b) => bits = b,
                None => break,
            }
        }
        if bits >> (i & 7) & 1 == 0 {
            continue;
        }
        let Some(m) = read::<u64>(store as usize + i as usize * step as usize).filter(|&p| plausible(p)) else { continue };
        if let Some(h) = read::<u32>(m as usize + MODEL_HASH_AT).filter(|h| wanted.contains(h)) {
            found.push((h, i));
            if found.len() == wanted.len() {
                break;
            }
        }
    }
    let missing: Vec<String> =
        wanted.iter().filter(|w| !found.iter().any(|f| f.0 == **w)).map(|w| format!("{w:08x}")).collect();
    queue(format!(
        "indices de modelo vez={} encontrados=[{}] faltan=[{}]",
        tries + 1,
        found.iter().map(|(h, i)| format!("{h:08x}:{i:#x}")).collect::<Vec<_>>().join(" "),
        missing.join(" ")
    ));
    if let Ok(mut m) = MODEL_INDICES.lock() {
        m.extend(found);
    }
    if missing.is_empty() {
        INDEX_SEARCHES.store(4, Ordering::Relaxed);
    }
}

/// Las direcciones de vuelta (RVA) que hay en la pila desde `at`: quién llamó, y quién a ese.
fn callers(base: usize, at: usize) -> String {
    let bytes = read_bytes(at, STACK_WORDS * 8).or_else(|| read_bytes(at, STACK_WORDS * 2)).unwrap_or_default();
    let mut out = String::new();
    let mut n = 0;
    for w in bytes.chunks_exact(8) {
        let w = u64::from_le_bytes(w.try_into().unwrap_or_default()) as usize;
        if w > base && TEXT.contains(&(w - base)) {
            let _ = write!(out, "{:x} ", w - base);
            n += 1;
            if n == CALLERS {
                break;
            }
        }
    }
    out.trim_end().to_owned()
}

/// Deja una línea (con la hora) para que la vuelta por la lista la guarde en el archivo.
fn queue(line: String) {
    if let Ok(mut q) = QUEUE.lock() {
        if q.len() < MAX_QUEUE {
            q.push(format!("{} {line}", clock()));
        }
    }
}

/// Lo que se sabe de un personaje de la lista.
struct Known {
    model: u32,
    /// (hash, valor) de sus piezas, ordenados, para ver si cambió la ropa.
    worn: Vec<(u32, u32)>,
    pieces: Vec<Piece>,
    /// Su perfil (puntero), para ver si el juego se lo cambia.
    profile: u64,
    /// La vuelta en que se lo vio por primera vez.
    seen: u64,
    /// Si se vuelcan sus componentes, con qué nombre (bailarina, cambiado, hombre, otro).
    dump_as: Option<&'static str>,
}

/// Cada 2 s: los personajes de la lista, su ropa y los modelos que llegan y se van.
fn scan_loop(base: usize, mut out: Option<std::io::BufWriter<std::fs::File>>) {
    let say = queue;
    let image_end = base + image_size(base).unwrap_or(0x1000_0000);
    let mut last: BTreeMap<u32, u32> = BTreeMap::new();
    let mut known: HashMap<u64, Known> = HashMap::new();
    let mut last_player_model = 0u32;
    let mut header_said = false;
    let mut round = 0u64;
    let mut natives = NativeState::default();
    loop {
        std::thread::sleep(Duration::from_secs(2));
        scene_drain(base);
        dance_step(base);
        drain(&mut out);
        let Some(player) = read::<u64>(base + LOCAL_PLAYER).filter(|&p| plausible(p)) else { continue };
        let Some(vtable) = read::<u64>(player as usize) else { continue };
        let player_model = model_of(player).unwrap_or(0);
        if player_model != last_player_model {
            last_player_model = player_model;
            say(format!("jugador modelo={player_model:08x} ped={player:#x}"));
        }
        let Some(pool) = read::<u64>(base + PED_POOL).filter(|&p| plausible(p)).map(|p| p as usize) else { continue };
        if !header_said {
            header_said = true;
            say(format!("lista {pool:#x} cabecera={} clase_jugador={vtable:#x}", hex_words(pool, 0x40)));
        }
        let (Some(first), Some(size)) = (read::<u64>(pool), read::<u32>(pool + 8)) else { continue };
        let size = u64::from(size);
        if !(0x100..=0x10000).contains(&size) || !plausible(first) {
            continue;
        }
        round += 1;
        resolve_model_indices(base, round);
        natives_round(base, first, size, vtable, round, &mut natives);
        dump_later(base);
        if round == 45 && VOLCAR.load(Ordering::Relaxed) {
            heap_scan();
        }
        if round == 30 && std::env::var("DELIGHTS_BUSCAR_ETIQUETAS").is_ok_and(|v| v.trim() == "1") {
            let _ = std::thread::Builder::new().name("etiquetas".into()).spawn(label_scan);
        }
        let mut now: BTreeMap<u32, u32> = BTreeMap::new();
        let mut others: BTreeMap<u64, u32> = BTreeMap::new();
        let mut alive: HashSet<u64> = HashSet::new();
        let mut slots = 0u64;
        for i in 0..MAX_SLOTS {
            let ped = first + i * size;
            let Some(vt) = read::<u64>(ped as usize) else { break };
            slots = i + 1;
            if vt != vtable {
                if (base as u64..image_end as u64).contains(&vt) {
                    *others.entry(vt).or_insert(0) += 1;
                }
                continue;
            }
            let model = model_of(ped).unwrap_or(0);
            *now.entry(model).or_insert(0) += 1;
            alive.insert(ped);
            let is_player = ped == player;
            let pieces = appearance(base, ped).map(pieces_of).unwrap_or_default();
            let mut worn: Vec<(u32, u32)> = pieces.iter().map(|p| (p.hash, p.value)).collect();
            worn.sort_unstable();
            let profile = profile_of(base, ped).unwrap_or(0);
            dump_profile(profile);
            let same = known.get(&ped).is_some_and(|k| k.model == model);
            match known.get_mut(&ped).filter(|_| same) {
                Some(k) => {
                    if let Some(kind) = k.dump_as.filter(|_| round == k.seen + 10) {
                        dump_components(base, ped, kind, "despues", size as usize, true);
                    }
                    if k.profile != profile {
                        say(format!(
                            "perfil ped={ped:#x} modelo={model:08x} antes=({}) ahora=({})",
                            profile_text(k.profile),
                            profile_text(profile)
                        ));
                        k.profile = profile;
                    }
                    if k.worn != worn {
                        let before: HashSet<(u32, u32)> = k.worn.iter().copied().collect();
                        let after: HashSet<(u32, u32)> = worn.iter().copied().collect();
                        let gone: Vec<&Piece> =
                            k.pieces.iter().filter(|p| !after.contains(&(p.hash, p.value))).collect();
                        let came: Vec<&Piece> = pieces.iter().filter(|p| !before.contains(&(p.hash, p.value))).collect();
                        say(format!(
                            "ropa ped={ped:#x} modelo={model:08x} jugador={is_player} antes={} ahora={} saco=[{}] puso=[{}]",
                            k.worn.len(),
                            worn.len(),
                            fmt_pieces(gone.into_iter()),
                            fmt_pieces(came.into_iter())
                        ));
                        tracing::info!(
                            modelo = format_args!("{model:#010x}"),
                            jugador = is_player,
                            antes = k.worn.len(),
                            ahora = worn.len(),
                            "personajes: le cambió la ropa a un personaje"
                        );
                        k.worn = worn;
                        k.pieces = pieces;
                    }
                }
                _ => {
                    let swapped = SWAPPED.lock().is_ok_and(|s| s.contains(&ped));
                    say(format!(
                        "nuevo ped={ped:#x} modelo={model:08x} jugador={is_player} cambiado={} {} piezas={} [{}]",
                        u8::from(swapped),
                        profile_text(profile),
                        pieces.len(),
                        fmt_pieces(pieces.iter())
                    ));
                    let dancer_profile = profile != 0 && profile_tags(profile).contains(&GC_DANCER);
                    let dump_as = if is_player { None } else { pick_component_dump(model, swapped || dancer_profile) };
                    if let Some(kind) = dump_as {
                        dump_components(base, ped, kind, "nuevo", size as usize, false);
                    }
                    known.insert(ped, Known { model, worn, pieces, profile, seen: round, dump_as });
                }
            }
        }
        known.retain(|ped, _| alive.contains(ped));
        if let Ok(mut models) = ALIVE.lock() {
            *models = now.keys().copied().collect();
        }
        if now != last {
            let mut came = String::new();
            let mut went = String::new();
            for (model, n) in &now {
                let before = last.get(model).copied().unwrap_or(0);
                if *n > before {
                    let _ = write!(came, " {model:08x}x{}", n - before);
                }
            }
            for (model, n) in &last {
                let after = now.get(model).copied().unwrap_or(0);
                if *n > after {
                    let _ = write!(went, " {model:08x}x{}", n - after);
                }
            }
            say(format!(
                "cambio total={} modelos={} llegan=[{}] se_van=[{}]",
                now.values().sum::<u32>(),
                now.len(),
                came.trim(),
                went.trim()
            ));
            last = now;
        }
        if round % 15 == 1 {
            say(format!("entera casillas={slots} ahora=[{}] otras_clases=[{}]", fmt_counts(&last), fmt_counts(&others)));
        }
        drain(&mut out);
    }
}

/// Guarda en el archivo las líneas que esperan.
fn drain(out: &mut Option<std::io::BufWriter<std::fs::File>>) {
    /// Cómo empiezan las líneas que quedan en el registro corto.
    const SHORT_LINES: [&str; 4] = ["stripper", "piezas retenidas", "caños", "papel"];
    let lines = match QUEUE.lock() {
        Ok(mut q) => std::mem::take(&mut *q),
        Err(_) => return,
    };
    if let Some(f) = out.as_mut() {
        let short = LOG_SHORT.load(Ordering::Relaxed);
        for line in &lines {
            // Después de la hora («hh:mm:ss.mmm »).
            if short && !SHORT_LINES.iter().any(|p| line.get(13..).is_some_and(|l| l.starts_with(p))) {
                continue;
            }
            let _ = writeln!(f, "{line}");
        }
        let _ = f.flush();
    }
}

/// El componente de apariencia de un personaje, como lo busca `0x50a16e0`.
fn appearance(base: usize, ped: u64) -> Option<u64> {
    component(base, ped, 7, 0x70, 0x78)
}

/// El perfil de un personaje (registro de 0x130 bytes), del componente que lee `0x4e59150`.
fn profile_of(base: usize, ped: u64) -> Option<u64> {
    let character = component(base, ped, CHARACTER_COLUMN, CHARACTER_START_AT, CHARACTER_EACH_AT)?;
    read::<u64>(character as usize + PROFILE_AT).filter(|&p| plausible(p))
}

/// Las etiquetas de un perfil (como las recorre `0x2f4220`).
fn profile_tags(profile: u64) -> Vec<u32> {
    let count = read::<u32>(profile as usize + PROFILE_TAG_COUNT_AT).unwrap_or(0).min(64) as usize;
    let Some(list) = read::<u64>(profile as usize + PROFILE_TAGS_AT).filter(|&p| plausible(p)) else {
        return Vec::new();
    };
    (0..count).filter_map(|k| read::<u32>(list as usize + k * 4)).collect()
}

/// `perfil=<hash> etiquetas=<n>[...]` para el registro; `bailarina` si tiene `GC_Dancer`.
fn profile_text(profile: u64) -> String {
    if profile == 0 {
        return "perfil=-".to_owned();
    }
    let hash = read::<u32>(profile as usize + PROFILE_HASH_AT).unwrap_or(0);
    let tags = profile_tags(profile);
    let dancer = if tags.contains(&GC_DANCER) { " bailarina" } else { "" };
    let list = tags.iter().map(|t| format!("{t:08x}")).collect::<Vec<_>>().join(" ");
    format!("perfil={hash:08x}@{profile:#x}{dancer} etiquetas={}[{list}]", tags.len())
}

/// Una vez por perfil: el registro entero y sus dos listas (+0x40 con cantidad en +0x3c, y las etiquetas).
fn dump_profile(profile: u64) {
    static SEEN: LazyLock<Mutex<HashSet<u64>>> = LazyLock::new(|| Mutex::new(HashSet::new()));
    if profile == 0 || !SEEN.lock().is_ok_and(|mut s| s.insert(profile)) {
        return;
    }
    let at = profile as usize;
    let first_n = read::<u32>(at + 0x3c).unwrap_or(0).min(64) as usize;
    let first = read::<u64>(at + 0x40).filter(|&p| plausible(p)).map_or_else(
        || "-".to_owned(),
        |p| hex_words(p as usize, (first_n * 4).max(8)),
    );
    queue(format!(
        "volcado perfil {} registro={} lista40={first_n}[{first}]",
        profile_text(profile),
        hex_words(at, 0x130)
    ));
}

/// Un componente de un personaje: el u32 de +0x9c elige la fila de la tabla de componentes, `column` la
/// columna (7 la apariencia, 0x12 el perfil) y el almacén da el inicio y el paso en `start_at`/`each_at`.
fn component(base: usize, ped: u64, column: u32, start_at: usize, each_at: usize) -> Option<u64> {
    let id = read::<u32>(ped as usize + APPEARANCE_ID_AT)?;
    if id & 0x3e_0000 != 0x6_0000 {
        return None;
    }
    let stride = read::<u32>(base + APPEARANCE_STRIDE)?;
    let index = read::<u64>(base + APPEARANCE_INDEX).filter(|&p| plausible(p))?;
    let slot = (id & 0x1_ffff).wrapping_mul(stride).wrapping_add(column);
    let component = read::<u16>(index as usize + slot as usize * 2)?;
    if component == 0xffff {
        return None;
    }
    let store = read::<u64>(base + APPEARANCE_STORE).filter(|&p| plausible(p))?;
    let start = read::<u64>(store as usize + start_at)?;
    let each = read::<u64>(store as usize + each_at)?;
    let app = start.wrapping_add(u64::from(component).wrapping_mul(each));
    plausible(app).then_some(app)
}

/// Las piezas puestas, como las recorre `0x1ad8e10`.
fn pieces_of(app: u64) -> Vec<Piece> {
    let app = app as usize;
    let count = read::<u32>(app + PIECE_COUNT).unwrap_or(0).min(MAX_PIECES) as usize;
    let mut out = Vec::with_capacity(count);
    let mut block = 0u64;
    for k in 0..count {
        if k % 3 == 0 {
            match read::<u64>(app + PIECE_BLOCKS + k / 3 * 8).filter(|&p| plausible(p)) {
                Some(b) => block = b,
                None => break,
            }
        }
        let entry = block as usize + k % 3 * PIECE_ENTRY;
        let (Some(def), Some(data)) = (read::<u64>(entry), read::<u64>(entry + 8)) else { break };
        let Some([hash, value]) = plausible(data).then(|| read::<[u32; 2]>(data as usize)).flatten() else { continue };
        let extra = read::<u32>(data as usize + 0x10).unwrap_or(0);
        let (category, drawable) = if plausible(def) {
            (read::<u32>(def as usize + 0x54).unwrap_or(0), read::<u64>(def as usize + 0x10).unwrap_or(0))
        } else {
            (0, 0)
        };
        out.push(Piece { hash, value, extra, category, drawable });
    }
    out
}

/// El joaat del nombre del modelo de un personaje.
fn model_of(ped: u64) -> Option<u32> {
    let model = read::<u64>(ped as usize + MODEL_AT).filter(|&m| plausible(m))?;
    read::<u32>(model as usize + MODEL_HASH_AT)
}

/// El tamaño del exe cargado (SizeOfImage).
fn image_size(base: usize) -> Option<usize> {
    let nt = read::<u32>(base + 0x3c)? as usize;
    read::<u32>(base + nt + 0x50).map(|s| s as usize)
}

fn plausible(p: u64) -> bool {
    (0x1_0000..0x8000_0000_0000).contains(&p)
}

fn hex_words(at: usize, len: usize) -> String {
    let mut out = String::new();
    for i in (0..len).step_by(8) {
        match read::<u64>(at + i) {
            Some(w) => {
                let _ = write!(out, "{w:016x} ");
            }
            None => out.push_str("? "),
        }
    }
    out.trim_end().to_owned()
}

/// `hash:valor:otro:categoría:dibujo` de cada pieza.
fn fmt_pieces<'a>(pieces: impl Iterator<Item = &'a Piece>) -> String {
    let mut out = String::new();
    for p in pieces {
        let _ = write!(out, "{:08x}:{:08x}:{:x}:{:08x}:{:016x} ", p.hash, p.value, p.extra, p.category, p.drawable);
    }
    out.trim_end().to_owned()
}

fn fmt_counts<K: std::fmt::LowerHex>(counts: &BTreeMap<K, u32>) -> String {
    let mut sorted: Vec<_> = counts.iter().collect();
    sorted.sort_by(|a, b| b.1.cmp(a.1));
    let mut out = String::new();
    for (key, n) in sorted.into_iter().take(80) {
        let _ = write!(out, "{key:x}x{n} ");
    }
    out.trim_end().to_owned()
}

/// Lee `len` bytes seguidos de la memoria del proceso, o nada si no se puede.
fn read_bytes(at: usize, len: usize) -> Option<Vec<u8>> {
    use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    if at < 0x1_0000 || (at as u64) >> 47 != 0 {
        return None;
    }
    let mut out = vec![0u8; len];
    let mut got = 0usize;
    // SAFETY: lectura de nuestro propio proceso hacia un búfer nuestro de `len` bytes; falla sin
    // tocar nada si la dirección no se puede leer.
    let ok = unsafe { ReadProcessMemory(GetCurrentProcess(), at as *const _, out.as_mut_ptr().cast(), len, &mut got) };
    (ok != 0 && got == len).then_some(out)
}

/// Lee de la memoria del proceso sin caerse si no se puede.
fn read<T: Copy + Default>(at: usize) -> Option<T> {
    use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    if at < 0x1_0000 || (at as u64) >> 47 != 0 {
        return None;
    }
    let mut out = T::default();
    let mut got = 0usize;
    // SAFETY: lectura de nuestro propio proceso hacia una variable nuestra; falla sin tocar nada
    // si la dirección no se puede leer.
    let ok = unsafe {
        ReadProcessMemory(GetCurrentProcess(), at as *const _, (&raw mut out).cast(), std::mem::size_of::<T>(), &mut got)
    };
    (ok != 0 && got == std::mem::size_of::<T>()).then_some(out)
}

// ─── Strippers: la ropa (2026-12-07) ────────────────────────────────────────────────────────────
//
// A cada personaje que sale de un pedido cambiado (el lanzador de strippers hombres) se le arma un
// pedido de ropa nuevo con las funciones del juego: las que sirven
// para crear, marcar y mandar el pedido, y las que usa la copia de lo puesto (`0x1ad8e10`) para
// llenarlo pieza por pieza. Va lo que tiene puesto menos la ropa de arriba, la de abajo, el calzado,
// las medias y lo que estorba; más una tanga y un cuerpo marcado (piezas sin dibujo, iguales en todos
// los modelos de hombre). Todo en el hilo que crea personajes: desde la lectura del control (si corre
// en ese hilo) o al volver de una creación. `DELIGHTS_STRIP=0` lo apaga; `DELIGHTS_STRIP_TANGAS` y
// `DELIGHTS_STRIP_CUERPOS` eligen tangas (hash de pieza, hex) y cuerpos (0 marcado, 1 y 2 más flacos);
// `DELIGHTS_STRIP_VOLCAR=1` además vuelca datos para comparar bailarinas y strippers.

/// Crea un pedido: `(u32* pedido, u8* reusado, u8 tipo)`.
const REQ_CREATE: usize = 0x01ad_8d40;
/// Manda un pedido: `(pedido, u8 tipo, const Aviso* listo, const Aviso* fallo)`.
const REQ_SEND: usize = 0x0279_93d0;
/// Libera un pedido.
const REQ_FREE: usize = 0x01ad_8a70;
/// Si la clave de un pedido (+0x00 y +0x08) ya está en uso: `(const [u64; 2]*) -> u32`.
const KEY_IN_USE: usize = 0x0277_2540;
/// El candado de la tabla de pedidos (recursivo, por hilo): tomar, soltar y dónde está.
const LOCK: usize = 0x0000_4b40;
const UNLOCK: usize = 0x04d9_dab0;
const TABLE_LOCK: usize = 0x0789_5ab8;
/// Los avisos que usa el juego (`0x1ad8510`): "listo" busca al personaje y le aplica el pedido;
/// "falló" lo libera; los otros copian lo que llevan (8 y 4 bytes) y no hacen nada.
const ON_READY: usize = 0x03c4_3c20;
const COPY_8: usize = 0x0236_c450;
const ON_FAIL: usize = 0x0277_2130;
const COPY_4: usize = 0x013b_41f0;
const NOTHING: usize = 0x0000_4380;
/// Vacía un pedido: `(pedido)`.
const REQ_CLEAR: usize = 0x0277_50b0;
/// El juego de piezas de una apariencia: `(u32 de +0x154, u64 de +0x158) -> u8`.
const PIECE_SET: usize = 0x0537_e320;
/// Si una categoría es del cuerpo: `(categoría) -> bool`.
const IS_BODY: usize = 0x011d_6060;
/// Piezas que la copia no pasa: `(juego, hash de la definición +0x50, 0x16962b54) -> bool`.
const PIECE_FILTER: usize = 0x03e4_7b90;
const PIECE_FILTER_KEY: u32 = 0x1696_2b54;
/// Agrega una pieza: `(pedido, juego, otro, hash, valor, vistos*, u8, u8)`; con otro = 0 va tal cual.
const REQ_ADD: usize = 0x0277_6420;
/// Agrega uno de los agregados de la apariencia (lista en +0x2c8, cantidad en +0x2c4).
const REQ_EXTRA: usize = 0x0277_6500;
/// El número de +0x5c del pedido: lo calcula `(u64, u64, u32, u8) -> f32` y lo pone `(pedido, f32)`.
const BLEND: usize = 0x00a9_03e0;
const REQ_BLEND: usize = 0x0277_8a70;
/// La etiqueta de una pieza: `(hash, valor, 0) -> &{0x92f4b557, etiqueta}` o nulo (`0x1d8e120` la exige
/// en la lista de permitidas; el juego habilita así la ropa de los protagonistas, en `0x2773ff0`).
const TAG_OF: usize = 0x03e4_9960;
/// Busca una pieza en un registro: `(registro, hash) -> definición` o nulo. `0x1d8e120` usa el 0; las
/// tangas recién están ahí cuando hay cargado un modelo que las usa (c651f417, eacfa031).
const PIECE_FIND: usize = 0x0006_5fb0;
/// v29: suma un uso a una pieza de un registro `(registro, &pieza)`: si ya está, solo le sube la cuenta
/// (`inc word` en `0x3e4a330`); la resta es `0x3e4a410`, que la borra al llegar a cero. Las dos toman el
/// candado `REGISTRY_LOCK`. El juego la llama por cada pieza de un aspecto que carga, y por las que la
/// contienen (`0x3e4ae00`).
const PIECE_KEEP: usize = 0x03e4_a090;
const PIECE_KEEP_STARTS: [u8; 16] =
    [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x68];
const REGISTRY_LOCK: usize = 0x098d_4618;
/// Una pieza del registro, en u64 (0x58 bytes): +0 su hash y +4 el de la que la contiene (0 = ninguna).
const PIECE_WORDS: usize = 11;
/// Agrega una etiqueta a la lista de permitidas (sin repetir) y la saca.
const TAG_ON: usize = 0x0277_6a40;
const TAG_OFF: usize = 0x0277_45d0;
/// La lista de etiquetas permitidas: cantidad u32 y puntero a u64.
const TAG_COUNT: usize = 0x078a_94dc;
const TAG_LIST: usize = 0x078a_94e0;
/// Busca el registro (0x130 bytes) de un hash de +0xa0 de los datos de un pedido de personaje.
const DA0_FIND: usize = 0x001a_3430;

const STRIP_FUNCS: [(usize, &[u8]); 24] = [
    (REQ_CREATE, &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x89, 0xCE]),
    (REQ_SEND, &[0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x81, 0xEC, 0x98, 0x00, 0x00, 0x00]),
    (REQ_FREE, &[0x56, 0x48, 0x83, 0xEC, 0x20, 0x89, 0xCE]),
    (KEY_IN_USE, &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30]),
    (LOCK, &[0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x28]),
    (UNLOCK, &[0x48, 0x8B, 0x01, 0xFF, 0x49, 0x10, 0x75, 0x2A]),
    (ON_READY, &[0x56, 0x48, 0x83, 0xEC, 0x60, 0x8B, 0x01]),
    (COPY_8, &[0x48, 0x85, 0xC9, 0x74, 0x0A, 0x8B, 0x02, 0x89, 0x01]),
    (ON_FAIL, &[0x8B, 0x09, 0xE9, 0x39, 0x69, 0x36, 0xFF]),
    (COPY_4, &[0x48, 0x85, 0xC9, 0x74, 0x04, 0x8B, 0x02, 0x89, 0x01]),
    (NOTHING, &[0xC3]),
    (REQ_CLEAR, &[0x56, 0x48, 0x83, 0xEC, 0x20, 0x89, 0xCE]),
    (PIECE_SET, &[0x85, 0xC9, 0x74, 0x0B, 0x48, 0x8B, 0x02]),
    (IS_BODY, &[0x56, 0x0F, 0xB7, 0x15]),
    (PIECE_FILTER, &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x89, 0xCB]),
    (REQ_ADD, &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x38]),
    (REQ_EXTRA, &[0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x28]),
    (BLEND, &[0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55]),
    (REQ_BLEND, &[0x48, 0x83, 0xEC, 0x38, 0xC5, 0xF8, 0x29, 0x74, 0x24, 0x20]),
    (DA0_FIND, &[0x56, 0x48, 0x8B, 0x05]),
    (TAG_OF, &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x89, 0xD6]),
    (TAG_ON, &[0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20]),
    (TAG_OFF, &[0x56, 0x48, 0x83, 0xEC, 0x20, 0x8B, 0x35]),
    (PIECE_FIND, &[0x0F, 0xB6, 0xC1, 0x48, 0x8D, 0x0C, 0x40, 0xC1, 0xE1, 0x04]),
];

type ReqCreateFn = unsafe extern "C" fn(*mut u32, *mut u8, u8);
type ReqSendFn = unsafe extern "C" fn(u32, u8, *const Notice, *const Notice) -> u32;
type ReqFn = unsafe extern "C" fn(u32);
type KeyInUseFn = unsafe extern "C" fn(*const [u64; 2]) -> u32;
type LockFn = unsafe extern "C" fn(usize);
type PieceSetFn = unsafe extern "C" fn(u32, u64) -> u8;
type IsBodyFn = unsafe extern "C" fn(u32) -> u8;
type PieceFilterFn = unsafe extern "C" fn(u32, u32, u32) -> u8;
type ReqAddFn = unsafe extern "C" fn(u32, u32, u32, u32, u32, *mut Seen, u8, u8);
type ReqExtraFn = unsafe extern "C" fn(u32, u64);
type BlendFn = unsafe extern "C" fn(u64, u64, u32, u8) -> f32;
type ReqBlendFn = unsafe extern "C" fn(u32, f32);
type TagOfFn = unsafe extern "C" fn(u32, u32, u32) -> *const u8;
type TagFn = unsafe extern "C" fn(u64);
type PieceFindFn = unsafe extern "C" fn(u32, u32) -> *const u8;
type PieceKeepFn = unsafe extern "C" fn(u32, *const u64);
type Da0FindFn = unsafe extern "C" fn(u32) -> u64;

/// Lo que se saca: ropa de arriba (remeras, camisas, musculosas, buzos, camperas, chalecos,
/// enteritos, mallas, delantales, corbatas, placas, parches), de abajo (shorts, pantalones,
/// interior), calzado, medias y lo que estorba (guantes, cinturones, fundas, mochilas, máscaras,
/// cascos, cuellos, antiparras). Queda la cabeza, el pelo, la barba, el vello, las gorras, los
/// lentes, collares, pulseras, anillos, piercings, relojes, vinchas y auriculares.
const STRIP_OFF: &[u32] = &[
    0xb717_4333, 0x1b3e_549c, 0x3f50_f104, 0x70d4_be6a, 0xb82d_0dba, 0x690f_fee0, 0x485e_e834, 0xac64_1c9a,
    0xf8bb_65be, 0x3459_6ce1, 0xac82_ad6b, 0x1fa3_2872, 0x6283_5de4, 0x76f0_e272, 0x5fc2_9285, 0x3f7f_3587,
    0x5374_a87e, 0xf964_bfb7, 0xf833_735a, 0xa618_c5c9, 0x93d8_d754, 0x9173_11a8, 0x1d4c_528a, 0x768b_c00a,
    0xd7c6_badd, 0x777e_c6ef, 0x7b42_0f92, 0xeabe_0032, 0xcb93_90d3, 0x2bba_24d3, 0xe193_801e, 0x9bd3_32fb,
    0xa0d2_7180, 0x36f7_8b53, 0x7505_ef42, 0x119f_1244, 0xbf71_8b3a, 0x7a4c_dfc3,
];
/// Las 23 categorías sin dibujo que dan la forma del cuerpo.
const BODY_SHAPE: [u32; 23] = [
    0xe6dd_d8d7, 0x7bea_1930, 0xe52a_2d00, 0xf40f_8855, 0x8908_2bae, 0x4267_dd15, 0x209f_6d73, 0x127b_fc6a,
    0x7676_01ee, 0x472d_14af, 0x6dd0_c267, 0x5cd3_731a, 0x19e0_80d1, 0x6a11_0f78, 0xbd8b_3095, 0x06ac_e83b,
    0xa024_7e2d, 0x0d1e_1e17, 0xfabd_7980, 0xfec9_c3cd, 0x3d02_1a99, 0x90dc_c65a, 0x79e3_b7fc,
];
/// Los cuerpos: 0 marcado (el de los nudistas musculosos, `a91d3abc:c3cf4581`), 1 y 2 más flacos
/// (`a91d3abc:a09b6fa2` y `a91d3abc:d19ce11c`); las categorías que faltan quedan como de fábrica.
const BODIES: [&[u32]; 3] = [
    &[
        0xfdc4_8c88, 0x7a8a_216c, 0xe180_d739, 0x20d5_bef1, 0x2d02_bc5c, 0xc411_ae2b, 0x57e6_185a, 0x95bf_a0bf,
        0xe619_434a, 0x969e_1dea, 0x722c_a710, 0x1d93_6876, 0x609c_31b9, 0x53f9_a174, 0xef4f_4a05, 0xcec4_4cd0,
        0x11c8_cc14, 0x749e_c04d, 0x1045_854b, 0xe11d_cb82, 0xae40_7e41, 0x5d4a_9ff1, 0xcef8_4f6f,
    ],
    &[
        0x7a8a_216c, 0x2de6_66db, 0x39ea_fc9b, 0x6ea4_3d5e, 0x28f2_d850, 0xd39e_a025, 0x363a_ba16, 0xe619_434a,
        0xa263_2eda, 0x8770_4992, 0x4ccf_78c9, 0x1d70_a417, 0xd19d_c1cf, 0x4968_3ef3, 0xc251_6e7d, 0x042b_bbc9,
    ],
    &[
        0xe480_58f0, 0x4637_0feb, 0x8c15_bc00, 0xbff1_f698, 0xfb58_0cc8, 0xd72b_a480, 0x178b_b5f3, 0xa902_4134,
        0x4db4_3c13, 0xb0b8_830d, 0x4929_a8d5, 0x3a54_fe6d, 0x3fb1_79c9, 0x5bd2_5f27, 0x5d4a_9ff1, 0x4cd9_4fab,
    ],
];
/// La ropa interior de hombre que se vio en el juego, mezclada: `undiesgstring_mr1_000` (tres colores; se
/// carga con el modelo c651f417), la zunga `shortsswim_mr1_005_compression` (8ab24f57),
/// `undiesthong_mr1_000` (eacfa031) y el slip `undiesbriefs_mr1_001` (a91d3abc, que está en la lista).
/// Si la que le toca no está cargada, va la siguiente que sí.
const THONGS: [u32; 9] = [
    0x5d0f_584f, 0xdd52_de27, 0xc3dd_28e1, 0x2c05_4144, 0x970e_7f9f, 0x3d10_6098, 0x65c3_1a12, 0xe535_fd78, 0x0ebc_fa50,
];
/// De cada cien, cuántos van desnudos del todo (`DELIGHTS_STRIP_DESNUDOS`).
const NAKED_PCT_DEFAULT: u32 = 20;
/// El valor que llevan casi todas las piezas en los pedidos.
const PIECE_VALUE: u32 = 0x44e2_1c90;
const NO_REQUEST: u32 = u32::MAX;
/// Tipo de los pedidos (el que usa VI-Patch) y tipo al mandarlos.
const REQUEST_TYPE: u8 = 2;
const SEND_TYPE: u8 = 1;
/// Veces que se le arma la ropa a uno (si el juego lo vuelve a vestir) antes de dejarlo.
const MAX_SENDS: u32 = 4;
/// Intentos seguidos sin poder (no está listo, ya no está) antes de olvidarlo.
const MAX_TRIES: u32 = 40;
const MAX_STRIPPERS: usize = 128;
/// Las dos bailarinas de los clubs (para los volcados).
const DANCERS: [u32; 2] = [0x7795_8696, 0xe61d_b54c];

/// Un aviso del juego: lo que lleva, y qué hacer, cómo copiarlo y cómo soltarlo.
#[repr(C)]
struct Notice {
    data: *mut u8,
    run: usize,
    copy: usize,
    drop: usize,
}

/// Lo que llevan los avisos, alineado como en el juego.
#[repr(C, align(16))]
struct Carried([u32; 4]);

/// Lo que la copia de lo puesto lleva en la pila (0x104 bytes en cero) para no repetir agregados.
#[repr(C)]
struct Seen {
    list: [u32; 64],
    count: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum StripState {
    /// Hay que mirarlo (cuando toque) y, si hace falta, armarle la ropa.
    Waiting,
    /// Se le mandó este pedido.
    Sent(u32),
    /// Tiene la ropa de stripper (o el juego lo desvistió solo).
    Done,
}

struct Stripper {
    model: u32,
    /// Su número de turno: elige tanga y cuerpo.
    pick: u32,
    /// El aspecto del pedido (con el modelo, busca su kit en `DELIGHTS_STRIP_CHICOS`); 0 si no se sabe.
    look: u32,
    state: StripState,
    next: Instant,
    tries: u32,
    sent: u32,
    /// Ya se mandó un pedido con la tanga adentro.
    thong: bool,
    /// El club lo desvistió en el privado (como a ellas el corpiño): va sin chaleco.
    vest_off: bool,
    since: Instant,
    /// v28: si es la copia del privado, su original (0 si no).
    copy_of: u64,
    /// v29: ya se anotó que espera una tanga (esas vueltas no cuentan como intentos).
    thong_wait: bool,
    /// v30: de qué modelo de la lista es el chico que se ve (`look` es su aspecto). Es `model`, salvo que
    /// haya nacido sin ropa y se lo haya vestido con la receta de otro (`rescue_bare`).
    who: u32,
    /// v30: se lo vistió con una receta: su aspecto no está cargado.
    borrowed: bool,
}

static STRIP_ON: AtomicBool = AtomicBool::new(false);
/// v29: registro corto (`DELIGHTS_PERSONAJES_REGISTRO=corto`).
static LOG_SHORT: AtomicBool = AtomicBool::new(false);
static VOLCAR: AtomicBool = AtomicBool::new(false);
/// Pedidos cambiados que todavía no salieron: (cuándo, dónde, modelo, aspecto, turno, juego de ropa que
/// el club había pedido para la chica).
static PENDING: Mutex<Vec<(Instant, [f32; 3], u32, u32, u32, u32)>> = Mutex::new(Vec::new());
static STRIPPERS: LazyLock<Mutex<HashMap<u64, Stripper>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
/// Lo que pasó en los enganches y se mira en la vuelta: (personaje, pedido aplicado o `NO_REQUEST`
/// si el juego lo vistió con un aspecto).
static EVENTS: Mutex<Vec<(u64, u32)>> = Mutex::new(Vec::new());
/// Los últimos pedidos que mandamos.
static OURS: Mutex<VecDeque<u32>> = Mutex::new(VecDeque::new());
/// El hilo que crea personajes (el último que se vio).
static CREATE_THREAD: AtomicU32 = AtomicU32::new(0);
static LAST_STEP_MS: AtomicU64 = AtomicU64::new(0);
static STRIP_EPOCH: LazyLock<Instant> = LazyLock::new(Instant::now);
static THONG_LIST: OnceLock<Vec<u32>> = OnceLock::new();
static BODY_LIST: OnceLock<Vec<usize>> = OnceLock::new();
static NAKED_PCT: AtomicU32 = AtomicU32::new(NAKED_PCT_DEFAULT);

/// Versión 15: lo de cada chico (`DELIGHTS_STRIP_CHICOS=modelo:aspecto=opciones;...`). Opciones: piezas
/// del kit (hash, o hash@valor), `chaleco` (el primero cargado de `DELIGHTS_STRIP_CHALECOS`), `gorra` (no
/// se le saca) y `cuerpo` (se queda con el suyo).
struct BoyKit {
    keep_hat: bool,
    own_body: bool,
    vest: bool,
    items: Vec<(u32, u32)>,
}
static BOYS: OnceLock<HashMap<(u32, u32), BoyKit>> = OnceLock::new();
/// Tangas con bulto (`DELIGHTS_STRIP_TANGA_FIJA`), en orden: la de Mario y la misma del yate. Si no hay
/// ninguna cargada se espera un rato y después va una de las de antes.
static THONG_FIRST: OnceLock<Vec<u32>> = OnceLock::new();
/// Un cuerpo para todos (`DELIGHTS_STRIP_CUERPO`): sus piezas en orden (las del aspecto c2ca4737 del yate).
static BODY_ITEMS: OnceLock<Vec<u32>> = OnceLock::new();
/// Categorías que además se sacan (`DELIGHTS_STRIP_SACAR`: barba, gorras).
static EXTRA_OFF: OnceLock<Vec<u32>> = OnceLock::new();
/// Los chalecos (`DELIGHTS_STRIP_CHALECOS`), en orden: va el primero que esté cargado.
static VESTS: OnceLock<Vec<u32>> = OnceLock::new();
/// Segundos que se espera a que se carguen la tanga y el kit antes de vestirlo con lo que haya.
static PIECE_WAIT_S: AtomicU32 = AtomicU32::new(12);
/// Hasta cuánto después de nacer se espera una de las tangas con bulto antes de ponerle una de las de
/// antes; sin tanga cargada, el próximo pedido va a un chico que la trae (`thong_wanted`). v29: pasado eso
/// ya no va sin: sigue con su ropa hasta que haya alguna (`NO_THONG`).
const THONG_GIVE_UP: Duration = Duration::from_secs(30);
const NO_THONG: &str = "ninguna tanga cargada todavía (sigue con su ropa)";
/// v29: las piezas que se retienen (tangas, kit, chalecos y cuerpo) y las que ya lo están.
static HOLD_LIST: OnceLock<Vec<u32>> = OnceLock::new();
static HELD: LazyLock<Mutex<HashSet<u32>>> = LazyLock::new(|| Mutex::new(HashSet::new()));
/// Altura mínima (`DELIGHTS_STRIP_ALTURA`, como bits de f32; 0 = la del aspecto). Jason tiene 1,027. Desde la
/// v22 también se le pone de verdad (`raise_height`).
static MIN_SCALE: AtomicU32 = AtomicU32::new(0);
/// El juego de en tetas que el club pide en el privado (`DELIGHTS_STRIP_EN_TETAS`).
static TOPLESS_SET: AtomicU32 = AtomicU32::new(0x28e6_6356);
/// A quiénes el club acaba de desvestir en el privado (se miran en la vuelta).
static VEST_OFF: Mutex<Vec<u64>> = Mutex::new(Vec::new());
/// Las categorías de las gorras (`hats`, `caps`): se sacan salvo a los que tienen `gorra`.
const HAT_CATEGORIES: [u32; 2] = [0x9925_c067, 0xf9ca_e184];

fn boy_kit(model: u32, look: u32) -> Option<&'static BoyKit> {
    BOYS.get()?.get(&(model, look))
}

fn parse_boys(v: &str) -> HashMap<(u32, u32), BoyKit> {
    let hex = |s: &str| u32::from_str_radix(s.trim().trim_start_matches("0x"), 16).ok();
    let mut out = HashMap::new();
    for entry in v.split(';') {
        let Some((key, opts)) = entry.split_once('=') else { continue };
        let Some((m, l)) = key.split_once(':') else { continue };
        let (Some(model), Some(look)) = (hex(m), hex(l)) else { continue };
        let mut kit = BoyKit { keep_hat: false, own_body: false, vest: false, items: Vec::new() };
        for o in opts.split(',').map(str::trim).filter(|o| !o.is_empty()) {
            match o {
                "gorra" => kit.keep_hat = true,
                "cuerpo" => kit.own_body = true,
                "chaleco" => kit.vest = true,
                _ => {
                    let (item, value) = o.split_once('@').unwrap_or((o, ""));
                    if let Some(item) = hex(item) {
                        kit.items.push((item, hex(value).unwrap_or(PIECE_VALUE)));
                    }
                }
            }
        }
        out.insert((model, look), kit);
    }
    out
}
/// Para los volcados: personajes a volcar más tarde (personaje, modelo, tipo, desde).
static DUMP_LATER: Mutex<Vec<(u64, u32, &'static str, Instant)>> = Mutex::new(Vec::new());

/// Comprueba las funciones de la ropa y prende los strippers (si hay cambio en el pedido).
fn strip_install(base: usize, swapping: bool) {
    if swapping {
        install_name_hook(base);
    }
    VOLCAR.store(std::env::var("DELIGHTS_STRIP_VOLCAR").is_ok_and(|v| v.trim() == "1"), Ordering::Relaxed);
    for (rva, starts) in STRIP_FUNCS {
        // SAFETY: el exe cargado; las RVA caen en su código.
        let found = unsafe { std::slice::from_raw_parts((base + rva) as *const u8, starts.len()) };
        if found != starts {
            VOLCAR.store(false, Ordering::Relaxed);
            tracing::warn!(at = format_args!("{:#x}", PREFERRED + rva), "personajes: la ropa de los strippers no se activa (otro exe)");
            return;
        }
    }
    // SAFETY: el exe cargado; la RVA cae en su código (donde se lee el tipo al apuntarle a alguien).
    let role_code = unsafe { std::slice::from_raw_parts((base + ROLE_READ) as *const u8, ROLE_READ_STARTS.len()) };
    if swapping && role_code == ROLE_READ_STARTS && !std::env::var("DELIGHTS_STRIP_PAPEL").is_ok_and(|v| v.trim() == "0") {
        ROLE_ON.store(true, Ordering::Release);
        // SAFETY: el exe cargado; la RVA cae en su código (la función que cambia el tipo).
        let set_code = unsafe { std::slice::from_raw_parts((base + SET_TYPE) as *const u8, SET_TYPE_STARTS.len()) };
        SET_TYPE_OK.store(set_code == SET_TYPE_STARTS, Ordering::Release);
        // SAFETY: el exe cargado; la RVA cae en su código (la función de SET_PED_CAN_HEAD_IK).
        let head_code = unsafe { std::slice::from_raw_parts((base + HEAD_IK) as *const u8, HEAD_IK_STARTS.len()) };
        let head = head_code == HEAD_IK_STARTS && !std::env::var("DELIGHTS_STRIP_CABEZA").is_ok_and(|v| v.trim() == "1");
        HEAD_IK_OFF.store(head, Ordering::Release);
        if head {
            tracing::info!("personajes: a los strippers se les apaga el giro de cabeza (v20)");
        }
        // SAFETY: el exe cargado; las RVA caen en su código (la escala de cada personaje, v22).
        let scale_code = |rva: usize, starts: &[u8]| unsafe { std::slice::from_raw_parts((base + rva) as *const u8, starts.len()) == starts };
        let scale_ok = scale_code(SCALE_COMP, &SCALE_COMP_STARTS)
            && scale_code(SCALE_GET, &SCALE_GET_STARTS)
            && scale_code(SCALE_SET, &SCALE_SET_STARTS);
        let height = scale_ok && !std::env::var("DELIGHTS_STRIP_ALTURA_REAL").is_ok_and(|v| v.trim() == "0");
        HEIGHT_ON.store(height, Ordering::Release);
        if height {
            tracing::info!("personajes: a los strippers más bajos que la mínima se les sube la altura de verdad (v22)");
        } else if !scale_ok {
            tracing::warn!("personajes: la escala de los personajes no está donde se esperaba; la altura queda como antes");
        }
        if crate::voces::on() {
            let speech_ok = scale_code(SPEECH_PLAYING, &SPEECH_PLAYING_STARTS);
            SPEECH_ON.store(speech_ok, Ordering::Release);
            if speech_ok {
                tracing::info!("personajes: la grabadora de voces sabe cuándo habla cada stripper");
            } else {
                tracing::warn!("personajes: la función que dice si alguien habla no está donde se esperaba; no se graban frases");
            }
        }
        // v24: si el juego tiene un modelo cargado (para los caños) y una sola voz para los chicos.
        let model_ok = scale_code(MODEL_LOADED, &MODEL_LOADED_STARTS);
        MODEL_LOADED_ON.store(model_ok, Ordering::Release);
        if !model_ok {
            tracing::warn!("personajes: la función que dice si un modelo está cargado no está donde se esperaba; los caños usan solo chicos vivos");
        }
        let load_ok = scale_code(LOAD_PED, &LOAD_PED_STARTS);
        LOAD_PED_ON.store(load_ok, Ordering::Release);
        if !load_ok {
            tracing::warn!("personajes: el pedido de carga de personajes no está donde se esperaba; los caños no tienen chicos en espera");
        }
        let voice = match std::env::var("DELIGHTS_STRIP_VOZ") {
            Ok(v) if v.trim() == "0" => 0,
            Ok(v) => u32::from_str_radix(v.trim().trim_start_matches("0x"), 16).unwrap_or(BOY_VOICE_DEFAULT),
            Err(_) => BOY_VOICE_DEFAULT,
        };
        if voice != 0 && scale_code(VOICE_SET, &VOICE_SET_STARTS) {
            // SAFETY: a esta la llama solo `install`, con su misma promesa; el prólogo se comprobó recién
            // (7 bytes: 3 push y sub rsp).
            match unsafe { enganche::hook_entry(base + VOICE_SET, &VOICE_SET_STARTS, voice_entered) } {
                Ok(()) => {
                    BOY_VOICE.store(voice, Ordering::Release);
                    tracing::info!(voz = %format!("{voice:08x}"), "personajes: todos los chicos hablan con la misma voz (v24)");
                }
                Err(e) => tracing::warn!(error = %e, "personajes: no se pudo enganchar la voz de los personajes"),
            }
        } else if voice != 0 {
            tracing::warn!("personajes: la función que pone la voz no está donde se esperaba; cada chico queda con la suya");
        }
        // SAFETY: el exe cargado; la RVA cae en su código (la búsqueda de DOES_ANIM_DICT_EXIST).
        let dict_code = unsafe { std::slice::from_raw_parts((base + DICT_FIND) as *const u8, DICT_FIND_STARTS.len()) };
        let dance = std::env::var("DELIGHTS_STRIP_BAILE").map(|v| v.trim().to_ascii_lowercase()).unwrap_or_default();
        if dict_code == DICT_FIND_STARTS && dance != "0" {
            let mut pairs: Vec<(u32, u32)> = DANCER_IDLES.iter().map(|&h| (h, JASON_CLUB_IDLE)).collect();
            if dance != "parado" {
                pairs.extend(DANCER_WALKS.iter().map(|&h| (h, JASON_CLUB_WALK)));
            }
            tracing::info!(diccionarios = pairs.len(), "personajes: las bailarinas paradas bailan como Jason en el club (v21)");
            let _ = DANCE_SWAP.set(pairs);
        } else if dance != "0" {
            tracing::warn!("personajes: el baile de Jason para las bailarinas no se activa (otro exe)");
        }
        let female = std::env::var("DELIGHTS_STRIP_MUJER").ok().and_then(|v| v.trim().parse::<u32>().ok()).unwrap_or(0);
        FEMALE_MODE.store(female.min(2), Ordering::Release);
        let copy = std::env::var("DELIGHTS_STRIP_CATEGORIA").is_ok_and(|v| v.trim() == "1");
        COPY_CATEGORY.store(copy, Ordering::Release);
        if copy {
            tracing::info!("personajes: a los strippers mujer se les copia la categoría y la etiqueta de las bailarinas");
        }
        if std::env::var("DELIGHTS_STRIP_TIPO").is_ok_and(|v| v.trim() == "1") {
            // SAFETY: el exe cargado; la RVA cae en su código (la que busca la variante del tipo).
            let found =
                unsafe { std::slice::from_raw_parts((base + TYPE_RESOLVE) as *const u8, TYPE_RESOLVE_STARTS.len()) };
            if found == TYPE_RESOLVE_STARTS {
                // SAFETY: a esta la llama solo `install`, con su misma promesa; el prólogo se comprobó
                // recién (5 bytes: 4 push).
                match unsafe { enganche::hook_entry(base + TYPE_RESOLVE, &TYPE_RESOLVE_STARTS[..5], type_resolve_entered) } {
                    Ok(()) => {
                        TYPE_AS_DANCER.store(true, Ordering::Release);
                        tracing::info!("personajes: los strippers nacen con el tipo de las bailarinas (DELIGHTS_STRIP_TIPO)");
                    }
                    Err(e) => tracing::warn!(error = %e, "personajes: no se pudo enganchar la elección del tipo"),
                }
            } else {
                tracing::warn!("personajes: la elección del tipo no está donde se espera; los strippers nacen con el suyo");
            }
        }
        if female > 0 {
            tracing::info!(modo = female.min(2), "personajes: strippers con sexo de mujer (1 todos, 2 uno sí y uno no)");
        }
        tracing::info!(
            con_el_juego = set_code == SET_TYPE_STARTS,
            "personajes: los strippers toman el tipo de las bailarinas (DELIGHTS_STRIP_PAPEL=0 lo apaga)"
        );
    }
    if !swapping || std::env::var("DELIGHTS_STRIP").is_ok_and(|v| v.trim() == "0") {
        return;
    }
    let hex = |s: &str| u32::from_str_radix(s.trim().trim_start_matches("0x"), 16).ok();
    let thongs: Vec<u32> = std::env::var("DELIGHTS_STRIP_TANGAS")
        .map(|v| v.split([',', '/']).filter_map(hex).collect())
        .unwrap_or_default();
    let _ = THONG_LIST.set(if thongs.is_empty() { THONGS.to_vec() } else { thongs });
    let bodies: Vec<usize> = std::env::var("DELIGHTS_STRIP_CUERPOS")
        .map(|v| v.split([',', '/']).filter_map(|x| x.trim().parse().ok()).filter(|&i| i < BODIES.len()).collect())
        .unwrap_or_default();
    let _ = BODY_LIST.set(if bodies.is_empty() { vec![0, 0, 1, 2] } else { bodies });
    if let Some(pct) = std::env::var("DELIGHTS_STRIP_DESNUDOS").ok().and_then(|v| v.trim().parse::<u32>().ok()) {
        NAKED_PCT.store(pct.min(100), Ordering::Relaxed);
    }
    let list = |name: &str| -> Vec<u32> {
        std::env::var(name).map(|v| v.split([',', '/']).filter_map(hex).collect()).unwrap_or_default()
    };
    let first = list("DELIGHTS_STRIP_TANGA_FIJA");
    if !first.is_empty() {
        let _ = THONG_FIRST.set(first);
    }
    let body = list("DELIGHTS_STRIP_CUERPO");
    if !body.is_empty() {
        let _ = BODY_ITEMS.set(body);
    }
    let _ = EXTRA_OFF.set(list("DELIGHTS_STRIP_SACAR"));
    let _ = VESTS.set(list("DELIGHTS_STRIP_CHALECOS"));
    if let Some(s) = std::env::var("DELIGHTS_STRIP_ESPERA").ok().and_then(|v| v.trim().parse::<u32>().ok()) {
        PIECE_WAIT_S.store(s.min(120), Ordering::Relaxed);
    }
    if let Some(h) = std::env::var("DELIGHTS_STRIP_ALTURA").ok().and_then(|v| v.trim().replace(',', ".").parse::<f32>().ok()) {
        if (0.8..=1.25).contains(&h) {
            MIN_SCALE.store(h.to_bits(), Ordering::Relaxed);
        }
    }
    if std::env::var("DELIGHTS_STRIP_PERSONA").is_ok_and(|v| v.trim() == "0") {
        KEEP_PERSON.store(false, Ordering::Relaxed);
    }
    if std::env::var("DELIGHTS_CHICO_COPIA_CLAVE").is_ok_and(|v| v.trim() == "0") {
        COPY_OWN_KEY.store(false, Ordering::Relaxed);
    }
    if let Some(t) = std::env::var("DELIGHTS_STRIP_EN_TETAS").ok().and_then(|v| hex(v.as_str())) {
        TOPLESS_SET.store(t, Ordering::Relaxed);
    }
    let _ = BOYS.set(parse_boys(&std::env::var("DELIGHTS_STRIP_CHICOS").unwrap_or_default()));
    if !std::env::var("DELIGHTS_STRIP_RETENER").is_ok_and(|v| v.trim() == "0") {
        // SAFETY: el exe cargado; la RVA cae en su código (la que suma un uso a una pieza, v29).
        let code = unsafe { std::slice::from_raw_parts((base + PIECE_KEEP) as *const u8, PIECE_KEEP_STARTS.len()) };
        if code == PIECE_KEEP_STARTS {
            let mut hold: Vec<u32> = Vec::new();
            hold.extend(THONG_FIRST.get().into_iter().flatten());
            hold.extend(THONG_LIST.get().into_iter().flatten());
            hold.extend(BOYS.get().into_iter().flat_map(|b| b.values()).flat_map(|k| k.items.iter().map(|i| i.0)));
            hold.extend(VESTS.get().into_iter().flatten());
            hold.extend(BODY_ITEMS.get().into_iter().flatten());
            let mut seen = HashSet::new();
            hold.retain(|&h| h != 0 && seen.insert(h));
            tracing::info!(piezas = hold.len(), "personajes: las tangas, el kit y el cuerpo se retienen cargados (v29)");
            let _ = HOLD_LIST.set(hold);
        } else {
            tracing::warn!("personajes: la función que retiene piezas no está donde se esperaba; si se descarga la tanga, los chicos esperan con su ropa");
        }
    }
    tracing::info!(
        tangas_con_bulto = ?THONG_FIRST.get(),
        piezas_del_cuerpo = BODY_ITEMS.get().map_or(0, Vec::len),
        sacar = ?EXTRA_OFF.get(),
        chalecos = ?VESTS.get(),
        chicos = BOYS.get().map_or(0, HashMap::len),
        espera_s = PIECE_WAIT_S.load(Ordering::Relaxed),
        altura = f32::from_bits(MIN_SCALE.load(Ordering::Relaxed)),
        "personajes: version 15 (kit, tanga con bulto, cuerpo y altura)"
    );
    LazyLock::force(&STRIP_EPOCH);
    STRIP_ON.store(true, Ordering::Release);
    tracing::info!(
        tangas = ?THONG_LIST.get(),
        cuerpos = ?BODY_LIST.get(),
        desnudos = NAKED_PCT.load(Ordering::Relaxed),
        volcar = VOLCAR.load(Ordering::Relaxed),
        "personajes: ropa de strippers lista (DELIGHTS_STRIP=0 la apaga)"
    );
}

fn thread_id() -> u32 {
    // SAFETY: sin argumentos; devuelve el número del hilo.
    unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() }
}

// ─── Papel de bailarín para los strippers ───────────────────────────────────────────────────────
//
// El cartel y el papel de un personaje (al apuntarle) salen de `0x28457e0`: busca su componente de
// personaje (`0x4e59150`, columna 0x12 de la tabla de componentes), toma el número de tipo de +0x15c,
// el registro de ese tipo en la tabla `[0x90999a0]` (`0x4ef6450`) y, con la clave de +0xdc, la lista de
// la tabla de papeles (`0x18cfcc0`): la primera opción cuyas condiciones (sexo, etiquetas) cumple. Se
// lee cada vez, no se guarda. Los chicos del pedido cambiado salen con el tipo de su modelo (residente).
// La clave de las bailarinas tiene tres opciones: una para mujeres con otra etiqueta, "Bailarina" para
// mujeres y "Bailarín" para hombres, las dos últimas sin más condiciones y con el papel de bailarina
// (`ceb27116`). Hay cuatro tipos de bailarina, que difieren en una etiqueta (la zona).

/// La tabla de tipos de personaje: punteros a los registros (el primer u32 de cada uno es su número).
const TYPE_TABLE: usize = 0x0909_99a0;
/// El componente de personaje (columna 0x12): en +0x8 su personaje y en +0x15c el número de tipo (u16).
const CHARACTER_OWNER_AT: usize = 0x8;
const TYPE_INDEX_AT: usize = 0x15c;
/// En el registro de tipo: las etiquetas (+0xc cantidad, +0x10 puntero) y la clave de los papeles.
const TYPE_TAGS_AT: usize = 0x8;
const TYPE_KEY_AT: usize = 0xdc;
/// La clave del tipo de las bailarinas.
const DANCER_TYPE_KEY: u32 = 0xc254_e0af;
const MAX_TYPES: u32 = 1024;
/// Donde `0x28457e0` lee el número de tipo: `movzx ecx, word [r14+0x15c]; call 0x4ef6450`.
const ROLE_READ: usize = 0x0284_582c;
const ROLE_READ_STARTS: [u8; 9] = [0x41, 0x0F, 0xB7, 0x8E, 0x5C, 0x01, 0x00, 0x00, 0xE8];
/// Cambia el tipo de un personaje como lo hace el juego `(componente de personaje, número de tipo)`:
/// escribe el número y, si cambió, sigue en `0xc7fc50`, que arma lo que depende del tipo con los
/// valores de su registro (+0x38, +0x44, +0x4c, +0x58, +0x5c, +0x68, +0xcc, +0xd0) en este y otros
/// componentes. La usa la orden de los scripts que pone un tipo por nombre (`0xb4b170`).
const SET_TYPE: usize = 0x00c7_fc30;
const SET_TYPE_STARTS: [u8; 10] = [0x41, 0x89, 0xD0, 0x0F, 0xB7, 0x91, 0x5C, 0x01, 0x00, 0x00];
type SetTypeFn = unsafe extern "C" fn(u64, u32);
/// v20: lo que hace SET_PED_CAN_HEAD_IK (0xD3AACF233EE3E7F6, manejador 0x4bd8170): `0x4be1e40(personaje,
/// puede)` busca su componente por el número de +0x9c y, con `puede` en 0, prende el bit 3 de +0x5ac. A
/// los chicos se les apaga (en el abrazo del final del privado se les daba vuelta la cabeza).
const HEAD_IK: usize = 0x04be_1e40;
const HEAD_IK_STARTS: [u8; 8] = [0x53, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x85, 0xC9];
type HeadIkFn = unsafe extern "C" fn(u64, u8);
static HEAD_IK_OFF: AtomicBool = AtomicBool::new(false);

/// Le apaga el giro de cabeza a un stripper (si está prendido `HEAD_IK_OFF`).
fn head_ik_off(base: usize, ped: u64) -> bool {
    if !HEAD_IK_OFF.load(Ordering::Acquire) || base == 0 || !plausible(ped) {
        return false;
    }
    // SAFETY: la función del juego detrás de SET_PED_CAN_HEAD_IK (prólogo comprobado al instalar), con un
    // personaje vivo; corre en el hilo que crea personajes, como el cambio de tipo.
    unsafe { std::mem::transmute::<usize, HeadIkFn>(base + HEAD_IK)(ped, 0) };
    true
}

/// v22 (2026-12-13): la altura de verdad. `_GET_PED_HEIGHT` (0x8DEE048BE2B6E330, manejador 0x4bcccb0 →
/// 0x7df8d0) es la altura base del modelo por la escala del componente de la columna 0x22
/// (`0x4e726b0(número de +0x9c)`); `0x522cf70` la lee de +0x30/+0x34 (o la mezcla si +0x3c > 0). Los
/// nativos que le cambian la altura a alguien la ponen con `0x29688f0(componente, escala)`, que además le
/// rearma el tamaño, y la copia del privado la hereda del original (`0x24a60b0`). El +0x5c del pedido de
/// ropa (lo único que tocaba `DELIGHTS_STRIP_ALTURA` hasta la v21) no la mueve: por eso seguía habiendo
/// chicos bajitos (los de 0,945 y 0,973).
const SCALE_COMP: usize = 0x04e7_26b0;
const SCALE_COMP_STARTS: [u8; 12] = [0x89, 0xC8, 0x25, 0x00, 0x00, 0x3E, 0x00, 0x3D, 0x00, 0x00, 0x06, 0x00];
const SCALE_GET: usize = 0x0522_cf70;
const SCALE_GET_STARTS: [u8; 12] = [0xC5, 0xFA, 0x10, 0x41, 0x3C, 0xC5, 0xF0, 0x57, 0xC9, 0xC5, 0xF8, 0x2E];
const SCALE_SET: usize = 0x0296_88f0;
const SCALE_SET_STARTS: [u8; 12] = [0xC5, 0xFA, 0x10, 0x41, 0x30, 0xC5, 0xF8, 0x2E, 0xC1, 0x75, 0x02, 0x7B];
type ScaleCompFn = unsafe extern "C" fn(u32) -> u64;
type ScaleGetFn = unsafe extern "C" fn(u64) -> f32;
type ScaleSetFn = unsafe extern "C" fn(u64, f32);
/// Si se les sube la altura de verdad (`DELIGHTS_STRIP_ALTURA_REAL=0` lo apaga).
static HEIGHT_ON: AtomicBool = AtomicBool::new(false);
/// A quiénes ya se les subió, y cuántas veces (para el registro).
static HEIGHT_SAID: Mutex<Vec<(u64, u32)>> = Mutex::new(Vec::new());

/// Si un stripper es más bajo que la mínima (`DELIGHTS_STRIP_ALTURA`), le pone la mínima con la función del
/// juego y lo anota (la primera vez y si el juego se la vuelve a bajar).
/// Grabadora de voces (`crate::voces`, 2026-12-13): si un personaje está hablando. Es lo de adentro de
/// `IS_ANY_SPEECH_PLAYING` (0xA05C61368D6F8DCA, manejador 0x4bf5580): `0x21467b0(personaje)` mira un
/// byte del componente de voz (`0x52ec100(comp, 1)`).
const SPEECH_PLAYING: usize = 0x0214_67b0;
const SPEECH_PLAYING_STARTS: [u8; 15] = [0x48, 0x83, 0xEC, 0x28, 0x48, 0x85, 0xC9, 0x74, 0x1E, 0x8B, 0x89, 0x9C, 0x00, 0x00, 0x00];
type SpeechPlayingFn = unsafe extern "C" fn(u64) -> u8;
static SPEECH_ON: AtomicBool = AtomicBool::new(false);

/// v24: si el juego tiene cargado un modelo: lo que hace HAS_MODEL_LOADED (manejador 0x44695e0 →
/// 0x1b95e00) con los de personaje (tipo 6 en +0x99 de la ficha): `0x4f16110(índice) -> bool`.
const MODEL_LOADED: usize = 0x04f1_6110;
const MODEL_LOADED_STARTS: [u8; 24] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x28, 0x89, 0xCD, 0x81, 0xE5, 0xFF, 0xFF,
    0x3F, 0x00,
];
type ModelLoadedFn = unsafe extern "C" fn(u32) -> u8;
static MODEL_LOADED_ON: AtomicBool = AtomicBool::new(false);

/// v31: el pedido de carga de un personaje con su ropa, el que hace el juego antes de crear a uno (y, sin
/// ropa, REQUEST_MODEL, manejador 0x4461060 → 0x16f74f0): `0x7a0f90(casilla, &índice, &{aspecto, joaat,
/// marcas}, &0, 6, 1, 1 = usar esa ropa, &lugar)`. Deja en la casilla (u16) el número del pedido. Todo queda
/// cargado hasta que la casilla se suelta o se vuelve a llamar con otro.
const LOAD_PED: usize = 0x007a_0f90;
const LOAD_PED_STARTS: [u8; 24] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x38, 0x40, 0x8A, 0xAC, 0x24, 0xB0, 0x00,
    0x00, 0x00,
];
type LoadPedFn = unsafe extern "C" fn(*mut u16, *const u32, *const [u32; 3], *const u32, u8, u8, u8, *const Place);
static LOAD_PED_ON: AtomicBool = AtomicBool::new(false);

/// Un lugar como los guarda el juego (4 decimales, alineado a 16).
#[repr(C, align(16))]
struct Place([f32; 4]);
const MODEL_KIND_AT: usize = 0x99;
const MODEL_KIND_PED: u8 = 6;

/// v24: la función que le pone la voz a un personaje (`0x4c04000(personaje, hash)`, la que usa
/// SET_AMBIENT_VOICE_NAME, 0x4bf8350). El club les pone a sus bailarinas una de 14 voces (función 0x14f5c
/// del script 074c5c69), cada una con su banco de unas 500 frases en audio.rpf. A los chicos va siempre
/// la de `DELIGHTS_STRIP_VOZ` (98c1eded, banco 603931000); a una bailarina original que le toque esa, otra.
const VOICE_SET: usize = 0x04c0_4000;
const VOICE_SET_STARTS: [u8; 7] = [0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x50];
const DANCER_VOICES: [u32; 14] = [
    0x4da8_4119, 0x986f_24ed, 0x98c1_eded, 0xc32e_af6f, 0xbd34_89e3, 0xee79_3d17, 0x4715_2850, 0xbde4_3144, 0x75a8_1a08,
    0x49c2_5ecb, 0x8feb_980d, 0x2924_721d, 0x614c_54b0, 0xb73e_225c,
];
const BOY_VOICE_DEFAULT: u32 = 0x98c1_eded;
pub static BOY_VOICE: AtomicU32 = AtomicU32::new(0);
static VOICES_LOGGED: AtomicU32 = AtomicU32::new(0);

/// Al ponerle la voz a un personaje: si es una de bailarina, a los chicos la de todos.
unsafe extern "C" fn voice_entered(regs: *mut Regs) {
    // SAFETY: los registros que guardó `enganche`.
    let regs = unsafe { &mut *regs };
    let (ped, hash) = (regs.rcx, regs.rdx as u32);
    let boy_voice = BOY_VOICE.load(Ordering::Relaxed);
    if boy_voice == 0 || ped == 0 || !DANCER_VOICES.contains(&hash) {
        return;
    }
    let Ok(new) = std::panic::catch_unwind(|| {
        let model = model_of(ped).unwrap_or(0);
        let boy = SPAWN_SWAP.get().is_some_and(|s| s.to.iter().any(|t| t.model == model));
        let new = if boy {
            boy_voice
        } else if hash == boy_voice {
            DANCER_VOICES.iter().copied().find(|&v| v != boy_voice).unwrap_or(hash)
        } else {
            hash
        };
        if VOICES_LOGGED.fetch_add(1, Ordering::Relaxed) < 300 {
            let who = if boy { "chico" } else { "chica" };
            let changed = if new == hash { String::new() } else { format!(" -> {new:08x}") };
            queue(format!("voz ped={ped:#x} modelo={model:08x} {who} voz={hash:08x}{changed}"));
        }
        new
    }) else {
        return;
    };
    if new != hash {
        regs.rdx = u64::from(new);
    }
}
static SPEECH_LAST_MS: AtomicU64 = AtomicU64::new(0);
static SPEECH_LINES: AtomicU32 = AtomicU32::new(0);
/// Los strippers que están hablando (personaje → modelo).
static TALKING: LazyLock<Mutex<HashMap<u64, u32>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Le avisa a la grabadora cuándo cada stripper empieza y termina de hablar (cada 30 ms).
fn speech_step() {
    let base = BASE.load(Ordering::Acquire);
    if base == 0 || !SPEECH_ON.load(Ordering::Acquire) {
        return;
    }
    let now_ms = crate::voces::ms();
    if now_ms.saturating_sub(SPEECH_LAST_MS.load(Ordering::Relaxed)) < 30 {
        return;
    }
    SPEECH_LAST_MS.store(now_ms, Ordering::Relaxed);
    let peds: Vec<(u64, u32)> = {
        let Ok(peds) = ROLE_PEDS.try_lock() else { return };
        peds.iter().map(|(&p, &m)| (p, m)).collect()
    };
    crate::voces::set_active(!peds.is_empty());
    let Ok(mut talking) = TALKING.lock() else { return };
    talking.retain(|&ped, &mut model| {
        let alive = peds.contains(&(ped, model)) && model_of(ped) == Some(model);
        if !alive {
            crate::voces::speech(ped, model, false);
        }
        alive
    });
    // SAFETY: función del juego comprobada al instalar; recibe el personaje y mira su componente.
    let playing = unsafe { std::mem::transmute::<usize, SpeechPlayingFn>(base + SPEECH_PLAYING) };
    for (ped, model) in peds {
        if !plausible(ped) || model_of(ped) != Some(model) {
            continue;
        }
        // SAFETY: hilo del juego; personaje vivo con su modelo.
        let now = unsafe { playing(ped) } != 0;
        if now == talking.contains_key(&ped) {
            continue;
        }
        if now {
            talking.insert(ped, model);
            if SPEECH_LINES.fetch_add(1, Ordering::Relaxed) < 400 {
                queue(format!("habla ped={ped:#x} modelo={model:08x} t={now_ms}"));
            }
        } else {
            talking.remove(&ped);
        }
        crate::voces::speech(ped, model, now);
    }
}

fn raise_height(base: usize, ped: u64) {
    let min = f32::from_bits(MIN_SCALE.load(Ordering::Relaxed));
    if !HEIGHT_ON.load(Ordering::Acquire) || base == 0 || !(min > 0.0) || !plausible(ped) {
        return;
    }
    let Some(id) = read::<u32>(ped as usize + APPEARANCE_ID_AT) else { return };
    // SAFETY: funciones del juego con el prólogo comprobado al instalar, con un personaje vivo; corre en
    // el hilo que crea personajes, como el giro de cabeza y el cambio de tipo.
    let before = unsafe {
        let comp = std::mem::transmute::<usize, ScaleCompFn>(base + SCALE_COMP)(id);
        if !plausible(comp) {
            return;
        }
        let now = std::mem::transmute::<usize, ScaleGetFn>(base + SCALE_GET)(comp);
        if !(now > 0.0) || now >= min - 0.001 {
            return;
        }
        std::mem::transmute::<usize, ScaleSetFn>(base + SCALE_SET)(comp, min);
        now
    };
    let Ok(mut said) = HEIGHT_SAID.lock() else { return };
    let times = match said.iter_mut().find(|e| e.0 == ped) {
        Some(e) => {
            e.1 += 1;
            e.1
        }
        None => {
            if said.len() >= 256 {
                said.remove(0);
            }
            said.push((ped, 1));
            1
        }
    };
    if times <= 3 {
        let again = if times > 1 { " (el juego se la había vuelto a bajar)" } else { "" };
        queue(format!("altura ped={ped:#x} modelo={:08x} {before:.3} -> {min:.3}{again}", model_of(ped).unwrap_or(0)));
    }
}

// ─── v21: el baile de Jason para los chicos (2026-12-08) ────────────────────────────────────────

/// Búsqueda de un diccionario de animación por hash (la de DOES_ANIM_DICT_EXIST): pasa el hash por la
/// tabla de alias (`0x311360`) y lo busca en el mapa del almacén. Al instalar se mira que lea las
/// direcciones de abajo.
const DICT_FIND: usize = 0x0446_d550;
const DICT_FIND_STARTS: [u8; 0x3b] = [
    0x56, 0x48, 0x83, 0xEC, 0x30, 0x85, 0xC9, 0x74, 0x5E, 0x48, 0x8D, 0x74, 0x24, 0x2C, 0x89, 0xCA, 0x48, 0x89, 0xF1, 0xE8,
    0xF8, 0x3D, 0xEA, 0xFB, 0x8B, 0x0E, 0x4C, 0x8B, 0x05, 0x17, 0xF9, 0x6C, 0x06, 0x31, 0xD2, 0x89, 0xC8, 0xF7, 0x35, 0x15,
    0xF9, 0x6C, 0x06, 0x41, 0x8B, 0x14, 0x90, 0x83, 0xFA, 0xFF, 0x74, 0x33, 0x48, 0x8B, 0x05, 0xED, 0xF8, 0x6C, 0x06,
];
/// Mapa del almacén de diccionarios: entradas `{hash, casillero, siguiente}` de 12 bytes (`u32::MAX` al
/// final de cada cadena), el primer índice de cada balde y cuántos baldes hay (`hash % baldes`).
const DICT_ENTRIES: usize = 0x0ab3_ce78;
const DICT_BUCKETS: usize = 0x0ab3_ce88;
const DICT_BUCKET_COUNT: usize = 0x0ab3_ce90;
/// `gameplay@locomotion@female_type@stripper@normal@var_0{1,2}@idle_var_0{1,2,3}@stance_neutral`: el
/// «parado» de las bailarinas (un clip, `idle`).
const DANCER_IDLES: [u32; 6] = [0xe2a2_bec7, 0xb744_e782, 0x2335_6aea, 0xc09e_155e, 0x52f2_4601, 0xa35c_107a];
/// `…@female_type@stripper@normal@fancy_walk@walk_{slow,very_slow}@stance_neutral` y
/// `…@simple_walk@walk{,_slow,_very_slow}@stance_neutral`: su caminar.
const DANCER_WALKS: [u32; 5] = [0xbd68_7306, 0x278a_c9b6, 0x1067_b49d, 0x5280_17f1, 0xc658_740a];
/// `gameplay@locomotion@male_character@jason@special@dance@stripclub@solo@headbobbing@standing@idle@stance_neutral`
/// (clip `idle`, como el de ellas).
const JASON_CLUB_IDLE: u32 = 0xbb1e_00ad;
/// `…@jason@special@dance@stripclub@solo@standing@walk@stance_neutral` (los mismos 4 clips que el
/// caminar de ellas).
const JASON_CLUB_WALK: u32 = 0x7220_f4fc;
/// Diccionario de las bailarinas → el de Jason que va en su lugar.
static DANCE_SWAP: OnceLock<Vec<(u32, u32)>> = OnceLock::new();
/// Vueltas de `dance_step` y líneas que lleva escritas (para no llenar el registro).
static DANCE_ROUNDS: AtomicU32 = AtomicU32::new(0);
static DANCE_LINES: AtomicU32 = AtomicU32::new(0);
/// El mapa en la vuelta anterior (entradas, baldes, cuántos): se toca solo si no se movió.
static DANCE_MAP_LAST: Mutex<Option<(u64, u64, u32)>> = Mutex::new(None);

/// La entrada del mapa de diccionarios de un hash: dónde está y su casillero.
fn dict_entry(base: usize, hash: u32) -> Option<(usize, u32)> {
    let entries = read::<u64>(base + DICT_ENTRIES).filter(|&p| plausible(p))? as usize;
    let buckets = read::<u64>(base + DICT_BUCKETS).filter(|&p| plausible(p))? as usize;
    let count = read::<u32>(base + DICT_BUCKET_COUNT).filter(|&n| n != 0)?;
    let mut i = read::<u32>(buckets + (hash % count) as usize * 4)?;
    for _ in 0..100_000 {
        if i == u32::MAX {
            return None;
        }
        let at = entries + i as usize * 12;
        let [key, slot, next] = read::<[u32; 3]>(at)?;
        if key == hash {
            return Some((at, slot));
        }
        i = next;
    }
    None
}

/// Si en esa dirección hay memoria de lectura y escritura (sin guardia).
fn writable(at: usize) -> bool {
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_EXECUTE_READWRITE, PAGE_GUARD, PAGE_READWRITE, VirtualQuery,
    };
    // SAFETY: estructura nuestra, en cero; VirtualQuery la llena o devuelve 0.
    let mut mbi: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: como arriba.
    if unsafe { VirtualQuery(at as *const _, &mut mbi, std::mem::size_of::<MEMORY_BASIC_INFORMATION>()) } == 0 {
        return false;
    }
    mbi.State == MEM_COMMIT && mbi.Protect & PAGE_GUARD == 0 && mbi.Protect & (PAGE_READWRITE | PAGE_EXECUTE_READWRITE) != 0
}

/// Cambia un `u32` de la memoria del juego de un solo golpe, si está alineado y se puede escribir.
fn store_u32(at: usize, value: u32) -> bool {
    if at % 4 != 0 || !writable(at) || read::<u32>(at).is_none() {
        return false;
    }
    // SAFETY: una entrada del mapa de diccionarios (memoria del juego de lectura y escritura, recién
    // mirada), alineada; un store atómico para que ningún hilo lea medio número.
    unsafe { AtomicU32::from_ptr(at as *mut u32).store(value, Ordering::SeqCst) };
    true
}

/// Cada 2 s (la vuelta por la lista): cuando el mapa de diccionarios ya está y no se movió desde la
/// vuelta anterior, a cada diccionario de las bailarinas le pone el casillero del de Jason; si el juego
/// lo vuelve a cambiar, otra vez. Anota lo que cambia y, al minuto, lo que no encuentra.
fn dance_step(base: usize) {
    let Some(pairs) = DANCE_SWAP.get().filter(|p| !p.is_empty()) else { return };
    let round = DANCE_ROUNDS.fetch_add(1, Ordering::Relaxed);
    let map = (
        read::<u64>(base + DICT_ENTRIES).unwrap_or(0),
        read::<u64>(base + DICT_BUCKETS).unwrap_or(0),
        read::<u32>(base + DICT_BUCKET_COUNT).unwrap_or(0),
    );
    let still = {
        let Ok(mut last) = DANCE_MAP_LAST.lock() else { return };
        let still = *last == Some(map);
        *last = Some(map);
        still
    };
    if !still || !plausible(map.0) || !plausible(map.1) || map.2 == 0 {
        if round == 30 {
            queue(format!("baile: al minuto el mapa de diccionarios no está quieto ({:#x} {:#x} {})", map.0, map.1, map.2));
        }
        return;
    }
    let mut changed = String::new();
    let mut missing = String::new();
    for &(from, to) in pairs {
        let Some((_, slot)) = dict_entry(base, to) else {
            let _ = write!(missing, " {to:08x}");
            continue;
        };
        match dict_entry(base, from) {
            Some((_, now)) if now == slot => {}
            Some((at, now)) => {
                if store_u32(at + 4, slot) {
                    let _ = write!(changed, " {from:08x}:{now:x}->{to:08x}:{slot:x}");
                } else {
                    let _ = write!(missing, " {from:08x}(no_se_pudo_escribir)");
                }
            }
            None => {
                let _ = write!(missing, " {from:08x}");
            }
        }
    }
    if !changed.is_empty() && DANCE_LINES.fetch_add(1, Ordering::Relaxed) < 40 {
        queue(format!("baile: diccionarios de bailarina con el baile de Jason (vuelta {round}):{changed}"));
    }
    if !missing.is_empty() && (round == 30 || DANCE_LINES.load(Ordering::Relaxed) > 0 && round % 300 == 0) {
        queue(format!("baile: faltan en el mapa (vuelta {round}):{missing}"));
    }
}
/// Si la función de arriba está donde se espera (se mira al instalar); si no, el número va a mano.
static SET_TYPE_OK: AtomicBool = AtomicBool::new(false);
/// Byte de marcas del componente de personaje y su bit de hombre: lo copia al crearlo de la ficha del
/// modelo (+0x294, bit 2) y lo miran las condiciones «¿es hombre?» (`0x4f84d0`) y «¿es mujer?»
/// (`0x20ec7f0`), las tablas de papeles y las de tipo. Ninguna función del juego lo cambia después.
const SEX_FLAGS_AT: usize = 0x2b;
const MALE_BIT: u8 = 0x08;
/// `DELIGHTS_STRIP_MUJER`: 0 nada, 1 todos los strippers con sexo de mujer, 2 uno sí y uno no.
static FEMALE_MODE: AtomicU32 = AtomicU32::new(0);
/// Cuenta de strippers creados, para el uno sí y uno no.
static FEMALE_TURN: AtomicU32 = AtomicU32::new(0);
/// Lo que las bailarinas originales traen al crearlas y a los chicos les falta (visto en vivo el
/// 2026-12-07): la categoría del componente (+0x148: 2 ellas, 3 ellos) y la etiqueta 2a13d29a en
/// la lista de etiquetas del momento (+0xd8 capacidad, +0xdc cantidad, etiquetas desde +0xe0).
/// `DELIGHTS_STRIP_CATEGORIA=1` se las copia a los strippers al crearlos.
const CATEGORY_AT: usize = 0x148;
const DANCER_CATEGORY: u32 = 2;
const RUNTIME_TAGS_AT: usize = 0xd8;
const DANCER_TAG: u32 = 0x2a13_d29a;
static COPY_CATEGORY: AtomicBool = AtomicBool::new(false);
/// El tipo con el que nace un personaje: `0xb4aad0` → `0xb4b0e0` → `0xb4b2c0` toma un tipo base (del
/// componente, del pedido, del perfil o del modelo) y `0x376f410(&salida, &base, &datos)` busca su
/// variante según unos datos que arma en la pila: +0 sexo (1 hombre; sale de la ficha del modelo,
/// +0x294 bit 2), +4 categoría (+0x148 del componente), +8 otro número (del modelo, +0x168) y
/// +0x10/+0x18/+0x20 listas de etiquetas. El tipo base de los chicos y de las bailarinas sale de su
/// modelo (+0x170; visto en vivo el 2026-12-07): el de las bailarinas (77958696) es c254e0af,
/// «Stripper», cuyas 4 variantes solo miran la etiqueta de la zona (6aa2f27e, be22c735, c0d0a7ad,
/// 4d87f733) y dan los 4 tipos de bailarina; el de a91d3abc es 63401522, con 4 variantes de vecino
/// (clave 22b007fa) por zona y más de 100 al azar. El mod les cambiaba el tipo recién después, y el
/// club ya los había anotado como gente común. `DELIGHTS_STRIP_TIPO=1`: mientras se crea un stripper, la
/// búsqueda recibe la base c254e0af en vez de la de su modelo (el modelo no se toca).
const TYPE_RESOLVE: usize = 0x0376_f410;
const TYPE_RESOLVE_STARTS: [u8; 9] = [0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x28];
static TYPE_AS_DANCER: AtomicBool = AtomicBool::new(false);
/// El hilo que está creando un stripper (0: ninguno).
static STRIPPER_CREATING: AtomicU32 = AtomicU32::new(0);
/// Lo que vio el enganche en la última creación de un stripper: tipo base << 32 | 1 << 31 (pasó) |
/// sexo << 24 | categoría << 16 | lo de +8 (16 bits bajos).
static TYPE_NOTE: AtomicU64 = AtomicU64::new(0);
/// Agrega a un personaje la pieza de la columna 0x23 (`rcx`, `rdx`, `r8d` = su número, `r9` = la
/// pieza si ya está armada); dentro lleva +0x10 marcas, +0x14 hasta 4 bytes que eligen un objeto de la
/// tabla 0x99fcb78 y +0x18 cuántos. La tienen las bailarinas del club, los patovicas y algunos
/// clientes; los chicos cambiados no. `DELIGHTS_DIAG_ESCENA=1` anota quién la pone.
const SCENE_ADD: usize = 0x0115_5270;
const SCENE_ADD_STARTS: [u8; 9] = [0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x28];
/// Lo que anota el enganche, sin pedir memoria ni llamar a Windows (corre en hilos del juego, quizás
/// con poca pila): por vez, el número (con el bit alto de «lista»), r9, rcx, la vuelta y hasta 8
/// direcciones de código de la pila. El hilo del registro las pasa al archivo.
const SCENE_SLOTS: usize = 512;
const SCENE_WORDS: usize = 12;
static SCENE_BUF: [[AtomicU64; SCENE_WORDS]; SCENE_SLOTS] =
    [const { [const { AtomicU64::new(0) }; SCENE_WORDS] }; SCENE_SLOTS];
static SCENE_TAKEN: AtomicUsize = AtomicUsize::new(0);
static SCENE_SHOWN: AtomicUsize = AtomicUsize::new(0);
const SCENE_READY: u64 = 1 << 63;
/// Lo que pone a andar cada escena (rcx = la escena: +0x6c cuántos participantes, +0x70 la lista de
/// 0x40 bytes con +0 su papel y +8 su personaje). Es la que arma los grupos de las bailarinas
/// (`0x3b3bae0` → `0x3b3c010`). Con `DELIGHTS_DIAG_ESCENA=1` se juntan las escenas que pasan por acá.
const SCENE_UPDATE: usize = 0x03b3_62d0;
const SCENE_UPDATE_STARTS: [u8; 8] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54];
static SCENES: [AtomicU64; 2048] = [const { AtomicU64::new(0) }; 2048];
/// Las escenas ya escritas: cuántas veces y cuándo (se escriben al verlas y otra vez 30 s después).
static SCENES_SHOWN: LazyLock<Mutex<HashMap<u64, (u32, Instant)>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
/// Cada cuánto se revisa que los strippers sigan con el tipo de bailarina.
const ROLE_EVERY: Duration = Duration::from_secs(1);
const MAX_ROLE_PEDS: usize = 256;

static ROLE_ON: AtomicBool = AtomicBool::new(false);
/// Los strippers vivos (personaje → modelo), para revisarles el tipo.
static ROLE_PEDS: LazyLock<Mutex<HashMap<u64, u32>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static ROLE_LAST: Mutex<Option<Instant>> = Mutex::new(None);
/// Los tipos de bailarina de la tabla: número y etiquetas.
static DANCER_TYPES: OnceLock<Vec<(u16, Vec<u32>)>> = OnceLock::new();
static ROLE_LINES: AtomicU32 = AtomicU32::new(0);

/// Si hay que reconocer a los que salen de un pedido cambiado (por la ropa o por el papel).
fn tracking() -> bool {
    STRIP_ON.load(Ordering::Relaxed) || ROLE_ON.load(Ordering::Relaxed)
}

/// Las etiquetas de un registro de tipo.
fn type_tags(rec: usize) -> Vec<u32> {
    let count = read::<u32>(rec + TYPE_TAGS_AT + 4).unwrap_or(0).min(16) as usize;
    let Some(list) = read::<u64>(rec + TYPE_TAGS_AT + 8).filter(|&p| plausible(p)) else {
        return Vec::new();
    };
    (0..count).filter_map(|i| read::<u32>(list as usize + i * 4)).collect()
}

/// Los tipos de bailarina de la tabla (se buscan una vez).
fn dancer_types(base: usize) -> Option<&'static [(u16, Vec<u32>)]> {
    if let Some(found) = DANCER_TYPES.get() {
        return Some(found);
    }
    let table = read::<u64>(base + TYPE_TABLE).filter(|&p| plausible(p))? as usize;
    let mut found = Vec::new();
    for number in 0..MAX_TYPES {
        let Some(rec) = read::<u64>(table + number as usize * 8).filter(|&p| plausible(p)) else { continue };
        let rec = rec as usize;
        if read::<u32>(rec) == Some(number) && read::<u32>(rec + TYPE_KEY_AT) == Some(DANCER_TYPE_KEY) {
            found.push((number as u16, type_tags(rec)));
        }
    }
    if found.is_empty() {
        return None;
    }
    let mut line = String::from("papel: tipos de bailarina");
    for (number, tags) in &found {
        let _ = write!(line, " {number}[{}]", tags.iter().map(|t| format!("{t:08x}")).collect::<Vec<_>>().join(","));
    }
    queue(line);
    Some(DANCER_TYPES.get_or_init(|| found))
}

/// Le da a un stripper el tipo de las bailarinas: el que comparte una etiqueta (la zona) con el tipo
/// que tiene, o el primero. Nada si ya lo tiene; error si no se encuentra su componente.
fn make_dancer(base: usize, ped: u64, female: bool) -> Result<Option<String>, &'static str> {
    let column = (CHARACTER_START_AT, CHARACTER_EACH_AT);
    let comp = component(base, ped, CHARACTER_COLUMN, column.0, column.1).ok_or("sin componente")? as usize;
    if read::<u64>(comp + CHARACTER_OWNER_AT) != Some(ped) {
        return Err("el componente es de otro");
    }
    // Primero el sexo, para que el cambio de tipo elija ya las opciones de mujer.
    let mut sex = "";
    if female {
        if let Some(flags) = read::<u8>(comp + SEX_FLAGS_AT).filter(|f| f & MALE_BIT != 0) {
            // SAFETY: el byte de marcas del componente de este personaje (su +0x8 lo apunta), recién
            // leído; corre en el hilo que crea personajes, al volver la creación.
            unsafe { ((comp + SEX_FLAGS_AT) as *mut u8).write(flags & !MALE_BIT) };
            sex = " mujer";
        }
    }
    let table = read::<u64>(base + TYPE_TABLE).filter(|&p| plausible(p)).ok_or("sin tabla de tipos")? as usize;
    let now = read::<u16>(comp + TYPE_INDEX_AT).ok_or("sin tipo")?;
    let rec = read::<u64>(table + usize::from(now) * 8).filter(|&p| plausible(p)).ok_or("tipo sin registro")? as usize;
    let key = read::<u32>(rec + TYPE_KEY_AT).unwrap_or(0);
    if key == DANCER_TYPE_KEY {
        // Ya nació con el tipo (DELIGHTS_STRIP_TIPO): falta solo lo que va con el sexo de mujer.
        let copied = if female && COPY_CATEGORY.load(Ordering::Acquire) { copy_category(comp) } else { String::new() };
        if sex.is_empty() && copied.is_empty() {
            return Ok(None);
        }
        return Ok(Some(format!(
            "papel ped={ped:#x} modelo={:08x} nació con el tipo {now} de bailarina{sex}{copied}",
            model_of(ped).unwrap_or(0)
        )));
    }
    let tags = type_tags(rec);
    let types = dancer_types(base).ok_or("no hay tipos de bailarina")?;
    let same_zone = types.iter().find(|(_, t)| t.iter().any(|x| *x != DANCER_TYPE_KEY && tags.contains(x)));
    let (pick, _) = same_zone.or(types.first()).ok_or("no hay tipos de bailarina")?;
    let before = role_fields(comp);
    let how = if SET_TYPE_OK.load(Ordering::Acquire) {
        // SAFETY: la función del juego que cambia el tipo, con el componente de personaje de este
        // personaje (su +0x8 lo apunta) y un número de tipo de la tabla; corre en el hilo que crea
        // personajes, al volver la creación, como el resto de lo que se le hace al crearlo.
        unsafe { std::mem::transmute::<usize, SetTypeFn>(base + SET_TYPE)(comp as u64, u32::from(*pick)) };
        "con el juego"
    } else {
        // SAFETY: el número de tipo (u16) del componente de este personaje, recién leído; mismo hilo.
        unsafe { ((comp + TYPE_INDEX_AT) as *mut u16).write_unaligned(*pick) };
        "a mano"
    };
    // Después del cambio de tipo, por si lo recalcula.
    let copied = if female && COPY_CATEGORY.load(Ordering::Acquire) { copy_category(comp) } else { String::new() };
    Ok(Some(format!(
        "papel ped={ped:#x} modelo={:08x} tipo {now} (clave {key:08x} etiquetas {}) -> {pick}{}{sex} {how}{copied}: {before} -> {}",
        model_of(ped).unwrap_or(0),
        tags.iter().map(|t| format!("{t:08x}")).collect::<Vec<_>>().join(","),
        if same_zone.is_some() { " (misma zona)" } else { " (el primero)" },
        role_fields(comp)
    )))
}

/// Le copia al componente de personaje de un stripper la categoría y la etiqueta de las bailarinas
/// originales (ver `CATEGORY_AT`); devuelve qué cambió.
fn copy_category(comp: usize) -> String {
    let mut done = String::new();
    if let Some(old) = read::<u32>(comp + CATEGORY_AT).filter(|&c| c != DANCER_CATEGORY) {
        // SAFETY: un u32 del componente de este personaje, recién leído; corre en el hilo que crea
        // personajes, al volver la creación.
        unsafe { ((comp + CATEGORY_AT) as *mut u32).write_unaligned(DANCER_CATEGORY) };
        let _ = write!(done, " categoria {old}->{DANCER_CATEGORY}");
    }
    let at = comp + RUNTIME_TAGS_AT;
    if let (Some(cap), Some(count)) = (read::<u32>(at), read::<u32>(at + 4)) {
        let has = (0..count.min(cap).min(16)).any(|i| read::<u32>(at + 8 + i as usize * 4) == Some(DANCER_TAG));
        if !has && count < cap && cap <= 16 {
            // SAFETY: la lista de etiquetas del mismo componente (capacidad y cantidad recién leídas,
            // lugar libre dentro de la capacidad); mismo hilo.
            unsafe {
                ((at + 8 + count as usize * 4) as *mut u32).write_unaligned(DANCER_TAG);
                ((at + 4) as *mut u32).write_unaligned(count + 1);
            }
            done.push_str(" etiqueta 2a13d29a");
        }
    }
    done
}

/// Diagnóstico (`DELIGHTS_DIAG_ESCENA=1`): anota a quién le ponen la pieza de la columna 0x23 y desde dónde.
/// Solo guarda números en `SCENE_BUF`; `scene_drain` los escribe.
unsafe extern "C" fn scene_add_entered(regs: *mut Regs) {
    // SAFETY: los registros que guardó `enganche` y su lugar de vuelta en la pila.
    let regs = unsafe { &*regs };
    let slot = SCENE_TAKEN.fetch_add(1, Ordering::Relaxed);
    let Some(e) = SCENE_BUF.get(slot) else { return };
    let base = BASE.load(Ordering::Relaxed);
    e[1].store(regs.r9, Ordering::Relaxed);
    e[2].store(regs.rcx, Ordering::Relaxed);
    e[3].store(regs.ret, Ordering::Relaxed);
    let at = (&raw const regs.ret) as usize;
    let (low, high): (usize, usize);
    // SAFETY: lee los límites de la pila de este hilo del TEB (gs:[0x10] y gs:[0x8]); no escribe nada.
    unsafe {
        std::arch::asm!("mov {0}, gs:[0x10]", "mov {1}, gs:[0x8]", out(reg) low, out(reg) high,
            options(nostack, readonly, preserves_flags));
    }
    // Solo si la vuelta cae en la pila que dice el TEB (en una fibra puede no ser así): de ahí hasta su
    // base todo está en uso, así que se puede leer.
    if at >= low && at < high {
        let end = high.min(at + 512 * 8);
        let (mut p, mut n) = (at + 8, 0);
        while p + 8 <= end && n < SCENE_WORDS - 4 {
            // SAFETY: una palabra de la pila de este hilo entre su vuelta y su base (ver arriba).
            let w = unsafe { (p as *const usize).read() };
            if w > base && TEXT.contains(&(w - base)) {
                e[4 + n].store(w as u64, Ordering::Relaxed);
                n += 1;
            }
            p += 8;
        }
    }
    e[0].store(u64::from(regs.r8 as u32) | SCENE_READY, Ordering::Release);
}

/// Anota la escena (rcx) en `SCENES` si no está; sin pedir memoria ni llamar a Windows.
unsafe extern "C" fn scene_update_entered(regs: *mut Regs) {
    // SAFETY: los registros que guardó `enganche`.
    let s = unsafe { (*regs).rcx };
    if s == 0 {
        return;
    }
    let mut i = ((s >> 4) as usize).wrapping_mul(0x9e37_79b9) % SCENES.len();
    for _ in 0..SCENES.len() {
        match SCENES[i].compare_exchange(0, s, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return,
            Err(v) if v == s => return,
            Err(_) => i = (i + 1) % SCENES.len(),
        }
    }
}

/// Escribe las escenas nuevas (y otra vez a los 30 s) con sus participantes: papel, personaje y modelo.
fn scenes_drain(base: usize) {
    let Ok(mut shown) = SCENES_SHOWN.lock() else { return };
    let now = Instant::now();
    for slot in &SCENES {
        let s = slot.load(Ordering::Relaxed);
        if s == 0 {
            continue;
        }
        let again = match shown.get(&s) {
            None => false,
            Some(&(1, when)) if now.duration_since(when) >= Duration::from_secs(30) => true,
            Some(_) => continue,
        };
        let s = s as usize;
        let count = read::<u32>(s + 0x6c).unwrap_or(0);
        let list = read::<u64>(s + 0x70).unwrap_or(0) as usize;
        let mut line = format!(
            "escena {s:#x}{} +0x20={:#x} +0x28={:#x} +0x30={:#x} +0x34={:#x} participantes={count}:",
            if again { " (30 s después)" } else { "" },
            read::<u64>(s + 0x20).unwrap_or(0),
            read::<u32>(s + 0x28).unwrap_or(0),
            read::<u32>(s + 0x30).unwrap_or(0),
            read::<u32>(s + 0x34).unwrap_or(0)
        );
        for k in 0..count.min(12) as usize {
            let e = list + k * 0x40;
            let ped = read::<u64>(e + 8).unwrap_or(0);
            let model = if plausible(ped) { model_of(ped).unwrap_or(0) } else { 0 };
            let ours = ROLE_PEDS.try_lock().is_ok_and(|m| m.contains_key(&ped));
            let kind = if plausible(ped) { type_of(base, ped) } else { None };
            let _ = write!(
                line,
                " [{k}] papel={:08x} ped={ped:#x} modelo={model:08x}{}{} resto={:x}/{:x}/{:x}",
                read::<u32>(e).unwrap_or(0),
                if ours { " CHICO" } else { "" },
                kind.map_or(String::new(), |(n, key)| format!(" tipo={n}:{key:08x}")),
                read::<u64>(e + 0x10).unwrap_or(0),
                read::<u64>(e + 0x18).unwrap_or(0),
                read::<u64>(e + 0x20).unwrap_or(0)
            );
        }
        queue(line);
        shown.insert(s as u64, (if again { 2 } else { 1 }, now));
    }
}

/// El número de tipo de un personaje (+0x15c de su componente de personaje) y la clave de ese tipo.
fn type_of(base: usize, ped: u64) -> Option<(u16, u32)> {
    let comp = component(base, ped, CHARACTER_COLUMN, CHARACTER_START_AT, CHARACTER_EACH_AT)? as usize;
    if read::<u64>(comp + CHARACTER_OWNER_AT) != Some(ped) {
        return None;
    }
    let table = read::<u64>(base + TYPE_TABLE).filter(|&p| plausible(p))? as usize;
    let now = read::<u16>(comp + TYPE_INDEX_AT)?;
    let rec = read::<u64>(table + usize::from(now) * 8).filter(|&p| plausible(p))? as usize;
    Some((now, read::<u32>(rec + TYPE_KEY_AT).unwrap_or(0)))
}

/// `DELIGHTS_DIAG_NATIVOS=1`: qué comandos del script llegan a las bailarinas, originales y chicos aparte.
/// 0x4372d0 pasa el número que usa el script para una cosa (16 bytes) a la cosa; lo llaman 26 ayudantes
/// (el de personajes, 0x526e340, vuelve en 0x526e34a y lo usan unos 1430 comandos). Cuando lo que devuelve
/// es una bailarina se anota quién lo llamó (el ayudante) y quién llamó al ayudante (el comando: la vuelta
/// que está arriba del marco del ayudante, que se mide con el .pdata/.xdata del exe).
const HANDLE_TO_ENTITY: usize = 0x0043_72d0;
const HANDLE_TO_ENTITY_STARTS: [u8; 6] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x54];
static HANDLE_AFTER: AtomicUsize = AtomicUsize::new(0);
/// Las bailarinas que se miran, cada una con su casilla fija: el personaje, con el bit 63 si es un chico.
static WATCH: [AtomicU64; 128] = [const { AtomicU64::new(0) }; 128];
/// Cuántas bailarinas vivas hay en `WATCH` (0: no se toma la vuelta de nadie).
static WATCH_COUNT: AtomicUsize = AtomicUsize::new(0);
/// Por lugar en la lista de personajes: su casilla en `WATCH` más uno (0: no es bailarina).
static WATCH_BY_POOL: [AtomicU8; MAX_SLOTS as usize] = [const { AtomicU8::new(0) }; MAX_SLOTS as usize];
static POOL_FIRST: AtomicU64 = AtomicU64::new(0);
static POOL_SIZE: AtomicU64 = AtomicU64::new(0);
/// Cuántos comandos le llegaron a cada casilla.
static PED_HITS: [AtomicU32; 128] = [const { AtomicU32::new(0) }; 128];
const SITES: usize = 4096;
/// (ayudante << 32 | comando), como RVA; y cuántas veces con originales y con chicos.
static SITE_KEY: [AtomicU64; SITES] = [const { AtomicU64::new(0) }; SITES];
static SITE_ORIGINAL: [AtomicU32; SITES] = [const { AtomicU32::new(0) }; SITES];
static SITE_CHICO: [AtomicU32; SITES] = [const { AtomicU32::new(0) }; SITES];
static SITE_LOST: AtomicU32 = AtomicU32::new(0);
/// El .pdata del exe (RVA << 32 | cantidad de entradas) y el tamaño de la imagen, revisados al instalar.
static PDATA: AtomicU64 = AtomicU64::new(0);
static IMAGE_SIZE: AtomicUsize = AtomicUsize::new(0);
const ORIGINAL_DANCERS: [u32; 2] = [0x7795_8696, 0xe61d_b54c];
/// Bailarinas recién creadas, por lugar en la lista de personajes (1 original, 2 chico): se miran desde
/// que nacen, unos 10 s, antes de que la vuelta de cada 2 s las pase a `WATCH`.
static BIRTH_KIND: [AtomicU8; MAX_SLOTS as usize] = [const { AtomicU8::new(0) }; MAX_SLOTS as usize];
static BIRTH_ROUND: [AtomicU32; MAX_SLOTS as usize] = [const { AtomicU32::new(0) }; MAX_SLOTS as usize];
static BIRTH_COUNT: AtomicUsize = AtomicUsize::new(0);
static ROUND_NOW: AtomicU32 = AtomicU32::new(0);
/// Marca, en el lugar del comando, de lo que llegó en esos primeros segundos.
const BIRTH_BIT: u64 = 0x8000_0000;
/// Por lugar en la lista: el juego de ropa que contestó C876053467457493 la última vez, y cuántas veces
/// el club le preguntó A05C61368D6F8DCA y cuántas le dio que sí.
static OUTFIT_OF: [AtomicU32; MAX_SLOTS as usize] = [const { AtomicU32::new(0) }; MAX_SLOTS as usize];
static FREE_ASKED: [AtomicU32; MAX_SLOTS as usize] = [const { AtomicU32::new(0) }; MAX_SLOTS as usize];
static FREE_YES: [AtomicU32; MAX_SLOTS as usize] = [const { AtomicU32::new(0) }; MAX_SLOTS as usize];
/// El juego de la última chica a la que el club le preguntó A05C…; el de la última chica vista.
static GOOD_OUTFIT: AtomicU32 = AtomicU32::new(0);
static LAST_GIRL_OUTFIT: AtomicU32 = AtomicU32::new(0);
static OUTFIT_AFTER: AtomicUsize = AtomicUsize::new(0);
static FREE_AFTER: AtomicUsize = AtomicUsize::new(0);
static OUTFIT_FAKE: AtomicBool = AtomicBool::new(false);
static OUTFIT_FAKES: AtomicU32 = AtomicU32::new(0);
/// Las marcas de una clave de ropa propia (armada pieza por pieza, como la de los protagonistas y la
/// que les da nuestro pedido a los strippers).
const OWN_FLAGS: u32 = 0xff0f_0403;
/// La id de la ropa propia de cada stripper (la segunda palabra de su clave) → (stripper, modelo): la
/// copia que arma el club para el baile privado llega con la misma.
static STRIPPER_KEYS: LazyLock<Mutex<HashMap<u32, (u64, u32)>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
const MAX_STRIPPER_KEYS: usize = 512;
/// El último chico bailarín que eligió Jason (el primer comando del privado que le llega).
static LAST_FOCUS: AtomicU64 = AtomicU64::new(0);
/// Si la copia del privado se viste con la clave del original (`DELIGHTS_CHICO_COPIA_CLAVE=0` lo apaga).
static COPY_OWN_KEY: AtomicBool = AtomicBool::new(true);
/// Si el pedido de un stripper lleva también lo de la persona: la cabeza, los ojos y el pelo, que la
/// copia de lo puesto del juego no pasa (`DELIGHTS_STRIP_PERSONA=0` lo apaga).
static KEEP_PERSON: AtomicBool = AtomicBool::new(true);

/// De quién es la copia del privado que nace con este modelo y otra id de ropa propia (v18). Hasta la v27,
/// el último chico elegido (`LAST_FOCUS`, que solo cambia la primera vez que el club le habla a cada uno)
/// o, si no, el stripper más reciente de ese modelo: con varios chicos del mismo modelo (los 4 del yate,
/// los 2 de c7df1949) salía otro, y con su clave la copia nacía vacía (04:16:43, 22:29:33, 18:43:39).
/// v28: entre los chicos vivos de ese modelo con ropa propia (sin contar copias), el único; si no, el
/// que el club tuvo más recientemente en el privado (`focused_of`); si no, el último elegido; si no, el
/// más reciente. Devuelve también por qué (`original_por=` en la línea `crea`).
fn private_original(model: u32) -> Option<(u64, &'static str)> {
    let map = strippers_briefly()?;
    let base = BASE.load(Ordering::Relaxed);
    let ped_class = read::<u64>(base + LOCAL_PLAYER).filter(|&p| plausible(p)).and_then(|p| read::<u64>(p as usize));
    let own = |p: u64| pool_index(p).is_some_and(|i| OWN_KEY[i].load(Ordering::Relaxed) != 0);
    let alive = |p: u64| ped_class.is_some() && read::<u64>(p as usize) == ped_class && model_of(p) == Some(model);
    let live: Vec<(u64, Instant)> = map
        .iter()
        .filter(|&(&p, s)| s.model == model && s.copy_of == 0 && own(p) && alive(p))
        .map(|(&p, s)| (p, s.since))
        .collect();
    let focus = LAST_FOCUS.load(Ordering::Relaxed);
    if live.is_empty() {
        // Como hasta la v27 (por ejemplo, si todavía no hay jugador para mirar quién vive).
        if map.get(&focus).is_some_and(|s| s.model == model) && own(focus) {
            return Some((focus, "ultimo_elegido"));
        }
        return map
            .iter()
            .filter(|&(&p, s)| s.model == model && own(p))
            .max_by_key(|(_, s)| s.since)
            .map(|(&p, _)| (p, "mas_reciente_sin_mirar"));
    }
    if live.len() == 1 {
        return Some((live[0].0, "unico"));
    }
    let peds: Vec<u64> = live.iter().map(|l| l.0).collect();
    if let Some(p) = focused_of(&peds) {
        return Some((p, "en_el_privado"));
    }
    if peds.contains(&focus) {
        return Some((focus, "ultimo_elegido"));
    }
    live.iter().max_by_key(|l| l.1).map(|l| (l.0, "mas_reciente"))
}

/// v28: la tabla de strippers, esperando como mucho 5 ms si la tiene otro hilo. Hasta la v27 se probaba
/// una sola vez: de las dos copias del privado que nacieron a la par a las 04:16:43, una no se reconoció.
fn strippers_briefly() -> Option<std::sync::MutexGuard<'static, HashMap<u64, Stripper>>> {
    let until = Instant::now() + Duration::from_millis(5);
    loop {
        match STRIPPERS.try_lock() {
            Ok(m) => return Some(m),
            Err(std::sync::TryLockError::Poisoned(p)) => return Some(p.into_inner()),
            Err(std::sync::TryLockError::WouldBlock) if Instant::now() < until => std::thread::yield_now(),
            Err(std::sync::TryLockError::WouldBlock) => return None,
        }
    }
}
/// Por lugar en la lista: la última clave de ropa propia con que se vistió a alguien (aspecto | id << 32)
/// y el juego de ropa que el script le pidió a un chico bailarín (se le contesta ese).
static OWN_KEY: [AtomicU64; MAX_SLOTS as usize] = [const { AtomicU64::new(0) }; MAX_SLOTS as usize];
/// v23: la clave con la que nació cada lugar (aspecto | modelo << 32) y sus marcas.
static BIRTH_KEY: [AtomicU64; MAX_SLOTS as usize] = [const { AtomicU64::new(0) }; MAX_SLOTS as usize];
static BIRTH_FLAGS: [AtomicU32; MAX_SLOTS as usize] = [const { AtomicU32::new(0) }; MAX_SLOTS as usize];
static WANTED_SET: [AtomicU32; MAX_SLOTS as usize] = [const { AtomicU32::new(0) }; MAX_SLOTS as usize];
/// Si a un chico bailarín se le deja su ropa cuando el script le pide un juego de ropa de chica.
static KEEP_OWN_LOOK: AtomicBool = AtomicBool::new(false);
/// Los juegos de ropa que traían las chicas al aparecer (vestidas) y los que el script les pidió (entre
/// ellos los de en tetas del baile privado): a un chico se le contesta uno de los primeros que no esté
/// entre los segundos, y siempre el mismo.
static DRESSED_SETS: LazyLock<Mutex<Vec<u32>>> = LazyLock::new(|| Mutex::new(Vec::new()));
static REQUESTED_SETS: LazyLock<Mutex<HashSet<u32>>> = LazyLock::new(|| Mutex::new(HashSet::new()));
/// C876053467457493 (manejador 0x3e855a0) llama en 0x3e855d7 a 0x3eb2130 `(&u32, &número)`: apariencia
/// (+0x9c) → +0x154 ≠ 0 → [+0x158] → [0] + 0x3e0 → si (+8 & 0xf) ≠ 3, el u32.
const OUTFIT_CALL: usize = 0x03e8_55d7;
const OUTFIT_FN: usize = 0x03eb_2130;
/// A05C61368D6F8DCA (manejador 0x4bf5580) llama en 0x4bf55c4 a 0x21467b0 `(personaje) -> bool`.
const FREE_CALL: usize = 0x04bf_55c4;
const FREE_FN: usize = 0x0214_67b0;
const VALUES: usize = 512;
/// Juego de ropa | (1 << 32 si es de un chico) | (1 << 40, para que no sea 0), y cuántas veces se vio.
static VALUE_KEY: [AtomicU64; VALUES] = [const { AtomicU64::new(0) }; VALUES];
static VALUE_N: [AtomicU32; VALUES] = [const { AtomicU32::new(0) }; VALUES];

/// Lo que recuerda la vuelta por la lista entre una tabla y la siguiente.
#[derive(Default)]
struct NativeState {
    slot_of: HashMap<u64, usize>,
    /// Por casilla: el personaje, si es un chico y su modelo.
    info: Vec<(u64, bool, u32)>,
    sites: HashMap<u64, (u32, u32)>,
    hits: Vec<u32>,
    /// Si ya se buscó la ficha de la bailarina (`DELIGHTS_STRIP_MODELO`) y cuántos cambios se anotaron.
    index_tried: bool,
    swaps_said: u32,
    /// Lo que sumaba la tabla de juegos de ropa la última vez que se anotó.
    outfit_said: u64,
}

/// El .pdata del exe cargado (RVA y cantidad de entradas), si las cabeceras son las de un PE32+.
fn pdata_of(base: usize) -> Option<(usize, usize)> {
    let nt = read::<u32>(base + 0x3c)? as usize;
    if read::<u32>(base + nt)? != 0x4550 || read::<u16>(base + nt + 0x18)? != 0x20b {
        return None;
    }
    let at = read::<u32>(base + nt + 0x18 + 0x88)? as usize;
    let size = read::<u32>(base + nt + 0x18 + 0x8c)? as usize;
    let image = image_size(base)?;
    (at != 0 && size >= 12 && at + size <= image).then_some((at, size / 12))
}

/// Lo que apila y reserva la función del exe que contiene `rva`, según su información de desenrollado;
/// `None` si no está o usa un registro de marco.
fn frame_of(base: usize, rva: u32) -> Option<usize> {
    let pdata = PDATA.load(Ordering::Relaxed);
    let image = IMAGE_SIZE.load(Ordering::Relaxed);
    let (at, n) = ((pdata >> 32) as usize, (pdata & 0xffff_ffff) as usize);
    if n == 0 {
        return None;
    }
    // SAFETY: entradas del .pdata del exe cargado, revisado en `pdata_of`.
    let entry = |i: usize| unsafe {
        let p = (base + at + i * 12) as *const u32;
        (p.read_unaligned(), p.add(1).read_unaligned(), p.add(2).read_unaligned())
    };
    let (mut lo, mut hi) = (0usize, n);
    while lo < hi {
        let mid = (lo + hi) / 2;
        if entry(mid).0 <= rva {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    let (begin, end, mut info) = entry(lo.checked_sub(1)?);
    if !(begin <= rva && rva < end) {
        return None;
    }
    let mut total = 0usize;
    for _ in 0..8 {
        if info as usize + 4 + 2 * 256 + 12 > image {
            return None;
        }
        let p = (base + info as usize) as *const u8;
        // SAFETY: la información de desenrollado está dentro de la imagen (revisado recién).
        let (flags, count) = unsafe { (p.read() >> 3, usize::from(p.add(2).read())) };
        // SAFETY: como arriba: hasta 255 códigos de 2 bytes después de la cabecera de 4.
        let code = |i: usize| unsafe { (p.add(4 + 2 * i).read(), p.add(5 + 2 * i).read()) };
        let mut i = 0;
        while i < count {
            let (op, opinfo) = (code(i).1 & 15, code(i).1 >> 4);
            match op {
                0 => {
                    total += 8;
                    i += 1;
                }
                1 if opinfo == 0 => {
                    let (a, b) = code(i + 1);
                    total += usize::from(u16::from_le_bytes([a, b])) * 8;
                    i += 2;
                }
                1 => {
                    let ((a, b), (c, d)) = (code(i + 1), code(i + 2));
                    total += u32::from_le_bytes([a, b, c, d]) as usize;
                    i += 3;
                }
                2 => {
                    total += usize::from(opinfo) * 8 + 8;
                    i += 1;
                }
                4 | 6 | 8 => i += 2,
                5 | 7 | 9 => i += 3,
                10 => {
                    total += if opinfo != 0 { 48 } else { 40 };
                    i += 1;
                }
                _ => return None,
            }
        }
        if flags & 4 == 0 {
            return Some(total);
        }
        // SAFETY: la entrada encadenada va después de los códigos (cantidad redondeada a par).
        info = unsafe { (p.add(4 + 2 * (count + (count & 1))) as *const u32).add(2).read_unaligned() };
    }
    None
}

/// Toma la vuelta de 0x4372d0 mientras haya bailarinas que mirar.
unsafe extern "C" fn handle_entered(regs: *mut Regs) {
    let after = HANDLE_AFTER.load(Ordering::Relaxed);
    if after == 0 || (WATCH_COUNT.load(Ordering::Relaxed) == 0 && BIRTH_COUNT.load(Ordering::Relaxed) == 0) {
        return;
    }
    // SAFETY: los registros que guardó `enganche`.
    let regs = unsafe { &mut *regs };
    let real = regs.ret;
    let kept = HANDLE_CALLS.try_with(|c| c.try_borrow_mut().map(|mut c| c.push((real, regs.rcx))).is_ok()).unwrap_or(false);
    if kept {
        regs.ret = after as u64;
    }
}

/// Devuelve la vuelta real y, si lo que se pidió es una bailarina, cuenta el ayudante y el comando.
unsafe extern "C" fn handle_returned(rax: u64, slot: *mut u64) {
    let (real, handle_at) = HANDLE_CALLS.with(|c| c.borrow_mut().pop()).unwrap_or((0, 0));
    // SAFETY: el lugar de la vuelta que da el stub de `enganche`.
    unsafe { slot.write(real) };
    let watched = watch_slot(rax);
    let born = birth_slot(rax);
    let dancer = watched.map(|w| w.1).or(born);
    let _ = LAST_DANCER.try_with(|c| c.set(dancer.map_or(0, |chico| rax | u64::from(chico) << 63)));
    let Some(chico) = dancer else { return };
    if let Some((n, _)) = watched {
        PED_HITS[n].fetch_add(1, Ordering::Relaxed);
    }
    let base = BASE.load(Ordering::Relaxed);
    let site = caller_of(base, real as usize, slot as usize).map_or(0, |s| (s - base) as u64);
    let key = ((real as usize).wrapping_sub(base) as u64) << 32 | (site & 0x7fff_ffff);
    if watched.is_some() {
        count_site(key, chico);
    }
    if born.is_some() {
        count_site(key | BIRTH_BIT, chico);
    }
    follow_native(base, slot as usize, real as usize, rax, key, chico, handle_at);
}

/// Un comando del script tomado a la vuelta: su vuelta real, dónde deja la respuesta y a quién tocaba.
struct NativeCall {
    real: u64,
    answer_at: u64,
    ped: u64,
    key: u64,
    chico: bool,
}

/// La vuelta armada para los comandos cuya respuesta se anota (`DELIGHTS_DIAG_VALORES=1`).
static NATIVE_AFTER: AtomicUsize = AtomicUsize::new(0);
/// `DELIGHTS_DIAG_VALORES=2` (para las pruebas): todas las bailarinas en foco, no solo las del privado.
static FOCUS_ALL: AtomicBool = AtomicBool::new(false);
/// Bailarinas en foco: las del baile privado (el club les pregunta EDFEB46DCCEAAF4D o 7736AFC7CCE82124).
static FOCUS: [AtomicBool; MAX_SLOTS as usize] = [const { AtomicBool::new(false) }; MAX_SLOTS as usize];
/// Los lugares de esos dos comandos (sin el ayudante).
const FOCUS_SITES: [u64; 2] = [0x04bc_b2e8, 0x0214_4f54];
/// v28: cada vez que una bailarina recibe uno de esos comandos (personaje, ms de `STRIP_EPOCH`). El
/// club se los manda seguido a la que está con Jason y, de vez en cuando, uno a todas juntas. Hasta la v27
/// solo contaba la primera vez de cada una (`FOCUS`), y en el privado de un chico que ya la había
/// recibido la copia se armaba con otro del mismo modelo y nacía vacía.
static FOCUS_LOG: Mutex<VecDeque<(u64, u64)>> = Mutex::new(VecDeque::new());
const FOCUS_LOG_LEN: usize = 2048;
/// Para contar como «está con Jason»: al menos `FOCUS_MIN` comandos en `FOCUS_SPAN_MS`.
const FOCUS_MIN: usize = 3;
const FOCUS_SPAN_MS: u64 = 1500;

/// v28: anota un comando del privado a esta bailarina.
fn note_focus(ped: u64) {
    let ms = u64::try_from(STRIP_EPOCH.elapsed().as_millis()).unwrap_or(u64::MAX);
    if let Ok(mut log) = FOCUS_LOG.lock() {
        // Los dos comandos en la misma vuelta cuentan como uno.
        if log.back().is_some_and(|&(p, t)| p == ped && ms.saturating_sub(t) < 50) {
            return;
        }
        if log.len() >= FOCUS_LOG_LEN {
            log.pop_front();
        }
        log.push_back((ped, ms));
    }
}

/// v28: de estos chicos, el que el club tuvo más recientemente en el privado (`FOCUS_MIN` comandos en
/// `FOCUS_SPAN_MS`; los de una tanda a todas son uno por cabeza y no alcanzan).
fn focused_of(peds: &[u64]) -> Option<u64> {
    let log = FOCUS_LOG.lock().ok()?;
    let mut best: Option<(u64, u64)> = None;
    for &ped in peds {
        let times: Vec<u64> = log.iter().filter(|e| e.0 == ped).map(|e| e.1).collect();
        // El más nuevo con `FOCUS_MIN - 1` más en el rato de antes.
        let at = (0..times.len()).rev().find(|&k| {
            let t = times[k];
            times[..k].iter().rev().take_while(|&&u| t.saturating_sub(u) <= FOCUS_SPAN_MS).count() + 1 >= FOCUS_MIN
        });
        if let Some(t) = at.map(|k| times[k]) {
            if best.is_none_or(|b| t > b.1) {
                best = Some((ped, t));
            }
        }
    }
    best.map(|b| b.0)
}
/// Por (personaje, comando): la última respuesta, cuántas van y cuántos cambios se anotaron.
static ANSWERS: LazyLock<Mutex<HashMap<(u64, u64), (u64, u32, u32)>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
/// Las primeras respuestas de cada comando que se anotan todas; después, solo los cambios.
const ANSWERS_ALL: u32 = 25;
/// Cuántos cambios se anotan por personaje y comando.
const ANSWER_CHANGES: u32 = 40;

/// La función del exe (comienzo y fin, RVA) que contiene `rva`, según el .pdata.
fn function_at(base: usize, rva: u32) -> Option<(u32, u32)> {
    let pdata = PDATA.load(Ordering::Relaxed);
    let (at, n) = ((pdata >> 32) as usize, (pdata & 0xffff_ffff) as usize);
    if n == 0 {
        return None;
    }
    // SAFETY: entradas del .pdata del exe cargado, revisado en `pdata_of`.
    let entry = |i: usize| unsafe {
        let p = (base + at + i * 12) as *const u32;
        (p.read_unaligned(), p.add(1).read_unaligned())
    };
    let (mut lo, mut hi) = (0usize, n);
    while lo < hi {
        let mid = (lo + hi) / 2;
        if entry(mid).0 <= rva {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    let (begin, end) = entry(lo.checked_sub(1)?);
    (begin <= rva && rva < end).then_some((begin, end))
}

/// Si la función que empieza en `begin` es el manejador de un comando (`cmp dword ptr [rcx+10h],0`).
fn is_command(begin: usize) -> bool {
    // SAFETY: el comienzo de una función del código del exe cargado.
    let b = unsafe { std::slice::from_raw_parts(begin as *const u8, 24) };
    b.windows(4).any(|w| w == [0x83, 0x79, 0x10, 0x00])
}

/// Si el comando que pidió a la bailarina `ped` es de su baile privado, sube por la pila hasta el
/// manejador y le toma la vuelta para anotar lo que contesta. No toca nada si algo no cierra.
fn follow_native(base: usize, slot: usize, real: usize, ped: u64, key: u64, chico: bool, handle_at: u64) {
    let Some(i) = pool_index(ped) else { return };
    let site = key & 0x7fff_ffff;
    if FOCUS_SITES.contains(&site) {
        note_focus(ped);
    }
    if FOCUS_SITES.contains(&site) && !FOCUS[i].swap(true, Ordering::Relaxed) {
        if chico {
            LAST_FOCUS.store(ped, Ordering::Relaxed);
        }
        let n = watch_slot(ped).map_or_else(|| "?".to_string(), |w| w.0.to_string());
        queue(format!("foco n={n} ped={ped:#x} {} desde comando={site:x}", if chico { "CHICO" } else { "original" }));
    }
    let after = NATIVE_AFTER.load(Ordering::Relaxed);
    if after == 0 || !(FOCUS[i].load(Ordering::Relaxed) || FOCUS_ALL.load(Ordering::Relaxed)) || real < base {
        return;
    }
    let (low, high): (usize, usize);
    // SAFETY: lee los límites de la pila de este hilo del TEB (gs:[0x10] y gs:[0x8]); no escribe nada.
    unsafe {
        std::arch::asm!("mov {0}, gs:[0x10]", "mov {1}, gs:[0x8]", out(reg) low, out(reg) high,
            options(nostack, readonly, preserves_flags));
    }
    let in_stack = |p: usize| p >= low && p + 8 <= high;
    let code = |w: usize| w > base + TEXT.start && w < base + TEXT.end && after_call(w);
    let Some(helper) = u32::try_from(real - base).ok().and_then(|r| frame_of(base, r)) else { return };
    let mut at = slot + 8 + helper;
    if !in_stack(at - 8) || !in_stack(at) {
        return;
    }
    // El ayudante empieza con push rsi: justo arriba de su vuelta queda el rsi de quien lo llamó, que
    // en los manejadores es el contexto del comando {argumentos, respuesta, cantidad}.
    // SAFETY: una palabra de la pila de este hilo, dentro de sus límites.
    let ctx = unsafe { ((at - 8) as *const u64).read() };
    if !plausible(ctx) || !plausible(handle_at) {
        return;
    }
    let (Some(args), Some(answer_at), Some(handle)) = (
        read::<u64>(ctx as usize).filter(|&p| plausible(p)),
        read::<u64>(ctx as usize + 8).filter(|&p| plausible(p)),
        read::<u64>(handle_at as usize),
    ) else {
        return;
    };
    if !(0..4).any(|k| read::<u64>(args as usize + 16 * k) == Some(handle)) {
        return;
    }
    for _ in 0..3 {
        // SAFETY: dentro de la pila de este hilo (revisado antes de cada paso).
        let w = unsafe { (at as *const usize).read() };
        if !code(w) {
            return;
        }
        let rva = (w - base) as u32;
        let (Some((begin, _)), Some(frame)) = (function_at(base, rva), frame_of(base, rva)) else { return };
        let next = at + 8 + frame;
        if !in_stack(next) {
            return;
        }
        if is_command(base + begin as usize) {
            // SAFETY: la vuelta del manejador, en la pila de este hilo.
            let r = unsafe { (next as *const usize).read() };
            if r == after || !code(r) {
                return;
            }
            let call = NativeCall { real: r as u64, answer_at, ped, key, chico };
            let pushed = NATIVE_CALLS.try_with(|c| c.try_borrow_mut().map(|mut c| c.push(call)).is_ok()).unwrap_or(false);
            if pushed {
                // SAFETY: la vuelta del manejador pasa por la nuestra, que devuelve la real.
                unsafe { (next as *mut usize).write(after) };
            }
            return;
        }
        at = next;
    }
}

/// Cuando vuelve un manejador tomado: se devuelve su vuelta real y se anota lo que contestó.
unsafe extern "C" fn native_returned(_rax: u64, slot: *mut u64) {
    let Some(call) = NATIVE_CALLS.with(|c| c.borrow_mut().pop()) else {
        std::process::abort();
    };
    // SAFETY: el lugar de la vuelta real que da el stub de `enganche`.
    unsafe { slot.write(call.real) };
    if let Some(value) = read::<u64>(call.answer_at as usize) {
        note_answer(&call, value);
    }
}

/// Anota lo que contestó un comando a una bailarina en foco: las primeras veces todas, después los cambios.
fn note_answer(call: &NativeCall, value: u64) {
    let Ok(mut answers) = ANSWERS.lock() else { return };
    let e = answers.entry((call.ped, call.key)).or_insert((value, 0, 0));
    e.1 += 1;
    let (before, times) = (e.0, e.1);
    let say = if times <= ANSWERS_ALL {
        true
    } else if before != value && e.2 < ANSWER_CHANGES {
        e.2 += 1;
        true
    } else {
        false
    };
    e.0 = value;
    drop(answers);
    if say {
        let n = watch_slot(call.ped).map_or_else(|| "?".to_string(), |w| w.0.to_string());
        let change = if times > ANSWERS_ALL { format!(" antes={before:#x}") } else { String::new() };
        queue(format!(
            "respuesta n={n} {} comando={:x} ayuda={:x} vez={times} valor={value:#x}{change}",
            if call.chico { "CHICO" } else { "original" },
            call.key & 0x7fff_ffff,
            call.key >> 32
        ));
    }
}

/// El lugar de un personaje en la lista de personajes (sin pedir memoria ni bloquear).
fn pool_index(ped: u64) -> Option<usize> {
    let (first, size) = (POOL_FIRST.load(Ordering::Relaxed), POOL_SIZE.load(Ordering::Relaxed));
    if size == 0 || ped < first || ped - first >= size * MAX_SLOTS || (ped - first) % size != 0 {
        return None;
    }
    Some(((ped - first) / size) as usize)
}

/// Si un personaje es una bailarina recién nacida: `Some(es un chico)`.
fn birth_slot(ped: u64) -> Option<bool> {
    if BIRTH_COUNT.load(Ordering::Relaxed) == 0 {
        return None;
    }
    match BIRTH_KIND[pool_index(ped)?].load(Ordering::Relaxed) {
        1 => Some(false),
        2 => Some(true),
        _ => None,
    }
}

/// Anota una bailarina recién creada (desde la creación, en el hilo que crea personajes).
fn birth_note(ped: u64, chico: bool) {
    let Some(i) = pool_index(ped) else { return };
    OUTFIT_OF[i].store(0, Ordering::Relaxed);
    WANTED_SET[i].store(0, Ordering::Relaxed);
    FOCUS[i].store(false, Ordering::Relaxed);
    if let Ok(mut answers) = ANSWERS.lock() {
        answers.retain(|k, _| k.0 != ped);
    }
    FREE_ASKED[i].store(0, Ordering::Relaxed);
    FREE_YES[i].store(0, Ordering::Relaxed);
    BIRTH_ROUND[i].store(ROUND_NOW.load(Ordering::Relaxed), Ordering::Relaxed);
    if BIRTH_KIND[i].swap(if chico { 2 } else { 1 }, Ordering::AcqRel) == 0 {
        BIRTH_COUNT.fetch_add(1, Ordering::AcqRel);
    }
}

/// La copia del baile privado: la de un chico se queda con el juego de ropa que se le contestaba al
/// original (como la de una chica, que trae el de ella), y las dos quedan en foco para anotar lo que el
/// juego le contesta al club sobre ellas.
fn clone_noted(ped: u64, original: Option<u64>) {
    let Some(i) = pool_index(ped) else { return };
    let inherited = original.and_then(pool_index).map_or(0, |o| WANTED_SET[o].load(Ordering::Relaxed));
    if inherited != 0 {
        WANTED_SET[i].store(inherited, Ordering::Relaxed);
    }
    FOCUS[i].store(true, Ordering::Relaxed);
    queue(format!(
        "foco ped={ped:#x} copia {} juego={inherited:08x}",
        original.map_or_else(|| "de una chica".to_string(), |o| format!("del chico {o:#x}"))
    ));
}

/// Lo mismo que contesta C876053467457493, leído de la memoria (0 si no tiene).
fn outfit_mem(base: usize, ped: u64) -> Option<u32> {
    let app = appearance(base, ped)? as usize;
    if read::<u32>(app + 0x154)? == 0 {
        return Some(0);
    }
    let sets = read::<u64>(app + 0x158).filter(|&p| plausible(p))? as usize;
    let first = read::<u64>(sets).filter(|&p| plausible(p))? as usize + 0x3e0;
    if read::<u8>(first + 8)? & 0xf == 3 {
        return Some(0);
    }
    read::<u32>(first)
}

/// Suma uno al juego de ropa `value` visto en una chica o en un chico.
fn count_value(value: u32, chico: bool) {
    let key = u64::from(value) | u64::from(chico) << 32 | 1 << 40;
    let mut i = (key.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 40) as usize % VALUES;
    for _ in 0..32 {
        let k = VALUE_KEY[i].load(Ordering::Relaxed);
        let mine = k == key
            || (k == 0 && VALUE_KEY[i].compare_exchange(0, key, Ordering::AcqRel, Ordering::Relaxed).map_or_else(|now| now == key, |_| true));
        if mine {
            VALUE_N[i].fetch_add(1, Ordering::Relaxed);
            return;
        }
        i = (i + 1) % VALUES;
    }
}

/// Antes de que C876053467457493 lea el juego de ropa: se toma la vuelta y dónde deja el resultado.
unsafe extern "C" fn outfit_entered(regs: *mut Regs) {
    let _ = LAST_DANCER.try_with(|c| c.set(0));
    let after = OUTFIT_AFTER.load(Ordering::Relaxed);
    if after == 0 || (WATCH_COUNT.load(Ordering::Relaxed) == 0 && BIRTH_COUNT.load(Ordering::Relaxed) == 0) {
        return;
    }
    // SAFETY: los registros que guardó `enganche`.
    let regs = unsafe { &mut *regs };
    let (real, out) = (regs.ret, regs.rcx);
    let kept = OUTFIT_CALLS.try_with(|c| c.try_borrow_mut().map(|mut c| c.push((real, out))).is_ok()).unwrap_or(false);
    if kept {
        regs.ret = after as u64;
    }
}

/// El juego de ropa que se le contesta al script: se anota y, a un chico, se le cambia por el de una chica.
unsafe extern "C" fn outfit_returned(_rax: u64, slot: *mut u64) {
    let (real, out) = OUTFIT_CALLS.with(|c| c.borrow_mut().pop()).unwrap_or((0, 0));
    // SAFETY: el lugar de la vuelta que da el stub de `enganche`.
    unsafe { slot.write(real) };
    let who = LAST_DANCER.try_with(Cell::get).unwrap_or(0);
    if who == 0 || !plausible(out) {
        return;
    }
    let (ped, chico) = (who & !(1 << 63), who >> 63 == 1);
    let Some(i) = pool_index(ped) else { return };
    // SAFETY: el u32 del marco del manejador donde 0x3eb2130 deja el resultado (rcx al llamarla).
    let value = unsafe { (out as *const u32).read() };
    OUTFIT_OF[i].store(value, Ordering::Relaxed);
    count_value(value, chico);
    if !chico {
        if value != 0 {
            LAST_GIRL_OUTFIT.store(value, Ordering::Relaxed);
        }
    } else if OUTFIT_FAKE.load(Ordering::Relaxed) {
        let mut good = WANTED_SET[i].load(Ordering::Relaxed);
        if good == 0 {
            good = dressed_set();
            if good != 0 {
                // Desde ahora es su juego, como el de cada chica.
                WANTED_SET[i].store(good, Ordering::Relaxed);
                PINNED_BOYS.fetch_add(1, Ordering::Relaxed);
            } else {
                good = match GOOD_OUTFIT.load(Ordering::Relaxed) {
                    0 => LAST_GIRL_OUTFIT.load(Ordering::Relaxed),
                    g => g,
                };
            }
        }
        if good != 0 && good != value {
            // SAFETY: el mismo u32; el manejador lo copia después al resultado del script.
            unsafe { (out as *mut u32).write(good) };
            OUTFIT_FAKES.fetch_add(1, Ordering::Relaxed);
        }
    }
}

static PINNED_BOYS: AtomicU32 = AtomicU32::new(0);

/// El vestido de bailarina (con pezoneras; su pareja en tetas es 28e66356): lo traen los 6 modelos de
/// bailarina y la función del club que reconoce a la bailarina (0xf7d2 del script 074c5c69, por modelo
/// y juego de ropa) lo acepta con todos. Se contesta si no hay otro.
const DANCER_DRESSED_SET: u32 = 0x3b35_07f3;

/// Los juegos de bailarina vestida que el club sabe desvestir (tienen pareja en tetas en la función
/// 0x12e6c del script 074c5c69), que reconoce con el modelo 77958696 (0xf7d2) y que están en su
/// guardarropa: 30. Con otro, el club no pasa al paso de tocar.
const PAIRED_DANCER_SETS: [u32; 30] = [
    0x06b2_256b, 0x06b4_6747, 0x0c1b_59be, 0x0d2d_e6d7, 0x28cf_380b, 0x3215_3a13, 0x3372_a376, 0x3b35_07f3,
    0x3bad_d1c0, 0x3ca1_e1c0, 0x3ddf_4b03, 0x5a35_df70, 0x5c9b_30a9, 0x5d43_cbd1, 0x62c3_a7d6, 0x68a2_62f7,
    0x74f4_43cb, 0x82db_09fb, 0x93c8_3b19, 0x96c4_bb7a, 0xa72c_a010, 0xadb4_f7d2, 0xb0a1_8397, 0xb6e5_53a4,
    0xc19c_ffb2, 0xc7eb_9f9e, 0xcddc_1879, 0xd306_0a9a, 0xd4b5_52c2, 0xdce6_9c72,
];

/// v16: el chico que reemplaza a una bailarina contesta siempre el juego de ropa que el club había
/// pedido para ella (con `DELIGHTS_STRIP_JUEGO=1`). En la v15 todas las bailarinas eran chicos, no había
/// ninguna chica de quien copiarlo y el club no ofrecía el baile privado.
fn pin_girl_set(ped: u64, girl_set: u32) {
    if !OUTFIT_FAKE.load(Ordering::Relaxed) {
        return;
    }
    let Some(i) = pool_index(ped) else { return };
    // v17: solo uno que el club sepa desvestir (si no, el vestido de bailarina).
    let set = if PAIRED_DANCER_SETS.contains(&girl_set) { girl_set } else { DANCER_DRESSED_SET };
    if REQUESTED_SETS.lock().is_ok_and(|r| r.contains(&set)) {
        return;
    }
    WANTED_SET[i].store(set, Ordering::Relaxed);
    PINNED_BOYS.fetch_add(1, Ordering::Relaxed);
}

/// Un juego de ropa vestido para un chico: el de la última chica a la que el club le preguntó A05C…, el
/// de la última chica vista o el de alguna que apareció, siempre que el script no se lo haya pedido a una
/// chica (los pedidos incluyen los de en tetas). Si no hay ninguno, el vestido de bailarina.
fn dressed_set() -> u32 {
    let (Ok(dressed), Ok(requested)) = (DRESSED_SETS.lock(), REQUESTED_SETS.lock()) else { return 0 };
    let fits = |s: u32| s != 0 && dressed.contains(&s) && !requested.contains(&s) && PAIRED_DANCER_SETS.contains(&s);
    [GOOD_OUTFIT.load(Ordering::Relaxed), LAST_GIRL_OUTFIT.load(Ordering::Relaxed)]
        .into_iter()
        .find(|&s| fits(s))
        .or_else(|| dressed.iter().rev().copied().find(|&s| fits(s)))
        .unwrap_or(DANCER_DRESSED_SET)
}

/// Antes de que A05C61368D6F8DCA pregunte por un personaje: se toma la vuelta.
unsafe extern "C" fn free_entered(regs: *mut Regs) {
    let after = FREE_AFTER.load(Ordering::Relaxed);
    if after == 0 || (WATCH_COUNT.load(Ordering::Relaxed) == 0 && BIRTH_COUNT.load(Ordering::Relaxed) == 0) {
        return;
    }
    // SAFETY: los registros que guardó `enganche`.
    let regs = unsafe { &mut *regs };
    let (real, ped) = (regs.ret, regs.rcx);
    let kept = FREE_CALLS.try_with(|c| c.try_borrow_mut().map(|mut c| c.push((real, ped))).is_ok()).unwrap_or(false);
    if kept {
        regs.ret = after as u64;
    }
}

/// Lo que contestó A05C61368D6F8DCA: se cuenta por bailarina; de una chica, su juego de ropa pasa a ser el bueno.
unsafe extern "C" fn free_returned(rax: u64, slot: *mut u64) {
    let (real, ped) = FREE_CALLS.with(|c| c.borrow_mut().pop()).unwrap_or((0, 0));
    // SAFETY: el lugar de la vuelta que da el stub de `enganche`.
    unsafe { slot.write(real) };
    let Some(i) = pool_index(ped) else { return };
    let Some(chico) = watch_slot(ped).map(|w| w.1).or(birth_slot(ped)) else { return };
    FREE_ASKED[i].fetch_add(1, Ordering::Relaxed);
    if rax & 0xff != 0 {
        FREE_YES[i].fetch_add(1, Ordering::Relaxed);
    }
    if !chico {
        let v = OUTFIT_OF[i].load(Ordering::Relaxed);
        if v != 0 {
            GOOD_OUTFIT.store(v, Ordering::Relaxed);
        }
    }
}

/// v17, tocar: al límite de propinas el club pide la ropa en tetas con 0D705C30D6E46F42 (manejador
/// 0x3e8f640 → 0x3e986c0), que arma la clave en 0x3e98747 con `0x27946f0(&clave, hash de 64 bits del
/// modelo del personaje, tipo)`. Con el modelo de un chico ese tipo no existe (0xdddf80 no lo encuentra)
/// y la clave sale inválida ({0, 0, ff030025}): el club nunca ve el cambio (función 0x60ae6 del script:
/// la pareja del juego puesto tiene que ser el tipo de la clave) y no habilita tocar. Si pasa con el
/// modelo de un chico de la lista, se rearma con el de la bailarina; al vestirlo, `own_dress` le deja
/// su ropa. `DELIGHTS_CHICO_TOCAR=0` lo apaga.
const TOPLESS_KEY_CALL: usize = 0x03e9_8747;
const KEY_FN: usize = 0x0279_46f0;
type KeyFn = unsafe extern "C" fn(u64, u64, u32) -> u64;
static KEY_AFTER: AtomicUsize = AtomicUsize::new(0);
/// Los hash de 64 bits (+0x60 de la ficha) de los modelos de los chicos y de cada bailarina
/// (`ORIGINAL_DANCERS`; 0 = sin buscar, `u64::MAX` = no está).
static BOY_HASHES: Mutex<Vec<u64>> = Mutex::new(Vec::new());
static DANCER_HASHES: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static KEY_FIXES: AtomicU32 = AtomicU32::new(0);

/// El hash de 64 bits del modelo de una ficha (lo que lee el armado de la clave).
fn hash64_of_index(base: usize, index: u32) -> Option<u64> {
    model_of_index(base, index)?;
    let store = read::<u64>(base + MODEL_STORE).filter(|&p| plausible(p))?;
    let step = read::<u32>(base + MODEL_STEP)?;
    let model = read::<u64>(store as usize + index as usize * step as usize).filter(|&p| plausible(p))?;
    read::<u64>(model as usize + MODEL_ANSWER_AT).filter(|&h| h != 0)
}

fn boy_hashes(base: usize) -> Vec<u64> {
    let Ok(mut known) = BOY_HASHES.lock() else { return Vec::new() };
    if known.is_empty() {
        if let Some(s) = SPAWN_SWAP.get() {
            for t in &s.to {
                if let Some(h) = target_index(t).and_then(|i| hash64_of_index(base, i)) {
                    if !known.contains(&h) {
                        known.push(h);
                    }
                }
            }
        }
    }
    known.clone()
}

/// El hash de la bailarina `n` de `ORIGINAL_DANCERS`, buscado una sola vez (la segunda recorre el almacén,
/// así que solo se busca si la primera no sirvió).
fn dancer_hash(base: usize, n: usize) -> Option<u64> {
    let cached = DANCER_HASHES[n].load(Ordering::Relaxed);
    if cached != 0 {
        return (cached != u64::MAX).then_some(cached);
    }
    let model = ORIGINAL_DANCERS[n];
    let index = if model == DANCER_MODEL {
        dancer_model_index(base)
    } else {
        MODEL_INDICES.lock().ok().and_then(|m| m.get(&model).copied()).or_else(|| (0..0x2_0000).find(|&i| model_of_index(base, i) == Some(model)))
    };
    let found = index.and_then(|i| hash64_of_index(base, i));
    DANCER_HASHES[n].store(found.unwrap_or(u64::MAX), Ordering::Relaxed);
    found
}

fn key_valid(key: u64) -> bool {
    read::<[u32; 3]>(key as usize).is_some_and(|[kind, model, flags]| kind != 0 && model != 0 && flags & 0xf == 4)
}

/// Antes de armar la clave de un pedido de ropa del script: se toma la vuelta.
unsafe extern "C" fn key_entered(regs: *mut Regs) {
    let after = KEY_AFTER.load(Ordering::Relaxed);
    if after == 0 {
        return;
    }
    // SAFETY: los registros que guardó `enganche`.
    let regs = unsafe { &mut *regs };
    let (real, key, h64, kind) = (regs.ret, regs.rcx, regs.rdx, regs.r8 as u32);
    if kind == 0 || !plausible(key) {
        return;
    }
    let kept = KEY_CALLS.try_with(|c| c.try_borrow_mut().map(|mut c| c.push((real, key, h64, kind))).is_ok()).unwrap_or(false);
    if kept {
        regs.ret = after as u64;
    }
}

/// Armada la clave: si salió inválida con el modelo de un chico, se rearma con el de la bailarina.
unsafe extern "C" fn key_returned(_rax: u64, slot: *mut u64) {
    let (real, key, h64, kind) = KEY_CALLS.with(|c| c.borrow_mut().pop()).unwrap_or((0, 0, 0, 0));
    // SAFETY: el lugar de la vuelta que da el stub de `enganche`.
    unsafe { slot.write(real) };
    let _ = std::panic::catch_unwind(|| fix_topless_key(key, h64, kind));
}

fn fix_topless_key(key: u64, h64: u64, kind: u32) {
    let base = BASE.load(Ordering::Relaxed);
    if base == 0 || key == 0 || key_valid(key) || !boy_hashes(base).contains(&h64) {
        return;
    }
    for dancer in (0..ORIGINAL_DANCERS.len()).filter_map(|n| dancer_hash(base, n)) {
        // SAFETY: la misma función del juego con la misma clave (del marco de quien la llamó, que sigue
        // vivo) y el hash de un modelo del almacén.
        unsafe { std::mem::transmute::<usize, KeyFn>(base + KEY_FN)(key, dancer, kind) };
        if key_valid(key) {
            if KEY_FIXES.fetch_add(1, Ordering::Relaxed) < 50 {
                queue(format!("tocar: el club pidió el juego {kind:08x} para un chico; se arma con el guardarropa de la bailarina ({dancer:016x})"));
            }
            return;
        }
    }
    queue(format!("tocar: el juego {kind:08x} pedido para un chico tampoco está en las bailarinas"));
}

// ─── Nombres de varón para las bailarinas (v19) ─────────────────────────────────────────────────────
//
// El club nombra a cada bailarina con un texto de la tabla de `0x1334f` de su script (155: Cleo, Roxy…).
// Todos los textos del juego se buscan por su hash en `0x37580d0` `(ctx, hash, u8, 0)` (DOES_TEXT_LABEL_EXIST
// → `0x1cd5270` → `0x375d280` → acá; y `0xc3f3e0` → `0xc3f5d0` → acá): al entrar, el hash del nombre
// de una bailarina se cambia por el de un nombre de varón que el juego ya trae (33 en castellano o de
// Argentina, repartidos de a turnos). `DELIGHTS_STRIP_NOMBRES=0` lo apaga.

const TEXT_FIND: usize = 0x0375_80d0;
const TEXT_FIND_STARTS: [u8; 6] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55];
/// (nombre de la bailarina, nombre de varón), ordenada por el primero.
static DANCER_NAMES: [(u32, u32); 155] = [
    (0x009c1c0a, 0x9f7c7d61),
    (0x012b0bf7, 0x0a5ac98c),
    (0x02289a89, 0xbb7d6ed1),
    (0x0292c2e6, 0x4d5d0cfe),
    (0x03f0500a, 0x264d37cc),
    (0x040a3692, 0xbfe4288d),
    (0x089b1dba, 0x446586a2),
    (0x092e2ff6, 0x3e4c8e4d),
    (0x09e9f324, 0x446586a2),
    (0x0a186a62, 0xa9c37d59),
    (0x0b1a0fdc, 0x3e4c8e4d),
    (0x0cff4bc9, 0xf137a400),
    (0x1080da01, 0x0a5ac98c),
    (0x10f1393c, 0x285e836a),
    (0x11285a3a, 0x86efbe7a),
    (0x15108802, 0x798d2108),
    (0x19d90d81, 0x786835af),
    (0x1cd2e418, 0x4d5d0cfe),
    (0x1eafa160, 0x48d0ce14),
    (0x22eec10b, 0xf3c2bade),
    (0x2581915e, 0x733fa242),
    (0x268c89f2, 0xbfe4288d),
    (0x26fa347b, 0xb456a1cb),
    (0x285717ee, 0x09f22e6b),
    (0x299b052a, 0x786835af),
    (0x2a285262, 0x446586a2),
    (0x2b7e1b5b, 0x1540aa85),
    (0x2d6bfd0f, 0x786835af),
    (0x2f4f0231, 0x786835af),
    (0x326e59f2, 0x285e836a),
    (0x33b6f582, 0x1012e45f),
    (0x340b2f30, 0x1012e45f),
    (0x3cc5a19e, 0x733fa242),
    (0x401c8bd3, 0x0a5ac98c),
    (0x43c0d3e2, 0xa9c37d59),
    (0x44384a21, 0xef239221),
    (0x44acd949, 0xbb7d6ed1),
    (0x44cfc58e, 0x0a5ac98c),
    (0x45b1c484, 0x09f22e6b),
    (0x483e23b6, 0x86efbe7a),
    (0x48ab39d6, 0x50d010fc),
    (0x49b78222, 0xbfe4288d),
    (0x4b647008, 0x681f5682),
    (0x4ba82ea8, 0xbfe4288d),
    (0x4c4694b0, 0x2638d09a),
    (0x4ed88b1d, 0xf137a400),
    (0x5098d509, 0xbc27cbaa),
    (0x51909d7e, 0x48d0ce14),
    (0x547d9d3d, 0xf3c2bade),
    (0x55a7e82b, 0x681f5682),
    (0x564bd960, 0x446586a2),
    (0x5af14a60, 0xa9c37d59),
    (0x607292a7, 0xfc97e083),
    (0x60821205, 0xf137a400),
    (0x619525bf, 0xf3c2bade),
    (0x61dba101, 0xbc27cbaa),
    (0x647d22cc, 0x1540aa85),
    (0x64c8c003, 0x4365f90b),
    (0x66459d6e, 0x264d37cc),
    (0x6e7dc853, 0x798d2108),
    (0x74f8fbc7, 0x681f5682),
    (0x78eccccd, 0x9f7c7d61),
    (0x7a1c1f4a, 0x2d0b553a),
    (0x7c759070, 0x9f7c7d61),
    (0x7da52ed9, 0x2638d09a),
    (0x7eaf686a, 0x6377c157),
    (0x84ebb51e, 0xf68342db),
    (0x85748606, 0xef239221),
    (0x867a33a0, 0xb456a1cb),
    (0x86ceab06, 0xb456a1cb),
    (0x87a97cf6, 0x160d48a1),
    (0x88d11f3d, 0x160d48a1),
    (0x88fae4d0, 0x2638d09a),
    (0x8a6f305e, 0x264d37cc),
    (0x8a749220, 0x2d0b553a),
    (0x8af029d9, 0x0750da0e),
    (0x8bd0a0f9, 0x09f22e6b),
    (0x8bf02f40, 0x446586a2),
    (0x8e77351a, 0xbc27cbaa),
    (0x8f476a93, 0x1540aa85),
    (0x8f5a3774, 0xa9c37d59),
    (0x8f99cde3, 0xfc97e083),
    (0x90cffe34, 0xbfe4288d),
    (0x936419c2, 0x4365f90b),
    (0x952537a0, 0x48d0ce14),
    (0x9647248e, 0x2d0b553a),
    (0x99a444aa, 0xb456a1cb),
    (0x9d04df7c, 0x0750da0e),
    (0x9d50ce34, 0x09f22e6b),
    (0x9e346efb, 0x1012e45f),
    (0xa2d9de2f, 0x6377c157),
    (0xa346403a, 0x4d5d0cfe),
    (0xa5515002, 0x1012e45f),
    (0xa7cee85b, 0xfc97e083),
    (0xaa3cfeef, 0x2638d09a),
    (0xacf93ad7, 0x6377c157),
    (0xae596e03, 0x1540aa85),
    (0xaf57566d, 0xef239221),
    (0xafd0bc7b, 0x86efbe7a),
    (0xb12db510, 0x0750da0e),
    (0xb2aa215c, 0xef239221),
    (0xb4644d06, 0x0750da0e),
    (0xb490982b, 0xfc97e083),
    (0xb4beb4bf, 0x3e4c8e4d),
    (0xb766d1cf, 0xb456a1cb),
    (0xb7aea400, 0x9f7c7d61),
    (0xbabaa799, 0x2638d09a),
    (0xbbdaafdd, 0xf3c2bade),
    (0xbd592e74, 0xbb7d6ed1),
    (0xbdb7b04d, 0x6377c157),
    (0xbf9b5090, 0xf68342db),
    (0xc10611ce, 0x0a5ac98c),
    (0xc3a8e025, 0xbb7d6ed1),
    (0xc4154bd0, 0x50d010fc),
    (0xc478ece7, 0x3e4c8e4d),
    (0xc89bfd0a, 0xf137a400),
    (0xc963fd17, 0x6377c157),
    (0xcb11f469, 0x264d37cc),
    (0xcd4f39fc, 0xf68342db),
    (0xce481907, 0x733fa242),
    (0xd0f37557, 0x50d010fc),
    (0xd1532cad, 0x48d0ce14),
    (0xd1f882e5, 0xf137a400),
    (0xd378c01b, 0x0750da0e),
    (0xd5548112, 0x264d37cc),
    (0xd5566a9e, 0x86efbe7a),
    (0xd5fb0833, 0x798d2108),
    (0xd66e367e, 0x733fa242),
    (0xd716bb14, 0x1540aa85),
    (0xd732fa9d, 0x1012e45f),
    (0xd78a64de, 0x9f7c7d61),
    (0xda472a9a, 0x2d0b553a),
    (0xe0af0210, 0xf3c2bade),
    (0xe107b077, 0x4365f90b),
    (0xe4720c6a, 0x4365f90b),
    (0xe5522ecb, 0x50d010fc),
    (0xe560a2fa, 0x4d5d0cfe),
    (0xe9c8c364, 0x160d48a1),
    (0xeabbd2cc, 0x160d48a1),
    (0xeb4617b2, 0xa9c37d59),
    (0xec891ae7, 0x4d5d0cfe),
    (0xedd16140, 0x48d0ce14),
    (0xedeab994, 0xbc27cbaa),
    (0xf05b0f4b, 0x285e836a),
    (0xf19905e1, 0x160d48a1),
    (0xf3019777, 0x285e836a),
    (0xf4012060, 0x2d0b553a),
    (0xf66580ce, 0xbb7d6ed1),
    (0xf80662ba, 0x798d2108),
    (0xf811786a, 0x681f5682),
    (0xf9499538, 0x86efbe7a),
    (0xfb996080, 0xf68342db),
    (0xfcbd75a3, 0x733fa242),
    (0xfd90c14c, 0x50d010fc),
    (0xffe499f2, 0x4365f90b),
];
static NAMES_SWAPPED: AtomicU32 = AtomicU32::new(0);

unsafe extern "C" fn text_find_entered(regs: *mut Regs) {
    // SAFETY: los registros que guardó `enganche`.
    let regs = unsafe { &mut *regs };
    let hash = regs.rdx as u32;
    if let Ok(i) = DANCER_NAMES.binary_search_by_key(&hash, |e| e.0) {
        let name = DANCER_NAMES[i].1;
        regs.rdx = (regs.rdx & !0xffff_ffff) | u64::from(name);
        if NAMES_SWAPPED.fetch_add(1, Ordering::Relaxed) < 3 {
            queue(format!("nombre: se pidió el de una bailarina ({hash:08x}) y va uno de varón ({name:08x})"));
        }
    }
}

fn install_name_hook(base: usize) {
    if std::env::var("DELIGHTS_STRIP_NOMBRES").is_ok_and(|v| v.trim() == "0") {
        return;
    }
    // SAFETY: el exe cargado, antes de que corra; `hook_entry` compara los bytes y si no son, no toca nada.
    match unsafe { enganche::hook_entry(base + TEXT_FIND, &TEXT_FIND_STARTS, text_find_entered) } {
        Ok(()) => tracing::info!("personajes: las bailarinas tienen nombres de varón (DELIGHTS_STRIP_NOMBRES)"),
        Err(e) => tracing::warn!(error = %e, "personajes: no se pudo enganchar la búsqueda de textos; quedan los nombres de ellas"),
    }
}

/// Engancha el armado de la clave del pedido de ropa del script (`DELIGHTS_CHICO_TOCAR`, con la ropa propia).
fn install_topless_key_hook(base: usize) {
    if std::env::var("DELIGHTS_CHICO_TOCAR").is_ok_and(|v| v.trim() == "0") {
        return;
    }
    // SAFETY: el exe cargado; la llamada cae en su código.
    let site = unsafe { std::slice::from_raw_parts((base + TOPLESS_KEY_CALL) as *const u8, 5) };
    if !enganche::is_call_to(site, base + TOPLESS_KEY_CALL, base + KEY_FN) {
        tracing::warn!("personajes: el pedido de ropa del script no está donde se espera; sin tocar para los chicos");
        return;
    }
    let Ok(stub) = enganche::after_stub(key_returned) else {
        tracing::warn!("personajes: no se armó la vuelta del pedido de ropa del script");
        return;
    };
    KEY_AFTER.store(stub, Ordering::Release);
    // SAFETY: la promesa de quien llama; la llamada se comprobó recién.
    match unsafe { enganche::redirect_call(base + TOPLESS_KEY_CALL, base + KEY_FN, key_entered) } {
        Ok(()) => tracing::info!("personajes: la ropa en tetas que el club les pide a los chicos se arma con la de la bailarina (tocar)"),
        Err(e) => {
            KEY_AFTER.store(0, Ordering::Release);
            tracing::warn!(error = %e, "personajes: no se pudo enganchar el pedido de ropa del script");
        }
    }
}

/// Engancha el juego de ropa (C876…) y A05C… (con `DELIGHTS_DIAG_NATIVOS`); `DELIGHTS_STRIP_JUEGO=1` además cambia.
fn install_outfit_hooks(base: usize) {
    // SAFETY: el exe cargado; las dos llamadas caen en su código.
    let (a, b) = unsafe {
        (std::slice::from_raw_parts((base + OUTFIT_CALL) as *const u8, 5), std::slice::from_raw_parts((base + FREE_CALL) as *const u8, 5))
    };
    if !enganche::is_call_to(a, base + OUTFIT_CALL, base + OUTFIT_FN) || !enganche::is_call_to(b, base + FREE_CALL, base + FREE_FN) {
        tracing::warn!("personajes: el juego de ropa no está donde se espera; no se mira");
        return;
    }
    let (Ok(s1), Ok(s2)) = (enganche::after_stub(outfit_returned), enganche::after_stub(free_returned)) else {
        tracing::warn!("personajes: no se armaron las vueltas del juego de ropa");
        return;
    };
    OUTFIT_AFTER.store(s1, Ordering::Release);
    FREE_AFTER.store(s2, Ordering::Release);
    // SAFETY: la promesa de quien llama; las dos llamadas se comprobaron recién.
    let done = unsafe {
        enganche::redirect_call(base + OUTFIT_CALL, base + OUTFIT_FN, outfit_entered)
            .and_then(|()| enganche::redirect_call(base + FREE_CALL, base + FREE_FN, free_entered))
    };
    match done {
        Ok(()) => {
            tracing::info!("personajes: se anota el juego de ropa que el script ve en las bailarinas");
            if std::env::var("DELIGHTS_STRIP_JUEGO").is_ok_and(|v| v.trim() == "1") {
                OUTFIT_FAKE.store(true, Ordering::Release);
                tracing::info!("personajes: a los chicos se les contesta el juego de ropa de una chica (DELIGHTS_STRIP_JUEGO)");
                if !std::env::var("DELIGHTS_CHICO_ROPA_PROPIA").is_ok_and(|v| v.trim() == "0") {
                    KEEP_OWN_LOOK.store(true, Ordering::Release);
                    tracing::info!("personajes: si el script le pide a un chico un juego de ropa de chica, se le deja la suya");
                    install_topless_key_hook(base);
                }
            }
        }
        Err(e) => {
            OUTFIT_AFTER.store(0, Ordering::Release);
            FREE_AFTER.store(0, Ordering::Release);
            tracing::warn!(error = %e, "personajes: no se pudo enganchar el juego de ropa");
        }
    }
}

/// La tabla de juegos de ropa vistos, si cambió desde la última vez.
fn outfit_summary(st: &mut NativeState) -> Option<String> {
    if OUTFIT_AFTER.load(Ordering::Relaxed) == 0 {
        return None;
    }
    let (mut girls, mut boys): (Vec<(u32, u32)>, Vec<(u32, u32)>) = (Vec::new(), Vec::new());
    let mut sum = 0u64;
    for i in 0..VALUES {
        let k = VALUE_KEY[i].load(Ordering::Relaxed);
        if k == 0 {
            continue;
        }
        let n = VALUE_N[i].load(Ordering::Relaxed);
        sum = sum.wrapping_add(u64::from(n));
        if k >> 32 & 1 == 1 {
            boys.push((k as u32, n));
        } else {
            girls.push((k as u32, n));
        }
    }
    let fakes = OUTFIT_FAKES.load(Ordering::Relaxed);
    sum = sum.wrapping_add(u64::from(fakes) << 32);
    if sum == st.outfit_said {
        return None;
    }
    st.outfit_said = sum;
    let fmt = |v: &mut Vec<(u32, u32)>| {
        v.sort_unstable_by_key(|r| std::cmp::Reverse(r.1));
        v.iter().take(24).map(|(x, n)| format!("{x:08x}x{n}")).collect::<Vec<_>>().join(" ")
    };
    Some(format!(
        "juegos de ropa que vio el script: originales [{}] chicos [{}] bueno={:08x} ultima_chica={:08x} chicos_con_juego_fijo={} pedidos_a_chicas=[{}] cambiados={fakes}{}",
        fmt(&mut girls),
        fmt(&mut boys),
        GOOD_OUTFIT.load(Ordering::Relaxed),
        LAST_GIRL_OUTFIT.load(Ordering::Relaxed),
        PINNED_BOYS.load(Ordering::Relaxed),
        REQUESTED_SETS.lock().map(|s| s.iter().map(|x| format!("{x:08x}")).collect::<Vec<_>>().join(" ")).unwrap_or_default(),
        if OUTFIT_FAKE.load(Ordering::Relaxed) { " (a los chicos se les contesta el de una chica)" } else { "" }
    ))
}

/// La casilla de `WATCH` de un personaje y si es un chico (sin pedir memoria ni bloquear).
fn watch_slot(ped: u64) -> Option<(usize, bool)> {
    let (first, size) = (POOL_FIRST.load(Ordering::Relaxed), POOL_SIZE.load(Ordering::Relaxed));
    if size == 0 || ped < first || ped - first >= size * MAX_SLOTS || (ped - first) % size != 0 {
        return None;
    }
    let n = WATCH_BY_POOL[((ped - first) / size) as usize].load(Ordering::Relaxed);
    let n = usize::from(n.checked_sub(1)?);
    let v = WATCH.get(n)?.load(Ordering::Relaxed);
    (v & !(1 << 63) == ped).then_some((n, v >> 63 == 1))
}

/// La vuelta al comando que llamó al ayudante: está justo arriba del marco del ayudante.
fn caller_of(base: usize, ret: usize, slot: usize) -> Option<usize> {
    let frame = frame_of(base, u32::try_from(ret.checked_sub(base)?).ok()?)?;
    let (low, high): (usize, usize);
    // SAFETY: lee los límites de la pila de este hilo del TEB (gs:[0x10] y gs:[0x8]); no escribe nada.
    unsafe {
        std::arch::asm!("mov {0}, gs:[0x10]", "mov {1}, gs:[0x8]", out(reg) low, out(reg) high,
            options(nostack, readonly, preserves_flags));
    }
    let at = slot + 8 + frame;
    if slot < low || at + 8 > high {
        return None;
    }
    // SAFETY: una palabra de la pila de este hilo entre la vuelta y su base: está en uso.
    let w = unsafe { (at as *const usize).read() };
    (w > base + TEXT.start && w < base + TEXT.end && after_call(w)).then_some(w)
}

/// Si justo antes de `w` (código del exe) hay un `call`: rel32, [rip+disp32], registro, [reg] o [reg+disp].
fn after_call(w: usize) -> bool {
    // SAFETY: `w` cae en el código del exe, a más de 6 bytes de su comienzo.
    let b = unsafe { std::slice::from_raw_parts((w - 6) as *const u8, 6) };
    b[1] == 0xE8
        || (b[0] == 0xFF && (b[1] == 0x15 || b[1] & 0xF8 == 0x90))
        || (b[4] == 0xFF && (b[5] & 0xF8 == 0xD0 || b[5] & 0xF8 == 0x10))
        || (b[3] == 0xFF && b[4] & 0xF8 == 0x50)
}

/// Suma uno al lugar `key` (tabla abierta, sin pedir memoria).
fn count_site(key: u64, chico: bool) {
    let mut i = (key.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 40) as usize % SITES;
    for _ in 0..32 {
        let k = SITE_KEY[i].load(Ordering::Relaxed);
        let mine = k == key
            || (k == 0 && SITE_KEY[i].compare_exchange(0, key, Ordering::AcqRel, Ordering::Relaxed).map_or_else(|now| now == key, |_| true));
        if mine {
            let n = if chico { &SITE_CHICO[i] } else { &SITE_ORIGINAL[i] };
            n.fetch_add(1, Ordering::Relaxed);
            return;
        }
        i = (i + 1) % SITES;
    }
    SITE_LOST.fetch_add(1, Ordering::Relaxed);
}

/// `DELIGHTS_STRIP_MODELO=1`: el comando 6def2c9a2589560c (manejador 0x3c0a460 → 0xc51630) le dice al script
/// de qué modelo es una cosa: su ficha (+0x20) → +0x5c, el número de esa ficha en el almacén de modelos →
/// esa ficha → +0x60. Es lo único que el club pregunta distinto al apuntarle a una bailarina (prueba
/// apuntar, 2026-12-07), así que a los chicos se les contesta con la ficha de la bailarina 77958696:
/// 0xc51630 pide la cosa en 0xc5164f (a 0xc51680) y busca la ficha en 0xc51665 (a 0x4e929d0); si la cosa
/// es un chico de `WATCH`, en esa búsqueda va el número de la ficha de ella.
const MODEL_ASK_HELPER_CALL: usize = 0x00c5_164f;
const MODEL_ASK_HELPER: usize = 0x00c5_1680;
const MODEL_ASK_LOOKUP_CALL: usize = 0x00c5_1665;
const MODEL_LOOKUP: usize = 0x04e9_29d0;
const MODEL_SELF_AT: usize = 0x5c;
const MODEL_ANSWER_AT: usize = 0x60;
const DANCER_MODEL: u32 = 0x7795_8696;
/// El número de su ficha en las sesiones del 2026-12-07 (se revisa antes de usarlo).
const DANCER_MODEL_INDEX: u32 = 0x133e;
static MODEL_SWAP_ON: AtomicBool = AtomicBool::new(false);
static MODEL_SWAP_AFTER: AtomicUsize = AtomicUsize::new(0);
static MODEL_SWAP_INDEX: AtomicU32 = AtomicU32::new(0);
static MODEL_SWAPS: AtomicU32 = AtomicU32::new(0);

/// Antes de que 0xc51630 pida la cosa: toma la vuelta, para ver qué cosa es.
unsafe extern "C" fn model_ask_entered(regs: *mut Regs) {
    let _ = MODEL_SWAP_NEXT.try_with(|c| c.set(false));
    let after = MODEL_SWAP_AFTER.load(Ordering::Relaxed);
    if after == 0
        || (WATCH_COUNT.load(Ordering::Relaxed) == 0 && BIRTH_COUNT.load(Ordering::Relaxed) == 0)
        || MODEL_SWAP_INDEX.load(Ordering::Relaxed) == 0
    {
        return;
    }
    // SAFETY: los registros que guardó `enganche`.
    let regs = unsafe { &mut *regs };
    let real = regs.ret;
    let kept = MODEL_ASK_CALLS.try_with(|c| c.try_borrow_mut().map(|mut c| c.push(real)).is_ok()).unwrap_or(false);
    if kept {
        regs.ret = after as u64;
    }
}

/// La cosa que pidió 0xc51630: si es un chico bailarín, la búsqueda que sigue va con la ficha de ella.
unsafe extern "C" fn model_ask_returned(rax: u64, slot: *mut u64) {
    let real = MODEL_ASK_CALLS.with(|c| c.borrow_mut().pop()).unwrap_or(0);
    // SAFETY: el lugar de la vuelta que da el stub de `enganche`.
    unsafe { slot.write(real) };
    if watch_slot(rax).is_some_and(|(_, chico)| chico) || birth_slot(rax) == Some(true) {
        let _ = MODEL_SWAP_NEXT.try_with(|c| c.set(true));
    }
}

/// Antes de buscar la ficha en 0xc51665: si la cosa era un chico, se busca la de ella.
unsafe extern "C" fn model_lookup_entered(regs: *mut Regs) {
    if !MODEL_SWAP_NEXT.try_with(|c| c.replace(false)).unwrap_or(false) {
        return;
    }
    let index = MODEL_SWAP_INDEX.load(Ordering::Relaxed);
    if index != 0 {
        // SAFETY: los registros que guardó `enganche`; ecx es el número de ficha que se busca.
        unsafe { (*regs).rcx = u64::from(index) };
        MODEL_SWAPS.fetch_add(1, Ordering::Relaxed);
    }
}

/// Lo que el comando 6def2c9a2589560c le contesta al script sobre un personaje: el número de ficha que
/// está en su +0x5c y el +0x60 de esa ficha.
fn model_answer(base: usize, ped: u64) -> Option<(u32, u64)> {
    let mi = read::<u64>(ped as usize + 0x20).filter(|&p| plausible(p))? as usize;
    let index = read::<u32>(mi + MODEL_SELF_AT)? & MODEL_INDEX_MASK;
    if index == MODEL_INDEX_MASK {
        return None;
    }
    let valid = read::<u64>(base + MODEL_VALID).filter(|&p| plausible(p))? as usize;
    if read::<u8>(valid + (index >> 3) as usize)? >> (index & 7) & 1 == 0 {
        return None;
    }
    let store = read::<u64>(base + MODEL_STORE).filter(|&p| plausible(p))? as usize;
    let step = read::<u32>(base + MODEL_STEP)? as usize;
    let other = read::<u64>(store + index as usize * step).filter(|&p| plausible(p))? as usize;
    Some((index, read::<u64>(other + MODEL_ANSWER_AT)?))
}

/// El número de la ficha de la bailarina 77958696 en el almacén de modelos.
fn dancer_model_index(base: usize) -> Option<u32> {
    if model_of_index(base, DANCER_MODEL_INDEX) == Some(DANCER_MODEL) {
        return Some(DANCER_MODEL_INDEX);
    }
    (0..0x2_0000).find(|&i| model_of_index(base, i) == Some(DANCER_MODEL))
}

/// Cada vuelta (2 s): rehace la lista de bailarinas a mirar (la usan el diagnóstico y el cambio de modelo);
/// con el diagnóstico, cada 5 vueltas escribe lo nuevo (líneas `toque`) y cada 30 la tabla (`nativo`).
fn natives_round(base: usize, first: u64, size: u64, vtable: u64, round: u64, st: &mut NativeState) {
    let diag = HANDLE_AFTER.load(Ordering::Relaxed) != 0;
    let swap = MODEL_SWAP_ON.load(Ordering::Relaxed);
    if !diag && !swap {
        return;
    }
    if swap && !st.index_tried {
        st.index_tried = true;
        match dancer_model_index(base) {
            Some(i) => {
                MODEL_SWAP_INDEX.store(i, Ordering::Relaxed);
                queue(format!("modelo: a los chicos se les contesta la ficha {i:#x} (la de la bailarina {DANCER_MODEL:08x})"));
            }
            None => queue(format!("modelo: no se encontró la ficha de la bailarina {DANCER_MODEL:08x}; sin cambio")),
        }
    }
    POOL_FIRST.store(first, Ordering::Relaxed);
    POOL_SIZE.store(size, Ordering::Relaxed);
    let now_round = round as u32;
    ROUND_NOW.store(now_round, Ordering::Relaxed);
    if BIRTH_COUNT.load(Ordering::Relaxed) != 0 {
        for i in 0..MAX_SLOTS as usize {
            if BIRTH_KIND[i].load(Ordering::Relaxed) != 0
                && now_round.wrapping_sub(BIRTH_ROUND[i].load(Ordering::Relaxed)) > 5
                && BIRTH_KIND[i].swap(0, Ordering::AcqRel) != 0
            {
                BIRTH_COUNT.fetch_sub(1, Ordering::AcqRel);
            }
        }
    }
    st.hits.resize(WATCH.len(), 0);
    let mut used: HashSet<usize> = st.slot_of.values().copied().collect();
    let mut alive: Vec<(usize, usize)> = Vec::new();
    let (mut originals, mut chicos) = (0u32, 0u32);
    for i in 0..MAX_SLOTS {
        let ped = first + i * size;
        let Some(vt) = read::<u64>(ped as usize) else { break };
        if vt != vtable || !matches!(type_of(base, ped), Some((_, DANCER_TYPE_KEY))) {
            continue;
        }
        let model = model_of(ped).unwrap_or(0);
        let chico = !ORIGINAL_DANCERS.contains(&model);
        if chico {
            chicos += 1;
        } else {
            originals += 1;
        }
        let slot = match st.slot_of.get(&ped) {
            Some(&s) if st.info[s].2 == model => s,
            _ => {
                // Una casilla nueva o, si ya no quedan, una que dejó libre alguien que se fue.
                let s = if st.info.len() < WATCH.len() {
                    st.info.push((ped, chico, model));
                    st.info.len() - 1
                } else if let Some(s) = (0..st.info.len()).find(|s| !used.contains(s)) {
                    st.info[s] = (ped, chico, model);
                    st.hits[s] = PED_HITS[s].load(Ordering::Relaxed);
                    s
                } else {
                    continue;
                };
                used.insert(s);
                st.slot_of.insert(ped, s);
                let answer = model_answer(base, ped).map_or_else(|| "?".to_string(), |(i, v)| format!("{i:#x}:{v:#x}"));
                let outfit = outfit_mem(base, ped);
                if let Some(v) = outfit.filter(|&v| v != 0 && !chico) {
                    if LAST_GIRL_OUTFIT.load(Ordering::Relaxed) == 0 {
                        LAST_GIRL_OUTFIT.store(v, Ordering::Relaxed);
                    }
                    if let Ok(mut dressed) = DRESSED_SETS.lock() {
                        if !dressed.contains(&v) && dressed.len() < 64 {
                            dressed.push(v);
                        }
                    }
                }
                queue(format!(
                    "bailarina n={s} ped={ped:#x} modelo={model:08x} {} ficha_y_respuesta={answer} juego={}",
                    if chico { "CHICO" } else { "original" },
                    outfit.map_or_else(|| "?".to_string(), |v| format!("{v:08x}"))
                ));
                s
            }
        };
        alive.push((i as usize, slot));
    }
    let live: HashSet<usize> = alive.iter().map(|a| a.1).collect();
    st.slot_of.retain(|_, s| live.contains(s));
    WATCH_COUNT.store(0, Ordering::Release);
    for w in &WATCH_BY_POOL {
        w.store(0, Ordering::Relaxed);
    }
    for (s, w) in WATCH.iter().enumerate() {
        let v = st.info.get(s).filter(|_| live.contains(&s)).map_or(0, |&(ped, chico, _)| ped | u64::from(chico) << 63);
        w.store(v, Ordering::Relaxed);
    }
    for &(i, s) in &alive {
        WATCH_BY_POOL[i].store(s as u8 + 1, Ordering::Relaxed);
    }
    WATCH_COUNT.store(alive.len(), Ordering::Release);
    if swap && round % 30 == 0 {
        let n = MODEL_SWAPS.load(Ordering::Relaxed);
        if n != st.swaps_said {
            queue(format!("modelo: {} preguntas del script por un chico contestadas como la bailarina (en total {n})", n - st.swaps_said));
            st.swaps_said = n;
        }
    }
    if !diag || round % 5 != 0 {
        return;
    }
    let mut fresh: Vec<(u64, u32, u32)> = Vec::new();
    let mut total: Vec<(u64, u32, u32)> = Vec::new();
    for i in 0..SITES {
        let key = SITE_KEY[i].load(Ordering::Relaxed);
        if key == 0 {
            continue;
        }
        let now = (SITE_ORIGINAL[i].load(Ordering::Relaxed), SITE_CHICO[i].load(Ordering::Relaxed));
        let before = st.sites.insert(key, now).unwrap_or((0, 0));
        if now != before {
            fresh.push((key, now.0 - before.0, now.1 - before.1));
        }
        total.push((key, now.0, now.1));
    }
    let mut peds: Vec<String> = Vec::new();
    for (s, &(ped, chico, model)) in st.info.iter().enumerate() {
        let now = PED_HITS[s].load(Ordering::Relaxed);
        if now != st.hits[s] {
            let extra = pool_index(ped).map_or_else(String::new, |i| {
                format!(
                    " juego={:08x} libre={}/{}",
                    OUTFIT_OF[i].load(Ordering::Relaxed),
                    FREE_YES[i].load(Ordering::Relaxed),
                    FREE_ASKED[i].load(Ordering::Relaxed)
                )
            });
            peds.push(format!(
                "n={s} {} ped={ped:#x} modelo={model:08x} +{}{extra}",
                if chico { "CHICO" } else { "original" },
                now - st.hits[s]
            ));
            st.hits[s] = now;
        }
    }
    if !fresh.is_empty() {
        fresh.sort_unstable_by_key(|r| std::cmp::Reverse(u64::from(r.1) + u64::from(r.2)));
        queue(format!("toques en 10 s (a la vista {originals} originales y {chicos} chicos): {}", peds.join(" | ")));
        for (key, o, c) in fresh.iter().take(80) {
            let born = if key & BIRTH_BIT != 0 { " al_nacer" } else { "" };
            queue(format!("toque ayuda={:x} comando={:x}{born} originales=+{o} chicos=+{c}", key >> 32, key & 0x7fff_ffff));
        }
    }
    if let Some(line) = outfit_summary(st) {
        queue(line);
    }
    if round % 30 != 0 {
        return;
    }
    total.sort_unstable_by_key(|r| std::cmp::Reverse(u64::from(r.1) + u64::from(r.2)));
    queue(format!(
        "nativos: a la vista {originals} originales y {chicos} chicos; {} lugares, {} perdidos",
        total.len(),
        SITE_LOST.load(Ordering::Relaxed)
    ));
    for (key, o, c) in total.iter().take(300) {
        let born = if key & BIRTH_BIT != 0 { " al_nacer" } else { "" };
        queue(format!("nativo ayuda={:x} comando={:x}{born} originales={o} chicos={c}", key >> 32, key & 0x7fff_ffff));
    }
}

/// Pasa al registro lo que anotó `scene_add_entered`, en orden, con el personaje y su modelo.
fn scene_drain(base: usize) {
    scenes_drain(base);
    let mut shown = SCENE_SHOWN.load(Ordering::Relaxed);
    while let Some(e) = SCENE_BUF.get(shown) {
        let first = e[0].load(Ordering::Acquire);
        if first & SCENE_READY == 0 {
            break;
        }
        let id = first as u32;
        let ped = ped_of_id(base, id);
        let ours = ped.is_some_and(|p| ROLE_PEDS.try_lock().is_ok_and(|m| m.contains_key(&p)));
        let stack: Vec<String> = e[4..]
            .iter()
            .map(|w| w.load(Ordering::Relaxed) as usize)
            .filter(|&w| w > base)
            .map(|w| format!("{:x}", w - base))
            .collect();
        let ret = e[3].load(Ordering::Relaxed) as usize;
        queue(format!(
            "pieza23 n={shown} id={id:#x} ped={:#x} modelo={:08x} cambiado={} rcx={:#x} r9={:#x} vuelta={:x} pila=[{}]",
            ped.unwrap_or(0),
            ped.and_then(model_of).unwrap_or(0),
            u8::from(ours),
            e[2].load(Ordering::Relaxed),
            e[1].load(Ordering::Relaxed),
            ret.wrapping_sub(base),
            stack.join(" ")
        ));
        shown += 1;
    }
    SCENE_SHOWN.store(shown, Ordering::Relaxed);
}

/// El personaje de un número (el de su +0x9c): por el dueño de su componente de personaje o, si todavía
/// no lo tiene, buscándolo en la lista.
fn ped_of_id(base: usize, id: u32) -> Option<u64> {
    if id & 0x3e_0000 != 0x6_0000 {
        return None;
    }
    let by_component = || {
        let stride = read::<u32>(base + APPEARANCE_STRIDE)?;
        let index = read::<u64>(base + APPEARANCE_INDEX).filter(|&p| plausible(p))?;
        let slot = (id & 0x1_ffff).wrapping_mul(stride).wrapping_add(CHARACTER_COLUMN);
        let n = read::<u16>(index as usize + slot as usize * 2).filter(|&n| n != 0xffff)?;
        let store = read::<u64>(base + APPEARANCE_STORE).filter(|&p| plausible(p))?;
        let start = read::<u64>(store as usize + CHARACTER_START_AT)?;
        let each = read::<u64>(store as usize + CHARACTER_EACH_AT)?;
        let comp = start.wrapping_add(u64::from(n).wrapping_mul(each));
        read::<u64>(comp as usize + CHARACTER_OWNER_AT).filter(|&p| plausible(p))
    };
    by_component().or_else(|| {
        let player = read::<u64>(base + LOCAL_PLAYER).filter(|&p| plausible(p))?;
        let vt = read::<u64>(player as usize)?;
        let pool = read::<u64>(base + PED_POOL).filter(|&p| plausible(p))?;
        let first = read::<u64>(pool as usize)?;
        let size = u64::from(read::<u32>(pool as usize + 8)?);
        (0..MAX_SLOTS)
            .map(|i| first + i * size)
            .take_while(|&p| read::<u64>(p as usize).is_some())
            .find(|&p| read::<u64>(p as usize) == Some(vt) && read::<u32>(p as usize + APPEARANCE_ID_AT) == Some(id))
    })
}

/// Parte de lo que arma el cambio de tipo en el componente (+0x10, +0x120, +0x128, +0x130, +0x138),
/// para ver en el registro que corrió.
fn role_fields(comp: usize) -> String {
    let q = |off: usize| read::<u64>(comp + off).unwrap_or(0);
    format!("{:x}/{:x}/{:x}/{:x}/{:x}", read::<u32>(comp + 0x10).unwrap_or(0), q(0x120), q(0x128), q(0x130), q(0x138))
}

/// Al volver una creación: si salió de un pedido cambiado, le da el tipo de bailarina y lo anota para
/// revisarlo; si no, olvida lo que hubiera en esa dirección.
fn role_created(ped: u64, model: u32, stripper: bool) {
    let base = BASE.load(Ordering::Acquire);
    let Ok(mut peds) = ROLE_PEDS.lock() else { return };
    if !stripper {
        peds.remove(&ped);
        return;
    }
    if peds.len() >= MAX_ROLE_PEDS {
        if let Some(&old) = peds.keys().next() {
            peds.remove(&old);
        }
    }
    peds.insert(ped, model);
    drop(peds);
    let female = match FEMALE_MODE.load(Ordering::Acquire) {
        1 => true,
        2 => FEMALE_TURN.fetch_add(1, Ordering::Relaxed) % 2 == 0,
        _ => false,
    };
    let mut line = match make_dancer(base, ped, female) {
        Ok(Some(line)) => line,
        Ok(None) => format!("papel ped={ped:#x} modelo={model:08x} ya tiene el tipo de bailarina"),
        Err(why) => format!("papel ped={ped:#x} modelo={model:08x} no se pudo al crearlo: {why}"),
    };
    if head_ik_off(base, ped) {
        line.push_str(" sin_giro_de_cabeza");
    }
    if ROLE_LINES.fetch_add(1, Ordering::Relaxed) < 200 {
        queue(line);
    }
    // La dirección puede ser de otro que ya no está: su cuenta de alturas arranca de nuevo.
    if let Ok(mut said) = HEIGHT_SAID.lock() {
        said.retain(|e| e.0 != ped);
    }
    raise_height(base, ped);
    role_step();
}

/// Una vez por segundo, en el hilo que crea personajes: a los strippers que el juego haya cambiado de
/// tipo, otra vez el de bailarina; los que ya no están se olvidan.
fn role_step() {
    let base = BASE.load(Ordering::Acquire);
    if base == 0 {
        return;
    }
    {
        let Ok(mut last) = ROLE_LAST.try_lock() else { return };
        let now = Instant::now();
        if last.is_some_and(|t| now.duration_since(t) < ROLE_EVERY) {
            return;
        }
        *last = Some(now);
    }
    let list: Vec<u64> = {
        let Ok(mut peds) = ROLE_PEDS.try_lock() else { return };
        peds.retain(|&ped, &mut model| model_of(ped) == Some(model));
        peds.keys().copied().collect()
    };
    for ped in list {
        head_ik_off(base, ped);
        raise_height(base, ped);
        if let Ok(Some(line)) = make_dancer(base, ped, false) {
            if ROLE_LINES.fetch_add(1, Ordering::Relaxed) < 200 {
                queue(format!("{line} (otra vez)"));
            }
        }
    }
}

/// Anota un pedido cambiado, para reconocer al personaje cuando se cree.
fn note_pending(pos: [f32; 3], model: u32, look: u32, pick: u32, girl_set: u32) {
    if !tracking() {
        return;
    }
    if let Ok(mut pending) = PENDING.lock() {
        let now = Instant::now();
        pending.retain(|e| now.duration_since(e.0) < Duration::from_secs(180));
        if pending.len() >= 96 {
            pending.remove(0);
        }
        pending.push((now, pos, model, look, pick, girl_set));
    }
}

/// Si lo que se crea salió de un pedido cambiado: el más cercano con el mismo modelo y aspecto, a qué
/// distancia y el juego de ropa que el club había pedido para la chica.
fn take_pending(model: u32, look: u32, pos: [f32; 3]) -> Option<(u32, f32, u32)> {
    if !tracking() {
        return None;
    }
    let mut pending = PENDING.lock().ok()?;
    let far = |e: &(Instant, [f32; 3], u32, u32, u32, u32)| {
        let d = [e.1[0] - pos[0], e.1[1] - pos[1], e.1[2] - pos[2]];
        let d = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        if d.is_nan() { f32::MAX } else { d }
    };
    let (i, d) = pending
        .iter()
        .enumerate()
        .filter(|(_, e)| e.2 == model && e.3 == look)
        .map(|(i, e)| (i, far(e)))
        .min_by(|a, b| a.1.total_cmp(&b.1))?;
    let e = pending.remove(i);
    Some((e.4, d, e.5))
}

/// Cuando vuelve una creación: si salió de un pedido cambiado es un stripper; si no, se olvida lo
/// que hubiera en esa dirección. La copia de un stripper (`copy`) es un stripper para todo menos el
/// pedido de ropa, que ya trae puesta. Después, una vuelta (este es el hilo que crea personajes).
fn note_created(ped: u64, model: u32, pick: Option<u32>, look: u32, copy_of: Option<u64>, girl_copy: bool, girl_set: u32) {
    if ped == 0 {
        return;
    }
    let copy = copy_of.is_some();
    let stripper = pick.is_some() || copy;
    if pick.is_some() && look != 0 {
        note_born(model, look);
    }
    if (HANDLE_AFTER.load(Ordering::Relaxed) != 0 || MODEL_SWAP_ON.load(Ordering::Relaxed))
        && (stripper || ORIGINAL_DANCERS.contains(&model))
    {
        birth_note(ped, stripper);
        if pick.is_some() {
            pin_girl_set(ped, girl_set);
        }
        if copy || girl_copy {
            clone_noted(ped, copy_of);
        }
    }
    let now = Instant::now();
    if VOLCAR.load(Ordering::Relaxed) {
        let kind = if pick.is_some() {
            Some("stripper")
        } else if DANCERS.contains(&model) {
            Some("bailarina")
        } else {
            None
        };
        if let Some(kind) = kind {
            dump_model_info(ped, model);
            if let Ok(mut later) = DUMP_LATER.lock() {
                if later.len() < 64 {
                    later.push((ped, model, kind, now));
                }
            }
        }
    }
    if ROLE_ON.load(Ordering::Relaxed) {
        role_created(ped, model, stripper);
    }
    if !STRIP_ON.load(Ordering::Relaxed) {
        return;
    }
    if let Ok(mut map) = STRIPPERS.lock() {
        // v28: otro personaje en esta dirección: la receta del de antes ya no vale.
        if let Ok(mut recipes) = RECIPES.lock() {
            recipes.remove(&ped);
        }
        // La copia del privado ya trae la ropa del chico: se anota igual que él (su aspecto y su kit),
        // ya vestida, para poder sacarle el chaleco cuando el club la desviste.
        let copied = copy_of.and_then(|o| map.get(&o)).filter(|o| o.model == model).map(|o| (o.pick, o.look, o.vest_off, o.who, o.borrowed));
        if map.len() >= MAX_STRIPPERS && (pick.is_some() || copied.is_some()) {
            if let Some(old) = map.iter().min_by_key(|(_, s)| s.since).map(|(&p, _)| p) {
                map.remove(&old);
            }
        }
        match (pick, copied) {
            (Some(pick), _) => {
                map.insert(
                    ped,
                    Stripper {
                        model,
                        pick,
                        look,
                        state: StripState::Waiting,
                        next: now + Duration::from_millis(1500),
                        tries: 0,
                        sent: 0,
                        thong: false,
                        vest_off: false,
                        since: now,
                        copy_of: 0,
                        thong_wait: false,
                        who: model,
                        borrowed: false,
                    },
                );
            }
            (None, Some((pick, look, vest_off, who, borrowed))) => {
                queue(format!("stripper copia ped={ped:#x} modelo={model:08x} aspecto={look:08x} de={:#x}", copy_of.unwrap_or(0)));
                map.insert(
                    ped,
                    Stripper {
                        model,
                        pick,
                        look,
                        state: StripState::Done,
                        next: now,
                        tries: 0,
                        sent: 1,
                        thong: true,
                        vest_off,
                        since: now,
                        copy_of: copy_of.unwrap_or(0),
                        thong_wait: false,
                        who,
                        borrowed,
                    },
                );
            }
            (None, None) => {
                map.remove(&ped);
                if let Ok(mut peds) = BOY_PEDS.lock() {
                    peds.remove(&ped);
                }
            }
        }
    }
    strip_step();
}

/// Desde la lectura del control: si corre en el hilo que crea personajes, una vuelta.
pub fn tick() {
    let (strip, role) = (STRIP_ON.load(Ordering::Relaxed), ROLE_ON.load(Ordering::Relaxed));
    if !strip && !role {
        return;
    }
    let creator = CREATE_THREAD.load(Ordering::Relaxed);
    if creator == 0 {
        return;
    }
    let me = thread_id();
    if me != creator {
        static SAID: AtomicU32 = AtomicU32::new(0);
        if SAID.fetch_add(1, Ordering::Relaxed) < 3 {
            queue(format!("stripper: la lectura del control corre en el hilo {me}, no en el que crea personajes ({creator})"));
        }
        return;
    }
    speech_step();
    if role {
        role_step();
    }
    if strip {
        strip_step();
        rotate_poles(BASE.load(Ordering::Acquire));
    }
}

/// v24: cada medio segundo, en el hilo que crea personajes: qué aspectos lleva cada stripper vivo, cuáles
/// de los que se vieron hace poco tienen el modelo todavía cargado (para los caños) y si hay alguna tanga
/// con bulto cargada (para los pedidos).
fn refresh_resident(base: usize, map: &HashMap<u64, Stripper>, now: Instant) {
    let ms = u64::try_from(STRIP_EPOCH.elapsed().as_millis()).unwrap_or(u64::MAX);
    if ms.saturating_sub(RESIDENT_MS.load(Ordering::Relaxed)) < 500 {
        return;
    }
    RESIDENT_MS.store(ms, Ordering::Relaxed);
    // v27: quiénes están vivos ahora (la casilla sigue siendo un personaje y con su modelo), para no
    // repetir chicos.
    let ped_class = read::<u64>(base + LOCAL_PLAYER).filter(|&p| plausible(p)).and_then(|p| read::<u64>(p as usize));
    let alive = |ped: u64, model: u32| ped_class.is_some() && read::<u64>(ped as usize) == ped_class && model_of(ped) == Some(model);
    let live: Vec<(u32, u32)> = match BOY_PEDS.lock() {
        Ok(mut peds) => {
            for (&ped, s) in map {
                if s.look != 0 {
                    peds.insert(ped, (s.model, s.look, s.who));
                }
            }
            peds.retain(|&ped, &mut (model, _, _)| alive(ped, model));
            peds.values().map(|&(_, look, who)| (who, look)).collect()
        }
        Err(_) => map.iter().filter(|&(&ped, s)| s.look != 0 && alive(ped, s.model)).map(|(_, s)| (s.who, s.look)).collect(),
    };
    if let Ok(mut l) = LIVE_BOYS.lock() {
        *l = (live, Some(now));
    }
    hold_pieces(base);
    // SAFETY: hilo que crea personajes; función comprobada en `strip_install`, con el candado de la tabla.
    let loaded = |h: u32| unsafe { piece_loaded(base, h) };
    let first = THONG_FIRST.get().map_or(&[][..], Vec::as_slice);
    THONG_READY.store(first.is_empty() || first.iter().any(|&h| loaded(h)), Ordering::Relaxed);
    THONG_CHECKED_MS.store(ms, Ordering::Relaxed);
    let Ok(mut recent) = RECENT_LOOKS.lock() else { return };
    for (&ped, s) in map {
        if s.look != 0 && !s.borrowed && model_of(ped) == Some(s.model) {
            match recent.iter_mut().find(|r| r.0 == s.model && r.1 == s.look) {
                Some(r) => r.2 = now,
                None => recent.push((s.model, s.look, now)),
            }
        }
    }
    recent.retain(|r| now.duration_since(r.2) <= RECENT_WINDOW);
    let mut resident = Vec::new();
    if MODEL_LOADED_ON.load(Ordering::Acquire) {
        if let Some(swap) = SPAWN_SWAP.get() {
            for &(model, look, _) in recent.iter() {
                let Some(index) = swap.to.iter().find(|t| t.model == model).and_then(target_index) else { continue };
                if model_loaded(base, index) {
                    resident.push((model, index, look));
                }
            }
        }
    }
    drop(recent);
    if let Ok(mut r) = RESIDENT.lock() {
        *r = (resident, Some(now));
    }
}

/// v24: si el juego tiene cargado el modelo de personaje de esta ficha (tipo 6 en +0x99, como mira
/// HAS_MODEL_LOADED). Anota las primeras respuestas.
fn model_loaded(base: usize, index: u32) -> bool {
    let kind = model_kind(base, index);
    // SAFETY: función comprobada en `strip_install`; hilo que crea personajes; un índice de ficha válido.
    let yes = kind == Some(MODEL_KIND_PED)
        && unsafe { std::mem::transmute::<usize, ModelLoadedFn>(base + MODEL_LOADED)(index) } != 0;
    static SAID: AtomicU32 = AtomicU32::new(0);
    if SAID.fetch_add(1, Ordering::Relaxed) < 12 {
        queue(format!("caños: ¿modelo cargado? índice={index:#x} tipo={kind:?} -> {yes}"));
    }
    yes
}

/// El tipo de una ficha de modelo (+0x99 & 7; 6 = personaje).
fn model_kind(base: usize, index: u32) -> Option<u8> {
    model_of_index(base, index)?;
    let store = read::<u64>(base + MODEL_STORE).filter(|&p| plausible(p))?;
    let step = read::<u32>(base + MODEL_STEP)?;
    let info = read::<u64>(store as usize + index as usize * step as usize).filter(|&p| plausible(p))?;
    read::<u8>(info as usize + MODEL_KIND_AT).map(|k| k & 7)
}

/// Mira lo que pasó en los enganches y le arma la ropa a un stripper que la necesite (uno por vez,
/// a lo sumo cada 50 ms).
fn strip_step() {
    let base = BASE.load(Ordering::Acquire);
    if base == 0 || !STRIP_ON.load(Ordering::Relaxed) {
        return;
    }
    let ms = u64::try_from(STRIP_EPOCH.elapsed().as_millis()).unwrap_or(u64::MAX);
    if ms.saturating_sub(LAST_STEP_MS.load(Ordering::Relaxed)) < 50 {
        return;
    }
    LAST_STEP_MS.store(ms, Ordering::Relaxed);
    let Ok(mut map) = STRIPPERS.try_lock() else { return };
    let now = Instant::now();
    refresh_resident(base, &map, now);
    let events = EVENTS.lock().map(|mut e| std::mem::take(&mut *e)).unwrap_or_default();
    for (ped, request) in events {
        let Some(s) = map.get_mut(&ped) else { continue };
        if request != NO_REQUEST && is_ours(request) {
            if s.state != StripState::Done {
                queue(format!("stripper listo ped={ped:#x} modelo={:08x} pedido={request:#x} vez={}", s.model, s.sent));
            }
            if s.thong || wants_naked(s.pick) || s.sent >= MAX_SENDS {
                s.state = StripState::Done;
            } else {
                s.state = StripState::Waiting;
                s.next = now + Duration::from_secs(2);
            }
        } else if s.state == StripState::Waiting {
            // Lo está vistiendo el juego: se espera a que termine.
            s.next = now + Duration::from_millis(1500);
        } else if s.sent < MAX_SENDS {
            s.state = StripState::Waiting;
            s.next = now + Duration::from_millis(1500);
        }
    }
    // Los que el club desvistió en el privado: si tienen chaleco, se les vuelve a armar la ropa sin él.
    let offs = VEST_OFF.lock().map(|mut v| std::mem::take(&mut *v)).unwrap_or_default();
    for ped in offs {
        let Some(s) = map.get_mut(&ped) else { continue };
        if s.vest_off || !boy_kit(s.who, s.look).is_some_and(|k| k.vest) {
            continue;
        }
        s.vest_off = true;
        s.state = StripState::Waiting;
        s.next = now + Duration::from_millis(400);
        s.sent = s.sent.min(MAX_SENDS - 1);
        s.tries = 0;
        queue(format!("stripper se saca el chaleco ped={ped:#x} modelo={:08x} aspecto={:08x}", s.model, s.look));
    }
    for s in map.values_mut() {
        if matches!(s.state, StripState::Sent(_)) && now >= s.next {
            s.state = StripState::Waiting;
            s.next = now;
        }
    }
    let Some(ped) = map.iter().filter(|(_, s)| s.state == StripState::Waiting && s.next <= now).map(|(&p, _)| p).next()
    else {
        return;
    };
    let Some(s) = map.get_mut(&ped) else { return };
    let mut new_recipe = None;
    // SAFETY: hilo que crea personajes; funciones comprobadas en `strip_install`.
    match unsafe { strip_one(base, ped, s) } {
        Ok(Some(mut x)) => {
            // v28: la receta de la primera ropa (desde la de nacimiento), para su copia del privado.
            if s.sent == 0 && s.copy_of == 0 {
                new_recipe = x.recipe.take();
            }
            match x.wears {
                // v30: nació sin ropa y va con la receta de este chico.
                Some((who, look)) => {
                    s.who = who;
                    s.look = look;
                    s.borrowed = true;
                }
                None => {
                    if let (Some(r), false) = (&new_recipe, s.borrowed || s.look == 0) {
                        book_add(base, s.model, s.look, r);
                    }
                }
            }
            s.state = StripState::Sent(x.request);
            s.sent += 1;
            s.thong |= x.has_thong;
            s.tries = 0;
            s.next = now + Duration::from_secs(8);
            queue(format!(
                "stripper pedido ped={ped:#x} modelo={:08x} aspecto={:08x} pedido={:#x} quedan={} persona={} tanga={:08x} etiqueta={:#x} tanga_en_pedido={} kit={}/{} chaleco={} cuerpo={} altura={:.3} vez={} categorias=[{}]",
                s.model,
                s.look,
                x.request,
                x.kept,
                x.person,
                x.thong,
                x.tag,
                x.has_thong,
                x.kit_in,
                x.kit,
                if s.vest_off { "sacado" } else { "-" },
                x.body,
                x.scale,
                s.sent,
                x.cats.trim_end()
            ));
        }
        Ok(None) => s.state = StripState::Done,
        // v29: esperar una tanga no es un intento fallido: no se lo deja por eso.
        Err(why) if why == NO_THONG => {
            s.next = now + Duration::from_secs(1);
            if !std::mem::replace(&mut s.thong_wait, true) {
                queue(format!("stripper espera ped={ped:#x} modelo={:08x}: {why}", s.model));
            }
        }
        Err(why) => {
            s.tries += 1;
            s.next = now + Duration::from_millis(300 * u64::from(s.tries.min(10)));
            if s.tries >= MAX_TRIES {
                queue(format!("stripper se deja ped={ped:#x} modelo={:08x}: {why}", s.model));
                map.remove(&ped);
            } else if s.tries == 1 || s.tries % 10 == 0 {
                queue(format!("stripper espera ped={ped:#x} modelo={:08x} intento={}: {why}", s.model, s.tries));
            }
        }
    }
    if let (Some(r), Ok(mut recipes)) = (new_recipe, RECIPES.lock()) {
        if recipes.len() >= MAX_RECIPES {
            recipes.retain(|p, _| map.contains_key(p));
        }
        if recipes.len() >= MAX_RECIPES {
            recipes.clear();
        }
        recipes.insert(ped, r);
    }
}

fn is_ours(request: u32) -> bool {
    OURS.lock().is_ok_and(|o| o.contains(&request))
}

fn remember_ours(request: u32) {
    if let Ok(mut o) = OURS.lock() {
        if o.len() >= 32 {
            o.pop_front();
        }
        o.push_back(request);
    }
}

/// Lo que se le mandó a un stripper (para el registro).
struct Sent {
    request: u32,
    /// Piezas de lo puesto que quedaron.
    kept: u32,
    /// De esas, las de la persona (cabeza, ojos, pelo).
    person: u32,
    thong: u32,
    /// El cuerpo: 0 a 2 los de antes, 8 el de `DELIGHTS_STRIP_CUERPO`, 9 el suyo.
    body: usize,
    tag: u64,
    has_thong: bool,
    /// Piezas del kit (y chaleco) que entraron en el pedido, de cuántas se pusieron.
    kit_in: u32,
    kit: u32,
    scale: f32,
    cats: String,
    /// v28: lo que se le agregó al pedido, para la copia del privado.
    recipe: Option<Recipe>,
    /// v30: si se lo vistió con una receta, de qué chico es (modelo, aspecto).
    wears: Option<(u32, u32)>,
}

/// Si sigue siendo el mismo personaje y le falta la ropa de stripper, se la arma y la manda.
unsafe fn strip_one(base: usize, ped: u64, s: &Stripper) -> Result<Option<Sent>, &'static str> {
    let player = read::<u64>(base + LOCAL_PLAYER).filter(|&p| plausible(p)).ok_or("sin jugador todavía")?;
    let ped_class = read::<u64>(player as usize).ok_or("sin jugador todavía")?;
    if read::<u64>(ped as usize) != Some(ped_class) || model_of(ped) != Some(s.model) {
        return Err("ya no está");
    }
    let app = appearance(base, ped).ok_or("sin apariencia todavía")?;
    let worn = pieces_of(app);
    if worn.len() < 6 {
        // v28: la copia del privado que nació vacía (en la v27, 4 de 27) se viste con la receta del original.
        if s.copy_of != 0 && s.sent < MAX_SENDS && s.since.elapsed() >= COPY_RESCUE_AFTER {
            // SAFETY: como el resto de esta función.
            return unsafe { rescue_copy(base, ped, s) };
        }
        // v30: el del caño, cuando su aspecto no está cargado, no recibe ropa nunca (quedaba invisible).
        if s.copy_of == 0 && s.sent < MAX_SENDS && s.since.elapsed() >= BARE_RESCUE_AFTER {
            // SAFETY: como el resto de esta función.
            return unsafe { rescue_bare(base, ped, s) };
        }
        return Err("todavía sin ropa");
    }
    let kit = boy_kit(s.who, s.look);
    let thongs = THONG_LIST.get().map_or(&THONGS[..], Vec::as_slice);
    let first_thongs = THONG_FIRST.get().map_or(&[][..], Vec::as_slice);
    let vests = VESTS.get().map_or(&[][..], Vec::as_slice);
    let vest_wanted = kit.is_some_and(|k| k.vest) && !s.vest_off;
    let keep_hat = kit.is_some_and(|k| k.keep_hat);
    let extra_off = EXTRA_OFF.get().map_or(&[][..], Vec::as_slice);
    // Lo que le ponemos nosotros no cuenta como ropa a sacar.
    let ours = |h: u32| {
        thongs.contains(&h)
            || first_thongs.contains(&h)
            || kit.is_some_and(|k| k.items.iter().any(|i| i.0 == h))
            || (vest_wanted && vests.contains(&h))
    };
    let off = |c: u32| STRIP_OFF.contains(&c) || (extra_off.contains(&c) && !(keep_hat && HAT_CATEGORIES.contains(&c)));
    let has_thong = worn.iter().any(|p| thongs.contains(&p.hash) || first_thongs.contains(&p.hash));
    let has_clothes = worn.iter().any(|p| off(p.category) && !ours(p.hash));
    // Ya está; o el juego le sacó la tanga que le pusimos (la propina): no se pelea. Y si ya lo vestimos
    // y no tiene ropa de calle, tampoco: rearmarle la ropa desde lo puesto, que ya es nuestro pedido, le
    // saca la cabeza, los ojos y parte del kit (v22: el «sin cabeza» de la v21 era la segunda vuelta que
    // le agregaba la tanga que en la primera no estaba cargada).
    let naked = wants_naked(s.pick);
    if !has_clothes && (has_thong || s.thong || s.sent > 0) {
        return Ok(None);
    }
    // Solo la primera vez se espera a que se carguen la tanga y el kit (un rato desde que nació).
    let young = s.sent == 0 && s.since.elapsed() < Duration::from_secs(u64::from(PIECE_WAIT_S.load(Ordering::Relaxed)));
    // SAFETY (los `piece_loaded` de abajo): hilo del juego; función comprobada, con el candado de la tabla.
    let loaded = |h: u32| unsafe { piece_loaded(base, h) };
    let mix = s.pick.wrapping_mul(0x9e37_79b9);
    // La tanga con bulto: la que ya tenga puesta; si no, la que le toca por turno (v29: van mezcladas, como
    // venían saliendo) o, si esa todavía no está, la otra, sin esperar. Si en `THONG_GIVE_UP` no apareció
    // ninguna, una de las de antes. Sin ninguna cargada no se lo viste nunca (v29): sigue con su ropa,
    // porque vestido sin tanga quedaba desnudo.
    let turn = (mix >> 8) as usize;
    let worn_first = worn.iter().map(|p| p.hash).find(|h| first_thongs.contains(h));
    let preferred = worn_first.or_else(|| {
        (0..first_thongs.len()).map(|i| first_thongs[(turn + i) % first_thongs.len()]).find(|&h| loaded(h))
    });
    let thong = if naked {
        0
    } else if let Some(h) = preferred {
        h
    } else if !first_thongs.is_empty() && s.since.elapsed() < THONG_GIVE_UP {
        return Err(NO_THONG);
    } else {
        (0..thongs.len()).map(|i| thongs[(turn + i) % thongs.len()]).find(|&h| loaded(h)).ok_or(NO_THONG)?
    };
    // El kit: lo que todavía no está cargado se espera un rato; después va sin eso.
    let mut extra: Vec<(u32, u32)> = Vec::new();
    if let Some(k) = kit {
        for &(h, v) in &k.items {
            if loaded(h) {
                extra.push((h, v));
            } else if young {
                return Err("faltan piezas del kit (todavía no cargadas)");
            }
        }
        if vest_wanted {
            if let Some(&h) = vests.iter().find(|&&h| loaded(h)) {
                extra.push((h, PIECE_VALUE));
            }
        }
    }
    // El cuerpo: el suyo (`cuerpo`), el de `DELIGHTS_STRIP_CUERPO` (si están cargadas todas sus piezas; si
    // no, se espera un rato y después se queda con el suyo) o uno de los de antes.
    let own_body = kit.is_some_and(|k| k.own_body);
    let body_items = BODY_ITEMS.get().map(Vec::as_slice);
    let body_ready = body_items.is_some_and(|b| b.iter().all(|&h| loaded(h)));
    // v29: se espera lo mismo que a la tanga; una vez cargado queda retenido, así que pasa solo al entrar.
    if !own_body && body_items.is_some() && !body_ready && s.sent == 0 && s.since.elapsed() < THONG_GIVE_UP {
        return Err("el cuerpo todavía no está cargado");
    }
    let bodies = BODY_LIST.get().map_or(&[0usize][..], Vec::as_slice);
    let body_pick = bodies[(mix >> 20) as usize % bodies.len()];
    let (body, body_kind): (&[u32], usize) = match body_items {
        _ if own_body => (&[], 9),
        Some(b) if body_ready => (b, 8),
        Some(_) => (&[], 9),
        None => (BODIES[body_pick], body_pick),
    };
    let mut skip: Vec<u32> = STRIP_OFF.to_vec();
    skip.extend(extra_off.iter().copied().filter(|c| !(keep_hat && HAT_CATEGORIES.contains(c))));
    if body_kind != 9 {
        skip.extend(BODY_SHAPE);
    }
    let outfit = Outfit { thong, body, extra: &extra, skip: &skip, min_scale: f32::from_bits(MIN_SCALE.load(Ordering::Relaxed)) };
    // SAFETY: lo de abajo: hilo del juego, funciones comprobadas.
    unsafe {
        let request = new_request(base)?;
        match fill_stripper(base, ped, app as usize, request, &outfit) {
            // v29: la tanga no entró en el pedido: no se manda (quedaría desnudo) y se prueba de nuevo.
            Ok(f) if !naked && !f.has_thong => {
                free_request(base, request);
                Err("la tanga no entró en el pedido")
            }
            Ok(f) => {
                if let Err(e) = send_request(base, ped, request) {
                    free_request(base, request);
                    return Err(e);
                }
                Ok(Some(Sent {
                    request,
                    kept: f.kept,
                    person: f.person,
                    thong,
                    body: body_kind,
                    tag: f.tag,
                    has_thong: f.has_thong,
                    kit_in: f.kit_in,
                    kit: extra.len() as u32,
                    scale: f.scale,
                    cats: f.cats,
                    recipe: Some(f.recipe),
                    wears: None,
                }))
            }
            Err(e) => {
                free_request(base, request);
                Err(e)
            }
        }
    }
}

/// Lo que se le pone a un stripper: tanga (0 = ninguna), cuerpo, kit (hash y valor), las categorías de
/// lo puesto que se sacan y la altura mínima (0 = la del aspecto).
struct Outfit<'a> {
    thong: u32,
    body: &'a [u32],
    extra: &'a [(u32, u32)],
    skip: &'a [u32],
    min_scale: f32,
}

/// Cómo quedó el pedido.
struct Filled {
    kept: u32,
    /// De esas, las de la persona (cabeza, ojos, pelo).
    person: u32,
    tag: u64,
    has_thong: bool,
    kit_in: u32,
    scale: f32,
    /// La tanga y el kit con su categoría (pieza:categoría), para el registro.
    cats: String,
    recipe: Recipe,
}

/// v28: lo que se le agregó al pedido de un stripper, en orden, para rearmarle la misma ropa a su copia
/// del privado si nace vacía (`rescue_copy`). Rearmarla leyendo lo puesto del original no sirve: lo
/// puesto ya es nuestro pedido y se pierden la cabeza, el pelo y la tanga (v18, v22).
#[derive(Clone, Copy)]
enum RecipeOp {
    /// `add` con (agregado, pieza, valor).
    Add(u32, u32, u32),
    /// `add` con la etiqueta prestada (la tanga y el kit).
    Tagged(u32, u32),
    /// Los agregados de la apariencia (+0x2c4 y +0x2c8); en la copia, los del original de ahora.
    Extras,
    /// La altura.
    Blend(f32),
}

#[derive(Clone)]
struct Recipe {
    set: u32,
    ops: Vec<RecipeOp>,
}

impl Recipe {
    /// Las piezas que pone.
    fn pieces(&self) -> impl Iterator<Item = u32> + '_ {
        self.ops.iter().filter_map(|op| match *op {
            RecipeOp::Add(_, h, _) | RecipeOp::Tagged(h, _) => Some(h),
            RecipeOp::Extras | RecipeOp::Blend(_) => None,
        })
    }

    /// De esas, las tangas.
    fn thongs(&self) -> impl Iterator<Item = u32> + '_ {
        let is_thong = |h: &u32| [&THONG_FIRST, &THONG_LIST].iter().any(|l| l.get().is_some_and(|t| t.contains(h)));
        self.pieces().filter(is_thong)
    }
}

/// v30: las recetas de los primeros chicos de la lista que se vistieron en esta partida (modelo, aspecto),
/// con todas sus piezas retenidas (`hold_piece`): sirven para vestir al que nace sin ropa porque su aspecto
/// no está cargado, que es lo que pasaba en los caños (quedaba invisible: 10 de 39 en las últimas partidas).
static BOOK: Mutex<Vec<(u32, u32, Recipe)>> = Mutex::new(Vec::new());
const MAX_BOOK: usize = 16;
/// v30: al que sigue sin ropa pasado esto desde que nació se lo viste con una receta.
const BARE_RESCUE_AFTER: Duration = Duration::from_secs(4);
/// v30: hasta acá solo con la de un chico que no esté en el club; después, con la de cualquiera.
const BARE_ANYONE_AFTER: Duration = Duration::from_secs(12);

/// v30: si hay receta guardada de este chico.
fn book_has(model: u32, look: u32) -> bool {
    BOOK.lock().is_ok_and(|b| b.iter().any(|e| e.0 == model && e.1 == look))
}

/// v30: guarda la receta de un chico y retiene sus piezas. En el hilo que crea personajes.
fn book_add(base: usize, model: u32, look: u32, recipe: &Recipe) {
    let Ok(mut book) = BOOK.lock() else { return };
    if book.len() >= MAX_BOOK || book.iter().any(|e| e.0 == model && e.1 == look) {
        return;
    }
    let already = HOLD_LIST.get().map_or(&[][..], Vec::as_slice);
    let mut held = 0u32;
    for h in recipe.pieces().filter(|h| !already.contains(h)) {
        // SAFETY: hilo que crea personajes; función comprobada en `strip_install`.
        held += u32::from(unsafe { hold_piece(base, h) } > 0);
    }
    book.push((model, look, recipe.clone()));
    queue(format!(
        "stripper receta guardada modelo={model:08x} aspecto={look:08x} piezas={} retenidas={held} recetas={}",
        recipe.pieces().count(),
        book.len()
    ));
}

/// v30: la receta para un chico que nació sin ropa: la suya; si no está guardada, la de uno que no esté en
/// el club (mejor del mismo modelo, y el que hace más que no sale); y pasado `BARE_ANYONE_AFTER`, la de
/// cualquiera. Solo con todas las piezas cargadas, la tanga también.
fn pick_recipe(base: usize, s: &Stripper) -> Option<(u32, u32, Recipe)> {
    let book = BOOK.lock().ok()?;
    let swap = SPAWN_SWAP.get()?;
    let states = boy_states(swap);
    let last = last_given();
    let place = |e: &(u32, u32, Recipe)| swap.to.iter().position(|t| t.model == e.0 && t.look == e.1);
    // SAFETY: hilo que crea personajes; función comprobada en `strip_install`.
    let whole = |e: &(u32, u32, Recipe)| e.2.thongs().next().is_some() && e.2.pieces().all(|h| unsafe { piece_loaded(base, h) });
    let free = |e: &(u32, u32, Recipe)| place(e).is_some_and(|i| states.get(i) == Some(&BoyState::Free));
    let order = |e: &&(u32, u32, Recipe)| (e.0 != s.model, place(e).and_then(|i| last.get(i).copied().flatten()).map(|l| l.0));
    book.iter()
        .find(|e| e.0 == s.model && e.1 == s.look && whole(e))
        .or_else(|| book.iter().filter(|e| free(e) && whole(e)).min_by_key(order))
        .or_else(|| {
            let anyone = s.since.elapsed() >= BARE_ANYONE_AFTER;
            book.iter().filter(|e| anyone && whole(e)).min_by_key(order)
        })
        .cloned()
}

/// v30: viste con una receta guardada a un chico que nació sin ropa. De ahí en más cuenta como el chico de
/// la receta.
unsafe fn rescue_bare(base: usize, ped: u64, s: &Stripper) -> Result<Option<Sent>, &'static str> {
    let (who, look, recipe) = pick_recipe(base, s).ok_or("todavía sin ropa (ni receta para prestarle)")?;
    // SAFETY: hilo que crea personajes; funciones comprobadas en `strip_install`.
    unsafe {
        let request = new_request(base)?;
        let sent = fill_from_recipe(base, request, &recipe, None, &[]).and_then(|n| send_request(base, ped, request).map(|()| n));
        let count = match sent {
            Ok(n) => n,
            Err(e) => {
                free_request(base, request);
                return Err(e);
            }
        };
        if (who, look) != (s.model, s.look) {
            if let Some(i) = SPAWN_SWAP.get().and_then(|w| w.to.iter().position(|t| t.model == who && t.look == look)) {
                // En ningún lugar: no es un pedido del club que se pueda repetir.
                note_given(i, [0.0; 3]);
                note_born(who, look);
            }
        }
        let thong = recipe.thongs().next().unwrap_or(0);
        Ok(Some(Sent {
            request,
            kept: count,
            person: 0,
            thong,
            body: 8,
            tag: 0,
            has_thong: true,
            kit_in: 0,
            kit: 0,
            scale: 0.0,
            cats: format!("nació_sin_ropa receta_de={who:08x}:{look:08x}"),
            recipe: Some(recipe),
            wears: Some((who, look)),
        }))
    }
}

/// v28: la receta de la primera ropa de cada stripper (la que se armó desde la de nacimiento).
static RECIPES: LazyLock<Mutex<HashMap<u64, Recipe>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
const MAX_RECIPES: usize = 160;
/// v28: a la copia del privado que sigue sin ropa pasado esto desde que nació se le rearma la del original.
const COPY_RESCUE_AFTER: Duration = Duration::from_secs(2);

/// La categoría de una pieza cargada (`+0x18` de lo que da la búsqueda, como en `0x1d8e18a`).
unsafe fn piece_category(base: usize, hash: u32) -> Option<u32> {
    // SAFETY: función comprobada; quien llama tiene el candado de la tabla.
    let found = unsafe { std::mem::transmute::<usize, PieceFindFn>(base + PIECE_FIND)(0, hash) };
    if found.is_null() {
        return None;
    }
    read::<u32>(found as usize + 0x18).filter(|&c| c != 0)
}

/// Crea un pedido y lo deja listo para llenarlo (como VI-Patch).
unsafe fn new_request(base: usize) -> Result<u32, &'static str> {
    let mut request = NO_REQUEST;
    let mut reused = 0u8;
    // SAFETY: función comprobada; escribe en nuestras dos variables.
    unsafe { std::mem::transmute::<usize, ReqCreateFn>(base + REQ_CREATE)(&mut request, &mut reused, REQUEST_TYPE) };
    if request & 0xffff == 0xffff {
        return Err("no hay lugar para un pedido de ropa");
    }
    // SAFETY: como arriba.
    if unsafe { mark_ready(base, request) } {
        Ok(request)
    } else {
        if reused == 0 {
            // SAFETY: como arriba.
            unsafe { free_request(base, request) };
        }
        Err("el pedido de ropa no quedó listo")
    }
}

/// Marca un pedido listo para llenarlo (+0x7b), con el candado de la tabla.
unsafe fn mark_ready(base: usize, request: u32) -> bool {
    let lock = base + TABLE_LOCK;
    // SAFETY: funciones comprobadas; el candado es recursivo y se suelta siempre.
    unsafe {
        std::mem::transmute::<usize, LockFn>(base + LOCK)(lock);
        let entry = std::mem::transmute::<usize, EntryFn>(base + ENTRY)(request);
        let mut ok = false;
        if !entry.is_null() && *entry.add(0x7c) == 0 {
            let key = [(entry as *const u64).read_unaligned(), u64::from((entry.add(8) as *const u32).read_unaligned())];
            if key[0] as u32 == 0 || std::mem::transmute::<usize, KeyInUseFn>(base + KEY_IN_USE)(&key) == 0 {
                *entry.add(0x7b) = 1;
                ok = true;
            }
        }
        std::mem::transmute::<usize, LockFn>(base + UNLOCK)(lock);
        ok
    }
}

unsafe fn free_request(base: usize, request: u32) {
    if request != NO_REQUEST {
        // SAFETY: función comprobada; con un pedido que ya no está no hace nada.
        unsafe { std::mem::transmute::<usize, ReqFn>(base + REQ_FREE)(request) };
    }
}

/// Llena el pedido como la copia de lo puesto (`0x1ad8e10`), salteando lo que se saca (y lo que va en
/// la categoría de algo que le ponemos), y agrega la tanga, el kit y el cuerpo. La altura del pedido
/// (`+0x5c`, la del aspecto o una al azar del modelo) no baja de la mínima.
unsafe fn fill_stripper(base: usize, ped: u64, app: usize, request: u32, o: &Outfit) -> Result<Filled, &'static str> {
    let (thong, body) = (o.thong, o.body);
    let lock = base + TABLE_LOCK;
    // SAFETY: funciones comprobadas; el candado es recursivo y se suelta siempre; todo con el pedido
    // recién creado y la apariencia de este personaje, leída con `read`.
    unsafe {
        std::mem::transmute::<usize, LockFn>(base + LOCK)(lock);
        let result = (|| {
            let entry = std::mem::transmute::<usize, EntryFn>(base + ENTRY)(request);
            if entry.is_null() || *entry.add(0x7b) != 1 {
                return Err("el pedido de ropa no quedó listo");
            }
            std::mem::transmute::<usize, ReqFn>(base + REQ_CLEAR)(request);
            let set_count = read::<u32>(app + 0x154).unwrap_or(0);
            let set_ptr = read::<u64>(app + 0x158).unwrap_or(0);
            if set_count != 0 && !plausible(set_ptr) {
                return Err("apariencia rara");
            }
            let set = u32::from(std::mem::transmute::<usize, PieceSetFn>(base + PIECE_SET)(set_count, set_ptr));
            let add = std::mem::transmute::<usize, ReqAddFn>(base + REQ_ADD);
            let is_body = std::mem::transmute::<usize, IsBodyFn>(base + IS_BODY);
            let filter = std::mem::transmute::<usize, PieceFilterFn>(base + PIECE_FILTER);
            let mut seen = Seen { list: [0; 64], count: 0 };
            let mut ops: Vec<RecipeOp> = Vec::with_capacity(96);
            // Lo puesto en la categoría de algo que le ponemos se saca: su cadena, su reloj, sus lentes.
            let mut skip: Vec<u32> = o.skip.to_vec();
            let mut cats = String::new();
            let ours = (thong != 0).then_some(thong).into_iter().chain(o.extra.iter().map(|e| e.0)).chain(body.iter().copied());
            let logged = usize::from(thong != 0) + o.extra.len();
            for (n, h) in ours.enumerate() {
                let c = piece_category(base, h);
                if n < logged {
                    let _ = write!(cats, "{h:08x}:{:08x} ", c.unwrap_or(0));
                }
                if let Some(c) = c.filter(|c| !skip.contains(c)) {
                    skip.push(c);
                }
            }
            let count = read::<u32>(app + PIECE_COUNT).unwrap_or(0).min(MAX_PIECES) as usize;
            let mut kept = 0u32;
            let mut person = 0u32;
            for k in 0..count {
                let Some(block) = read::<u64>(app + PIECE_BLOCKS + k / 3 * 8).filter(|&p| plausible(p)) else { break };
                let at = block as usize + k % 3 * PIECE_ENTRY;
                let (Some(def), Some(data)) = (read::<u64>(at), read::<u64>(at + 8)) else { break };
                if !plausible(def) || !plausible(data) {
                    continue;
                }
                let (Some(category), Some([hash, value])) = (read::<u32>(def as usize + 0x54), read::<[u32; 2]>(data as usize))
                else {
                    continue;
                };
                if skip.contains(&category) {
                    continue;
                }
                if is_body(category) == 0 && filter(set, read::<u32>(def as usize + 0x50).unwrap_or(0), PIECE_FILTER_KEY) != 0 {
                    // Lo de la persona (cabeza, ojos, pelo): la copia de lo puesto del juego no lo pasa
                    // (lo da la persona de quien se copia), pero la copia del privado se viste con este
                    // pedido y sin eso salía sin cara o pelada.
                    if !KEEP_PERSON.load(Ordering::Relaxed) {
                        continue;
                    }
                    person += 1;
                }
                let extra = read::<u32>(data as usize + 0x10).unwrap_or(0);
                add(request, set, extra, hash, value, &mut seen, 0, 0);
                ops.push(RecipeOp::Add(extra, hash, value));
                kept += 1;
            }
            add_extras(base, request, app);
            ops.push(RecipeOp::Extras);
            // La altura (+0x5c): la que calcula el juego (la del aspecto), pero no menos que la mínima.
            let mut scale = 0.0f32;
            if set_count != 0 {
                let model = read::<u64>(ped as usize + MODEL_AT).filter(|&m| plausible(m));
                let first = model.and_then(|m| read::<u64>(m as usize + 0x60)).unwrap_or(0);
                let second = read::<u64>(set_ptr as usize).unwrap_or(0).wrapping_add(0x3e0);
                let f = std::mem::transmute::<usize, BlendFn>(base + BLEND)(first, second, 0, 1);
                scale = if o.min_scale > 0.0 && !(f >= o.min_scale) { o.min_scale } else { f };
                std::mem::transmute::<usize, ReqBlendFn>(base + REQ_BLEND)(request, scale);
                ops.push(RecipeOp::Blend(scale));
            }
            // La tanga (y algunas piezas del kit) llevan una etiqueta, como la ropa de los protagonistas,
            // y el juego solo las deja entrar si la etiqueta está en su lista: se la pone un momento y se
            // la vuelve a sacar.
            let mut add_tagged = |hash: u32, value: u32| -> u64 {
                ops.push(RecipeOp::Tagged(hash, value));
                add_lending_tag(base, request, set, hash, value, &mut seen)
            };
            let tag = if thong != 0 { add_tagged(thong, PIECE_VALUE) } else { 0 };
            for &(h, v) in o.extra {
                add_tagged(h, v);
            }
            for &h in body {
                add(request, set, 0, h, PIECE_VALUE, &mut seen, 0, 0);
                ops.push(RecipeOp::Add(0, h, PIECE_VALUE));
            }
            let kit_in = o.extra.iter().filter(|e| request_has(entry as usize, e.0)).count() as u32;
            let recipe = Recipe { set, ops };
            Ok(Filled { kept, person, tag, has_thong: thong != 0 && request_has(entry as usize, thong), kit_in, scale, cats, recipe })
        })();
        std::mem::transmute::<usize, LockFn>(base + UNLOCK)(lock);
        result
    }
}

/// Pasa al pedido los agregados de una apariencia (+0x2c4 cuántos, +0x2c8 la lista), como la copia de
/// lo puesto. Con el candado de la tabla.
unsafe fn add_extras(base: usize, request: u32, app: usize) {
    let extras = read::<u32>(app + 0x2c4).unwrap_or(0).min(256) as usize;
    let Some(list) = read::<u64>(app + 0x2c8).filter(|&p| plausible(p)) else { return };
    // SAFETY: función comprobada; quien llama tiene el candado de la tabla.
    let add_extra = unsafe { std::mem::transmute::<usize, ReqExtraFn>(base + REQ_EXTRA) };
    for i in 0..extras {
        if let Some(p) = read::<u64>(list as usize + i * 8).filter(|&p| plausible(p)) {
            // SAFETY: como arriba, con un agregado leído de la lista de esa apariencia.
            unsafe { add_extra(request, p) };
        }
    }
}

/// Agrega una pieza con etiqueta (la tanga y algunas del kit llevan una, como la ropa de los
/// protagonistas): el juego solo la deja entrar si la etiqueta está en su lista, así que se la pone un
/// momento y se la vuelve a sacar. Devuelve la etiqueta (0 si no tiene). Con el candado de la tabla.
unsafe fn add_lending_tag(base: usize, request: u32, set: u32, hash: u32, value: u32, seen: &mut Seen) -> u64 {
    // SAFETY: funciones comprobadas en `strip_install`; quien llama tiene el candado de la tabla.
    unsafe {
        let tag_entry = std::mem::transmute::<usize, TagOfFn>(base + TAG_OF)(hash, value, 0);
        let tag = if tag_entry.is_null() { 0 } else { read::<u64>(tag_entry as usize + 8).unwrap_or(0) };
        let lend = tag != 0 && !tag_enabled(base, tag);
        if lend {
            std::mem::transmute::<usize, TagFn>(base + TAG_ON)(tag);
        }
        std::mem::transmute::<usize, ReqAddFn>(base + REQ_ADD)(request, set, 0, hash, value, seen, 0, 0);
        if lend {
            std::mem::transmute::<usize, TagFn>(base + TAG_OFF)(tag);
        }
        tag
    }
}

/// v28: llena un pedido nuevo con la receta de la primera ropa de otro stripper (el original de la copia
/// del privado), sin las piezas de `leave_out`. `app` (la apariencia del original ahora) da los agregados.
/// Devuelve cuántas piezas quedaron en el pedido.
unsafe fn fill_from_recipe(base: usize, request: u32, r: &Recipe, app: Option<usize>, leave_out: &[u32]) -> Result<u32, &'static str> {
    let lock = base + TABLE_LOCK;
    // SAFETY: funciones comprobadas; el candado es recursivo y se suelta siempre. Son las mismas llamadas,
    // con los mismos valores, que se hicieron al vestir al original.
    unsafe {
        std::mem::transmute::<usize, LockFn>(base + LOCK)(lock);
        let result = (|| {
            let entry = std::mem::transmute::<usize, EntryFn>(base + ENTRY)(request);
            if entry.is_null() || *entry.add(0x7b) != 1 {
                return Err("el pedido de ropa no quedó listo");
            }
            std::mem::transmute::<usize, ReqFn>(base + REQ_CLEAR)(request);
            let add = std::mem::transmute::<usize, ReqAddFn>(base + REQ_ADD);
            let mut seen = Seen { list: [0; 64], count: 0 };
            for op in &r.ops {
                match *op {
                    RecipeOp::Add(_, hash, _) | RecipeOp::Tagged(hash, _) if leave_out.contains(&hash) => {}
                    RecipeOp::Add(extra, hash, value) => add(request, r.set, extra, hash, value, &mut seen, 0, 0),
                    RecipeOp::Tagged(hash, value) => {
                        add_lending_tag(base, request, r.set, hash, value, &mut seen);
                    }
                    RecipeOp::Extras => {
                        if let Some(app) = app {
                            add_extras(base, request, app);
                        }
                    }
                    RecipeOp::Blend(scale) => std::mem::transmute::<usize, ReqBlendFn>(base + REQ_BLEND)(request, scale),
                }
            }
            // v30: con la tanga adentro o no se manda.
            if r.thongs().any(|h| !leave_out.contains(&h) && !request_has(entry as usize, h)) {
                return Err("la tanga no entró en el pedido");
            }
            Ok(read::<u32>(entry as usize + REQUEST_COUNT_AT).unwrap_or(0))
        })();
        std::mem::transmute::<usize, LockFn>(base + UNLOCK)(lock);
        result
    }
}

/// v28: la copia del privado nació sin ropa (la clave del original ya no servía, o era la de otro chico
/// del mismo modelo): se le arma un pedido con la receta de la primera ropa del original y se le manda,
/// como a cualquier stripper.
unsafe fn rescue_copy(base: usize, ped: u64, s: &Stripper) -> Result<Option<Sent>, &'static str> {
    let recipe = RECIPES
        .lock()
        .ok()
        .and_then(|r| r.get(&s.copy_of).cloned())
        .ok_or("todavía sin ropa (sin receta del original)")?;
    // v29: tampoco a ella se la viste sin la tanga de la receta.
    // SAFETY: hilo que crea personajes; función comprobada en `strip_install`.
    if recipe.thongs().any(|h| !unsafe { piece_loaded(base, h) }) {
        return Err(NO_THONG);
    }
    // Los agregados, del original si sigue en el club.
    let ped_class = read::<u64>(base + LOCAL_PLAYER).filter(|&p| plausible(p)).and_then(|p| read::<u64>(p as usize));
    let original_here =
        ped_class.is_some() && read::<u64>(s.copy_of as usize) == ped_class && model_of(s.copy_of) == Some(s.model);
    let app = if original_here { appearance(base, s.copy_of).map(|a| a as usize) } else { None };
    // Si el club ya le sacó el chaleco al original, la copia va sin.
    let vests = if s.vest_off { VESTS.get().map_or(&[][..], Vec::as_slice) } else { &[][..] };
    // SAFETY: hilo que crea personajes; funciones comprobadas en `strip_install`.
    unsafe {
        let request = new_request(base)?;
        match fill_from_recipe(base, request, &recipe, app, vests) {
            Ok(count) => {
                if let Err(e) = send_request(base, ped, request) {
                    free_request(base, request);
                    return Err(e);
                }
                queue(format!(
                    "stripper copia rearmada ped={ped:#x} modelo={:08x} de={:#x} pedido={request:#x} piezas_en_pedido={count} pasos={} agregados_del_original={original_here}",
                    s.model,
                    s.copy_of,
                    recipe.ops.len()
                ));
                Ok(Some(Sent {
                    request,
                    kept: count,
                    person: 0,
                    thong: 0,
                    body: 0,
                    tag: 0,
                    has_thong: true,
                    kit_in: 0,
                    kit: 0,
                    scale: 0.0,
                    cats: "copia_rearmada".to_owned(),
                    recipe: None,
                    wears: None,
                }))
            }
            Err(e) => {
                free_request(base, request);
                Err(e)
            }
        }
    }
}

/// Si a este chico le toca ir desnudo del todo (sale de su turno).
fn wants_naked(pick: u32) -> bool {
    (pick.wrapping_mul(0x9e37_79b9) >> 4) % 100 < NAKED_PCT.load(Ordering::Relaxed)
}

/// Si una pieza ya está en el registro que usan los pedidos (su modelo se cargó).
unsafe fn piece_loaded(base: usize, hash: u32) -> bool {
    let lock = base + TABLE_LOCK;
    // SAFETY: funciones comprobadas; el candado es recursivo y se suelta siempre.
    unsafe {
        std::mem::transmute::<usize, LockFn>(base + LOCK)(lock);
        let found = !std::mem::transmute::<usize, PieceFindFn>(base + PIECE_FIND)(0, hash).is_null();
        std::mem::transmute::<usize, LockFn>(base + UNLOCK)(lock);
        found
    }
}

/// v29: le suma un uso a una pieza que está en el registro y a las que la contienen, como hace el juego
/// con las de cada aspecto que carga, para que no se borre al descargarse el último que la trae. Devuelve
/// a cuántas (0 si no está).
unsafe fn hold_piece(base: usize, hash: u32) -> u32 {
    let lock = base + REGISTRY_LOCK;
    let mut held = 0;
    // SAFETY: funciones comprobadas en `strip_install`; el candado es recursivo, es el mismo que toman la
    // suma y la resta y se suelta siempre: con él tomado, la pieza encontrada sigue estando al sumarle.
    unsafe {
        std::mem::transmute::<usize, LockFn>(base + LOCK)(lock);
        let mut next = hash;
        while next != 0 && held < 8 {
            let found = std::mem::transmute::<usize, PieceFindFn>(base + PIECE_FIND)(0, next);
            if found.is_null() {
                break;
            }
            // Va una copia: de una pieza que ya está, la suma solo lee el hash.
            let Some(piece) = read::<[u64; PIECE_WORDS]>(found as usize) else { break };
            std::mem::transmute::<usize, PieceKeepFn>(base + PIECE_KEEP)(0, piece.as_ptr());
            held += 1;
            next = (piece[0] >> 32) as u32;
        }
        std::mem::transmute::<usize, LockFn>(base + UNLOCK)(lock);
    }
    held
}

/// v29: cada medio segundo (desde `refresh_resident`), retiene las piezas de `HOLD_LIST` que ya estén
/// cargadas y todavía no se retuvieron. Si el juego vacía el registro (otra partida), se vuelven a retener
/// cuando aparezcan.
fn hold_pieces(base: usize) {
    let Some(wanted) = HOLD_LIST.get() else { return };
    let Ok(mut held) = HELD.lock() else { return };
    let mut new = String::new();
    let mut lost = 0u32;
    for &h in wanted {
        // SAFETY: hilo que crea personajes; función comprobada en `strip_install`.
        if !unsafe { piece_loaded(base, h) } {
            lost += u32::from(held.remove(&h));
        // SAFETY: como arriba.
        } else if !held.contains(&h) && unsafe { hold_piece(base, h) } > 0 {
            held.insert(h);
            let _ = write!(new, "{h:08x} ");
        }
    }
    if lost > 0 || !new.is_empty() {
        queue(format!("piezas retenidas: {} de {} perdidas={lost} nuevas=[{}]", held.len(), wanted.len(), new.trim_end()));
    }
}

/// Si una etiqueta de ropa está en la lista de las permitidas en los pedidos.
fn tag_enabled(base: usize, tag: u64) -> bool {
    let count = read::<u32>(base + TAG_COUNT).unwrap_or(0).min(4096) as usize;
    let Some(list) = read::<u64>(base + TAG_LIST).filter(|&p| plausible(p)) else { return false };
    (0..count).any(|i| read::<u64>(list as usize + i * 8) == Some(tag))
}

/// Si la entrada de un pedido tiene una pieza.
fn request_has(entry: usize, hash: u32) -> bool {
    let count = read::<u32>(entry + REQUEST_COUNT_AT).unwrap_or(0).min(MAX_PIECES) as usize;
    let Some(list) = read::<u64>(entry + REQUEST_PIECES_AT).filter(|&p| plausible(p)) else { return false };
    (0..count).any(|i| read::<u32>(list as usize + i * 8) == Some(hash))
}

/// El número con el que el juego nombra a un personaje (como en `0x1ad87dd`).
fn ped_handle(base: usize, ped: u64) -> Option<u32> {
    let pool = read::<u64>(base + PED_POOL)? as usize;
    let first = read::<u64>(pool)?;
    let size = u64::from(read::<u32>(pool + 8)?);
    let generations = read::<u64>(pool + 0x28)? as usize;
    if size == 0 || ped < first {
        return None;
    }
    let index = ((ped - first) / size) as u32 & 0x1_ffff;
    let generation = read::<u32>(generations + index as usize * 4)?;
    Some((generation & 0xfffe_0000) | index)
}

/// Manda un pedido con los avisos del juego: listo = aplicarlo al personaje y liberarlo; falló =
/// liberarlo.
unsafe fn send_request(base: usize, ped: u64, request: u32) -> Result<(), &'static str> {
    let who = ped_handle(base, ped).ok_or("no está en la lista de personajes")?;
    let mut on_ready_data = Carried([who, request, 0, 0]);
    let mut on_fail_data = Carried([request, 0, 0, 0]);
    let on_ready = Notice {
        data: (&raw mut on_ready_data).cast(),
        run: base + ON_READY,
        copy: base + COPY_8,
        drop: base + NOTHING,
    };
    let on_fail = Notice {
        data: (&raw mut on_fail_data).cast(),
        run: base + ON_FAIL,
        copy: base + COPY_4,
        drop: base + NOTHING,
    };
    remember_ours(request);
    // SAFETY: función comprobada; copia los avisos y lo que llevan antes de volver.
    unsafe { std::mem::transmute::<usize, ReqSendFn>(base + REQ_SEND)(request, SEND_TYPE, &on_ready, &on_fail) };
    Ok(())
}

/// Desde los enganches de aplicar y vestir: que la vuelta mire a este personaje.
fn note_event(ped: u64, request: u32) {
    if !STRIP_ON.load(Ordering::Relaxed) {
        return;
    }
    // Solo los strippers (si la lista está tomada, se anota igual: se filtra en la vuelta).
    if let Ok(map) = STRIPPERS.try_lock() {
        if !map.contains_key(&ped) {
            return;
        }
    }
    if let Ok(mut events) = EVENTS.lock() {
        if events.len() < 512 {
            events.push((ped, request));
        }
    }
}

// ─── Volcados para comparar bailarinas y strippers (DELIGHTS_STRIP_VOLCAR=1) ─────────────────────────

/// El registro de un hash de +0xa0 (una vez por hash).
fn dump_da0(hash: u32) {
    static SEEN: LazyLock<Mutex<HashSet<u32>>> = LazyLock::new(|| Mutex::new(HashSet::new()));
    let base = BASE.load(Ordering::Relaxed);
    if base == 0 || hash == 0 || !VOLCAR.load(Ordering::Relaxed) || !SEEN.lock().is_ok_and(|mut s| s.insert(hash)) {
        return;
    }
    // SAFETY: función comprobada en `strip_install` (solo busca en una tabla); hilo del juego.
    let record = unsafe { std::mem::transmute::<usize, Da0FindFn>(base + DA0_FIND)(hash) };
    let words = if plausible(record) { hex_words(record as usize, 0x130) } else { "-".to_owned() };
    queue(format!("volcado da0={hash:08x} registro={record:#x} {words}"));
}

/// El modelo (+0x20 del personaje), una vez por modelo.
fn dump_model_info(ped: u64, model: u32) {
    static SEEN: LazyLock<Mutex<HashSet<u32>>> = LazyLock::new(|| Mutex::new(HashSet::new()));
    if !SEEN.lock().is_ok_and(|mut s| s.insert(model)) {
        return;
    }
    if let Some(info) = read::<u64>(ped as usize + MODEL_AT).filter(|&m| plausible(m)) {
        queue(format!("volcado modelo={model:08x} info={info:#x} {}", hex_words(info as usize, 0x400)));
    }
}

/// Desde la vuelta por la lista: los personajes anotados, 25 s después de salir (tres por tipo).
fn dump_later(base: usize) {
    if !VOLCAR.load(Ordering::Relaxed) {
        return;
    }
    static DONE: LazyLock<Mutex<HashMap<&'static str, u32>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
    let Ok(mut later) = DUMP_LATER.lock() else { return };
    let Some(class) = read::<u64>(base + LOCAL_PLAYER).filter(|&p| plausible(p)).and_then(|p| read::<u64>(p as usize)) else {
        return;
    };
    let now = Instant::now();
    later.retain(|&(ped, model, kind, since)| {
        if now.duration_since(since) < Duration::from_secs(25) {
            return true;
        }
        if read::<u64>(ped as usize) == Some(class) && model_of(ped) == Some(model) {
            if let Ok(mut done) = DONE.lock() {
                let n = done.entry(kind).or_insert(0);
                if *n < 3 {
                    *n += 1;
                    queue(format!("volcado ped={ped:#x} modelo={model:08x} tipo={kind} {}", hex_words(ped as usize, 0x1000)));
                }
            }
        }
        false
    });
}

// ─── Diagnóstico: todos los componentes de un personaje (DELIGHTS_VOLCAR_COMPONENTES=1) ─────────────

/// Valores que se buscan dentro de los componentes: carteles (hash del texto), papeles de la tabla de
/// papeles (la otra mitad de cada registro), tipos del modelo (+0x228 de su ficha) y perfiles.
const COMPONENT_MARKS: [(u32, &str); 60] = [
    (0x1dac_b2a8, "cartel_bailarin"),
    (0xe558_6277, "cartel_bailarina1"),
    (0x6170_91d4, "cartel_bailarina2"),
    (0x6523_c195, "cartel_bailarina3"),
    (0xd3bb_d3cf, "cartel_bailarina4"),
    (0x7ec0_ce76, "cartel_residente_m1"),
    (0x4353_4f3e, "cartel_residente_m2"),
    (0x420e_5512, "cartel_residente_f"),
    (0x26ae_5c1c, "cartel_local_m"),
    (0x2b15_64ea, "cartel_local_f"),
    (0x5bbb_af27, "cartel_cliente1"),
    (0x4526_2c57, "cartel_cliente2"),
    (0x123c_12f6, "cartel_patron"),
    (0x6646_4ae5, "cartel_barman"),
    (0x3e73_6805, "cartel_patovica"),
    (0x5524_a1b5, "cartel_3416"),
    (0xf2fc_2853, "nombre_3416"),
    (0xd66e_367e, "nombre_7bd2"),
    (0x1855_fefd, "x_bailarina3"),
    (0xb471_3735, "x_bailarin"),
    (0x75f2_51a5, "x_local_f"),
    (0x973e_9445, "x_local_m"),
    (0xceb2_7116, "papel_bailarina"),
    (0x3526_7cbb, "papel_local"),
    (0x07bb_5794, "papel_07bb"),
    (0xd9eb_cecd, "papel_d9eb"),
    (0x30a1_2c97, "papel_30a1"),
    (0xfdc6_6cae, "papel_fdc6"),
    (0xa599_2be6, "papel_a599"),
    (0x0c22_ec3e, "papel_0c22"),
    (0x80eb_abae, "papel_80eb"),
    (0x5979_2cd9, "papel_5979"),
    (0x3942_b7f7, "papel_3942"),
    (0xed65_bbbe, "papel_ed65"),
    (0x3c73_5742, "papel_3c73"),
    (0x8ed8_6c56, "papel_8ed8"),
    (0x350d_14ac, "papel_350d"),
    (0x64a4_b5f1, "papel_64a4"),
    (0x445e_9a7e, "papel_445e"),
    (0xe12d_3e39, "papel_e12d"),
    (0x33a1_25d0, "papel_33a1"),
    (0x0bc0_6137, "papel_0bc0"),
    (0xe2a4_23e4, "papel_e2a4"),
    (0xe13a_265e, "tipo_bailarina"),
    (0x0b57_b5ca, "tipo_comun"),
    (0x6ee4_e672, "tipo_3416"),
    (0x4a7f_0e41, "ficha_4a7f"),
    (0xe884_f9b9, "ficha_e884"),
    (0xa448_ef1c, "ficha_a448"),
    (0x1404_bb88, "perfil_1404"),
    (0xe261_09b0, "perfil_e261"),
    (0x331f_a7f4, "perfil_331f"),
    (0x142a_ed43, "perfil_142a"),
    (0x1684_eebf, "perfil_1684"),
    (0x75bb_9386, "etiqueta_gc_dancer"),
    (0xd5d7_3112, "etiqueta_dancer"),
    (0x6d15_5a1b, "etiqueta_female"),
    (0x1c2b_2213, "etiqueta_male"),
    (0x2fe5_af54, "perfil_mujer_comun"),
    (0x2e42_9272, "tipo_691e"),
];

/// Las bailarinas originales (sus dos modelos).
const DANCER_MODELS: [u32; 2] = [0x7795_8696, 0xe61d_b54c];
/// Los modelos de hombre de la lista de strippers.
const STRIP_MALE_MODELS: [u32; 6] = [0xa91d_3abc, 0xe821_bbdc, 0x3416_f7e4, 0x0361_9f78, 0x5488_e259, 0xe476_ab07];

/// A quién se le vuelcan los componentes (`swapped`: pedido cambiado o perfil de bailarina en otro
/// modelo): hasta 4 bailarinas, 6 cambiados, 4 hombres comunes de esos
/// modelos y 4 otros. Nada si no está `DELIGHTS_VOLCAR_COMPONENTES=1`.
fn pick_component_dump(model: u32, swapped: bool) -> Option<&'static str> {
    static ON: LazyLock<bool> =
        LazyLock::new(|| std::env::var("DELIGHTS_VOLCAR_COMPONENTES").is_ok_and(|v| v.trim() == "1"));
    static COUNTS: Mutex<[u32; 4]> = Mutex::new([0; 4]);
    if !*ON {
        return None;
    }
    let (slot, kind, max) = if DANCER_MODELS.contains(&model) {
        (0, "bailarina", 4)
    } else if swapped {
        (1, "cambiado", 6)
    } else if STRIP_MALE_MODELS.contains(&model) {
        (2, "hombre", 4)
    } else {
        (3, "otro", 4)
    };
    let mut counts = COUNTS.lock().ok()?;
    if counts[slot] >= max {
        return None;
    }
    counts[slot] += 1;
    Some(kind)
}

/// Busca en `bytes` (que empiezan en `at`) los valores de `COMPONENT_MARKS` y punteros a la tabla de
/// papeles o a fichas de modelos; los anota como ` <donde>+<off>=<nombre>`.
fn mark_values(out: &mut String, place: &str, at: usize, bytes: &[u8]) {
    for off in (0..bytes.len().saturating_sub(3)).step_by(4) {
        let w = u32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]]);
        if let Some((_, name)) = COMPONENT_MARKS.iter().find(|(h, _)| *h == w) {
            let _ = write!(out, " {place}+{off:#x}={name}");
        }
        if off % 8 == 0 && off + 8 <= bytes.len() {
            let mut q = [0u8; 8];
            q.copy_from_slice(&bytes[off..off + 8]);
            let p = u64::from_le_bytes(q);
            if (0x1_1608_0000..0x1_160c_0000).contains(&p) {
                let _ = write!(out, " {place}+{off:#x}=ptr_papeles:{p:#x}");
            } else if (0x2_66e0_0000..0x2_670a_0000).contains(&p) {
                let _ = write!(out, " {place}+{off:#x}=ptr_fichas:{p:#x}");
            }
        }
    }
    let _ = at;
}

/// Vuelca el objeto del personaje y todos sus componentes: con `full`, línea por componente con sus
/// bytes (hasta 0x400); siempre, una línea con la lista y los valores marcados.
fn dump_components(base: usize, ped: u64, kind: &str, when: &str, ped_size: usize, full: bool) {
    static COLUMNS_SAID: AtomicBool = AtomicBool::new(false);
    let Some(id) = read::<u32>(ped as usize + APPEARANCE_ID_AT) else { return };
    let model = model_of(ped).unwrap_or(0);
    let (Some(stride), Some(index), Some(store)) = (
        read::<u32>(base + APPEARANCE_STRIDE),
        read::<u64>(base + APPEARANCE_INDEX).filter(|&p| plausible(p)),
        read::<u64>(base + APPEARANCE_STORE).filter(|&p| plausible(p)),
    ) else {
        return;
    };
    if !COLUMNS_SAID.swap(true, Ordering::Relaxed) {
        let mut line = format!("columnas cantidad={stride}");
        for column in 0..stride.min(96) {
            let at = store as usize + column as usize * 0x10;
            let (start, each) = (read::<u64>(at).unwrap_or(0), read::<u64>(at + 8).unwrap_or(0));
            let _ = write!(line, " c{column:x}={start:#x}/{each:#x}");
        }
        queue(line);
    }
    let mut list = String::new();
    let mut marks = String::new();
    let ped_len = ped_size.clamp(0x100, 0x2000);
    if let Some(bytes) = read_bytes(ped as usize, ped_len) {
        mark_values(&mut marks, "ped", ped as usize, &bytes);
    }
    if full {
        queue(format!("componente {when} {kind} ped={ped:#x} modelo={model:08x} c=ped {}", hex_words(ped as usize, ped_len)));
    }
    if id & 0x3e_0000 == 0x6_0000 {
        for column in 0..stride.min(96) {
            let slot = (id & 0x1_ffff).wrapping_mul(stride).wrapping_add(column);
            let Some(number) = read::<u16>(index as usize + slot as usize * 2) else { continue };
            if number == 0xffff {
                continue;
            }
            let at = store as usize + column as usize * 0x10;
            let (Some(start), Some(each)) = (read::<u64>(at), read::<u64>(at + 8)) else { continue };
            let comp = start.wrapping_add(u64::from(number).wrapping_mul(each));
            if !plausible(comp) || each == 0 || each > 0x1_0000 {
                continue;
            }
            let _ = write!(list, " c{column:x}#{number}={comp:#x}/{each:#x}");
            let len = (each as usize).min(0x1000);
            if let Some(bytes) = read_bytes(comp as usize, len) {
                mark_values(&mut marks, &format!("c{column:x}"), comp as usize, &bytes);
            }
            if full {
                queue(format!(
                    "componente {when} {kind} ped={ped:#x} modelo={model:08x} c={column:x} en={comp:#x} paso={each:#x} {}",
                    hex_words(comp as usize, (each as usize).min(0x400))
                ));
            }
        }
    }
    queue(format!("componentes {when} {kind} ped={ped:#x} modelo={model:08x} id={id:#x} lista=[{}] marcas=[{}]", list.trim(), marks.trim()));
}

/// Los textos de los papeles y de las opciones al apuntarle a alguien (joaat del nombre del texto).
const ROLE_LABELS: [(u32, &str); 24] = [
    (0x1dac_b2a8, "bailarin"),
    (0xe558_6277, "bailarina1"),
    (0x6170_91d4, "bailarina2"),
    (0x6523_c195, "bailarina3"),
    (0xd3bb_d3cf, "bailarina4"),
    (0x7ec0_ce76, "residente_m1"),
    (0x4353_4f3e, "residente_m2"),
    (0x420e_5512, "residente_f"),
    (0x26ae_5c1c, "local_m"),
    (0x2b15_64ea, "local_f"),
    (0x5bbb_af27, "cliente1"),
    (0x4526_2c57, "cliente2"),
    (0x123c_12f6, "patron"),
    (0x9f69_9b58, "baile_privado"),
    (0xa36b_624c, "bailes_privados1"),
    (0x9b8c_8a7c, "bailes_privados2"),
    (0x914b_67cf, "saludar"),
    (0x3959_00d7, "molestar1"),
    (0x5bfb_936a, "molestar2"),
    (0xc535_20e5, "propina1"),
    (0x98ff_8958, "propina2"),
    (0x957c_677a, "propina3"),
    (0x6646_4ae5, "barman"),
    (0x3e73_6805, "patovica"),
];

/// joaat de un nombre, en minúsculas (como los nombres de los textos).
fn joaat_lower(bytes: &[u8]) -> u32 {
    let mut h: u32 = 0;
    for &c in bytes {
        h = h.wrapping_add(u32::from(c.to_ascii_lowercase()));
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

/// Busca en toda la memoria los textos de los papeles: como número (en cualquier byte) y como nombre
/// (corridas de letras, números y '_' cuyo joaat da uno de ellos). Anota cada lugar con lo que lo rodea.
fn label_scan() {
    use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_GUARD, PAGE_NOACCESS, VirtualQuery};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut filter = vec![0u64; 1 << 10];
    for (h, _) in ROLE_LABELS {
        filter[(h & 0xffff) as usize >> 6] |= 1 << (h & 63);
    }
    let name_of = |w: u32| ROLE_LABELS.iter().find(|(h, _)| *h == w).map(|(_, n)| *n);
    let mut seen: HashMap<&'static str, (u32, u32, u32)> = HashMap::new();
    let mut names_logged = 0u32;
    let mut at = 0x1_0000usize;
    let mut buf = vec![0u8; 1 << 20];
    let mut scanned = 0u64;
    let started = Instant::now();
    queue("etiquetas: empieza la búsqueda".to_owned());
    while at < 0x7fff_ffff_0000 {
        // SAFETY: estructura nuestra, en cero; VirtualQuery la llena o devuelve 0.
        let mut mbi: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: como arriba.
        if unsafe { VirtualQuery(at as *const _, &mut mbi, std::mem::size_of::<MEMORY_BASIC_INFORMATION>()) } == 0 {
            break;
        }
        let start = mbi.BaseAddress as usize;
        let size = mbi.RegionSize;
        if size == 0 {
            break;
        }
        let readable = mbi.State == MEM_COMMIT && mbi.Protect & (PAGE_GUARD | PAGE_NOACCESS) == 0 && mbi.Protect != 0;
        let mut off = 0;
        while readable && off < size {
            let n = (size - off).min(buf.len());
            let mut got = 0usize;
            // SAFETY: lectura de nuestro propio proceso hacia nuestro búfer; falla sin tocar nada.
            let ok = unsafe { ReadProcessMemory(GetCurrentProcess(), (start + off) as *const _, buf.as_mut_ptr().cast(), n, &mut got) };
            if ok != 0 && got == n && n >= 8 {
                scanned += n as u64;
                // Como número, en cualquier byte.
                for j in (0..n - 4).step_by(4) {
                    let w = u32::from_le_bytes([buf[j], buf[j + 1], buf[j + 2], buf[j + 3]]);
                    if filter[(w & 0xffff) as usize >> 6] & (1 << (w & 63)) == 0 {
                        continue;
                    }
                    let Some(name) = name_of(w) else { continue };
                    let here = start + off + j;
                    // Entrada de una tabla de textos: {hash, 0, 1, ...}.
                    let text_entry = j + 9 <= n && buf[j + 4..j + 8] == [0, 0, 0, 0] && buf[j + 8] == 1;
                    let e = seen.entry(name).or_insert((0, 0, 0));
                    if text_entry {
                        e.1 += 1;
                        if e.1 <= 2 {
                            queue(format!("etiquetas tabla_de_textos {name} en={here:#x} region={start:#x}+{size:#x}"));
                        }
                        continue;
                    }
                    e.0 += 1;
                    if e.0 <= 12 {
                        let from = here.saturating_sub(0x100) & !0xf;
                        queue(format!(
                            "etiquetas numero {name} en={here:#x} alineado={} region={start:#x}+{size:#x} tipo={:#x} desde={from:#x} {}",
                            u8::from(here % 4 == 0),
                            mbi.Type,
                            hex_words(from, 0x200)
                        ));
                    }
                }
                // Como nombre: corridas de [A-Za-z0-9_] de 3 a 80 bytes.
                let mut run = 0usize;
                let mut under = false;
                for j in 0..=n {
                    let c = if j < n { buf[j] } else { 0 };
                    if c.is_ascii_alphanumeric() || c == b'_' {
                        run += 1;
                        under |= c == b'_';
                        continue;
                    }
                    if under && (5..=80).contains(&run) {
                        let word = &buf[j - run..j];
                        if let Some(name) = name_of(joaat_lower(word)) {
                            let here = start + off + j - run;
                            let e = seen.entry(name).or_insert((0, 0, 0));
                            e.2 += 1;
                            if e.2 <= 12 && names_logged < 200 {
                                names_logged += 1;
                                let from = here.saturating_sub(0x80) & !0xf;
                                queue(format!(
                                    "etiquetas nombre {name} = \"{}\" en={here:#x} region={start:#x}+{size:#x} tipo={:#x} desde={from:#x} {}",
                                    String::from_utf8_lossy(word),
                                    mbi.Type,
                                    hex_words(from, 0x180)
                                ));
                            }
                        }
                    }
                    run = 0;
                    under = false;
                }
                if scanned >> 31 != (scanned - n as u64) >> 31 {
                    queue(format!("etiquetas avance {:.1} GB en {:.0} s", scanned as f64 / 1e9, started.elapsed().as_secs_f64()));
                }
            }
            off += n;
        }
        at = start + size;
    }
    let mut totals: Vec<_> = seen.into_iter().collect();
    totals.sort_unstable();
    queue(format!(
        "etiquetas busqueda {:.0} MB en {:.1} s: {}",
        scanned as f64 / 1e6,
        started.elapsed().as_secs_f64(),
        totals.iter().map(|(n, (a, b, c))| format!("{n}: numero x{a}, tabla x{b}, nombre x{c}")).collect::<Vec<_>>().join("; ")
    ));
}

/// Busca en toda la memoria los joaat de las dos bailarinas y anota dónde aparecen juntos (una vez).
fn heap_scan() {
    use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_GUARD, PAGE_NOACCESS, VirtualQuery};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let [a, b] = DANCERS;
    let mut at = 0x1_0000usize;
    let mut buf = vec![0u8; 1 << 20];
    let (mut scanned, mut hits_a, mut hits_b, mut pairs) = (0u64, 0u64, 0u64, 0u32);
    let started = Instant::now();
    while at < 0x7fff_ffff_0000 {
        // SAFETY: estructura nuestra, en cero; VirtualQuery la llena o devuelve 0.
        let mut mbi: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: como arriba.
        if unsafe { VirtualQuery(at as *const _, &mut mbi, std::mem::size_of::<MEMORY_BASIC_INFORMATION>()) } == 0 {
            break;
        }
        let start = mbi.BaseAddress as usize;
        let size = mbi.RegionSize;
        if size == 0 {
            break;
        }
        let readable = mbi.State == MEM_COMMIT && mbi.Protect & (PAGE_GUARD | PAGE_NOACCESS) == 0 && mbi.Protect != 0;
        let mut off = 0;
        while readable && off < size {
            let n = (size - off).min(buf.len());
            let mut got = 0usize;
            // SAFETY: lectura de nuestro propio proceso hacia nuestro búfer; falla sin tocar nada.
            let ok = unsafe { ReadProcessMemory(GetCurrentProcess(), (start + off) as *const _, buf.as_mut_ptr().cast(), n, &mut got) };
            if ok != 0 && got == n {
                scanned += n as u64;
                let words = n / 4;
                let word = |i: usize| u32::from_le_bytes([buf[i * 4], buf[i * 4 + 1], buf[i * 4 + 2], buf[i * 4 + 3]]);
                for i in 0..words {
                    let w = word(i);
                    if w == b {
                        hits_b += 1;
                    }
                    if w != a {
                        continue;
                    }
                    hits_a += 1;
                    let lo = i.saturating_sub(0x80);
                    let hi = (i + 0x80).min(words);
                    if let Some(j) = (lo..hi).find(|&j| word(j) == b) {
                        pairs += 1;
                        if pairs <= 40 {
                            let here = start + off + i * 4;
                            let from = here.saturating_sub(0x100) & !7;
                            queue(format!(
                                "volcado juntas en={here:#x} otra={:#x} region={start:#x}+{size:#x} tipo={:#x} {}",
                                start + off + j * 4,
                                mbi.Type,
                                hex_words(from, 0x200)
                            ));
                        }
                    }
                }
            }
            off += n;
        }
        at = start + size;
    }
    queue(format!(
        "volcado busqueda {:.0} MB en {:.1} s: {a:08x} x{hits_a}, {b:08x} x{hits_b}, juntas x{pairs}",
        scanned as f64 / 1e6,
        started.elapsed().as_secs_f64()
    ));
}
