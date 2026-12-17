//! Enganches en el código del juego: correr una rutina nuestra justo antes de una función, antes de una
//! llamada puntual, o cuando una función vuelve. Y en las tablas de importación: reemplazar una función que
//! un módulo le pide a otro ([`Import`]).
//!
//! Cada enganche arma un **puente**: un pedacito de código máquina en memoria nueva que guarda los registros,
//! llama a la rutina y los devuelve como hayan quedado (la rutina los puede cambiar). El puente de una función
//! o de una llamada tiene que estar a menos de 2 GB, que es hasta donde llega un salto de 5 bytes.
//!
//! Nada se toca sin comprobar antes que el código sea exactamente el que se espera.

use std::fmt;
use std::io;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_FREE, MEM_RESERVE, MEMORY_BASIC_INFORMATION, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_READWRITE, VirtualAlloc,
    VirtualProtect, VirtualQuery,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

/// Los registros al momento del enganche: primero los cuatro argumentos, después los otros que una función
/// puede pisar. `ret` es el lugar mismo de la pila donde está la dirección de vuelta: los argumentos que van
/// por la pila están a partir de ahí, y si se lo cambia, la función vuelve a otro lado.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct Regs {
    pub rcx: u64,
    pub rdx: u64,
    pub r8: u64,
    pub r9: u64,
    pub rax: u64,
    pub r10: u64,
    pub r11: u64,
    pub flags: u64,
    pub ret: u64,
}

/// Lo que corre antes: recibe los registros guardados.
pub type Before = unsafe extern "C" fn(*mut Regs);
/// Lo que corre a la vuelta: recibe el resultado (`rax`) y el lugar donde dejar la dirección de vuelta real.
pub type After = unsafe extern "C" fn(u64, *mut u64);

/// Por qué no se pudo enganchar.
#[derive(Debug)]
pub enum Fail {
    /// En `at` hay otro código (los primeros bytes que hay).
    Different { at: usize, found: Vec<u8> },
    /// No quedó memoria libre a menos de 2 GB de `at`.
    NoRoom { at: usize },
    /// Windows no dejó escribir.
    Windows(io::Error),
}

impl fmt::Display for Fail {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Different { at, found } => write!(f, "en {at:#x} hay otro código: {found:02x?}"),
            Self::NoRoom { at } => write!(f, "no hay memoria libre cerca de {at:#x}"),
            Self::Windows(e) => write!(f, "Windows no dejó: {e}"),
        }
    }
}

type Result<T> = std::result::Result<T, Fail>;

/// Un `call` o `jmp` de 5 bytes.
const NEAR_LEN: usize = 5;
const CALL: u8 = 0xe8;
const JMP: u8 = 0xe9;

/// Los 4 bytes de un salto de 5 que está en `from` y va a `to`.
fn distance(from: usize, to: usize) -> Option<[u8; 4]> {
    let jump = (to as i64).wrapping_sub(from as i64 + NEAR_LEN as i64);
    i32::try_from(jump).ok().map(i32::to_le_bytes)
}

/// Código máquina que se va armando.
#[derive(Default)]
struct Bridge(Vec<u8>);

impl Bridge {
    fn put(&mut self, bytes: &[u8]) -> &mut Self {
        self.0.extend_from_slice(bytes);
        self
    }

    /// `movups [rsp+at], xmmN` (guardar) o al revés.
    fn xmm(&mut self, n: u8, at: u8, save: bool) -> &mut Self {
        self.put(&[0x0f, if save { 0x11 } else { 0x10 }, 0x44 | n << 3, 0x24, at])
    }

    /// `mov rax, what` / `call rax`.
    fn call(&mut self, what: usize) -> &mut Self {
        self.put(&[0x48, 0xb8]).put(&what.to_le_bytes()).put(&[0xff, 0xd0])
    }

    /// `jmp [rip]` y la dirección: llega a cualquier lado sin usar registros.
    fn go(&mut self, to: usize) -> &mut Self {
        self.put(&[0xff, 0x25, 0, 0, 0, 0]).put(&to.to_le_bytes())
    }
}

/// El puente que corre `before`, después `moved` (las instrucciones que tapó el salto) y sigue en `then`.
fn before_bridge(before: usize, moved: &[u8], then: usize) -> Vec<u8> {
    let mut b = Bridge::default();
    // Los registros, en el orden de `Regs` de atrás para adelante (la vuelta ya está en la pila).
    b.put(&[0x9c]); // pushfq
    b.put(&[0x41, 0x53, 0x41, 0x52, 0x50]); // push r11, r10, rax
    b.put(&[0x41, 0x51, 0x41, 0x50, 0x52, 0x51]); // push r9, r8, rdx, rcx
    // La pila alineada a 16 venga como venga, con el lugar de los argumentos y de xmm0 a xmm5.
    b.put(&[0x55, 0x48, 0x89, 0xe5]); // push rbp / mov rbp, rsp
    b.put(&[0x48, 0x83, 0xe4, 0xf0]); // and rsp, -16
    b.put(&[0x48, 0x81, 0xec, 0x80, 0, 0, 0]); // sub rsp, 0x80
    for n in 0..6 {
        b.xmm(n, 0x20 + n * 0x10, true);
    }
    b.put(&[0xfc]); // cld
    b.put(&[0x48, 0x8d, 0x4d, 0x08]); // lea rcx, [rbp+8]: los `Regs`
    b.call(before);
    for n in 0..6 {
        b.xmm(n, 0x20 + n * 0x10, false);
    }
    b.put(&[0x48, 0x89, 0xec, 0x5d]); // mov rsp, rbp / pop rbp
    b.put(&[0x59, 0x5a, 0x41, 0x58, 0x41, 0x59]); // pop rcx, rdx, r8, r9
    b.put(&[0x58, 0x41, 0x5a, 0x41, 0x5b]); // pop rax, r10, r11
    b.put(&[0x9d]); // popfq
    b.put(moved).go(then);
    b.0
}

/// El puente al que vuelve una función a la que se le cambió la vuelta: corre `after` sin perder el
/// resultado (`rax` o `xmm0`) y sale por donde `after` haya dicho.
fn after_bridge(after: usize) -> Vec<u8> {
    let mut b = Bridge::default();
    b.put(&[0x50, 0x50]); // push rax (el lugar de la vuelta) / push rax (el resultado)
    b.put(&[0x48, 0x83, 0xec, 0x40]); // sub rsp, 0x40
    b.xmm(0, 0x20, true);
    b.put(&[0x48, 0x89, 0xc1]); // mov rcx, rax
    b.put(&[0x48, 0x8d, 0x54, 0x24, 0x48]); // lea rdx, [rsp+0x48]
    b.call(after);
    b.xmm(0, 0x20, false);
    b.put(&[0x48, 0x83, 0xc4, 0x40, 0x58, 0xc3]); // add rsp, 0x40 / pop rax / ret
    b.0
}

/// Windows reparte la memoria de a 64 KB.
const STEP: usize = 0x1_0000;
/// Hasta dónde se busca lugar: 1,75 GB, para que el salto llegue con margen.
const REACH: usize = 0x7000_0000;

/// Qué hay en `at`: si está libre, dónde empieza lo reservado y dónde termina ese tramo.
fn region(at: usize) -> Option<(bool, usize, usize)> {
    let mut info = MEMORY_BASIC_INFORMATION::default();
    // SAFETY: solo pregunta; el lugar es nuestro y con su largo.
    let got = unsafe { VirtualQuery(at as *const _, &mut info, size_of::<MEMORY_BASIC_INFORMATION>()) };
    (got != 0).then(|| (info.State == MEM_FREE, info.AllocationBase as usize, info.BaseAddress as usize + info.RegionSize))
}

fn reserve(at: usize, len: usize) -> Option<usize> {
    // SAFETY: memoria nueva; si el lugar no está libre, Windows lo dice y no pasa nada.
    let got = unsafe { VirtualAlloc(at as *const _, len, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) };
    (!got.is_null()).then_some(got as usize)
}

/// Memoria nueva lo más cerca posible de `of`: primero para abajo, después para arriba.
fn reserve_near(of: usize, len: usize) -> Option<usize> {
    let home = of & !(STEP - 1);
    let mut at = home;
    while at > STEP && of - at < REACH {
        at -= STEP;
        let (free, owner, end) = region(at)?;
        if !free {
            at = owner & !(STEP - 1);
        } else if end - at >= len {
            if let Some(got) = reserve(at, len) {
                return Some(got);
            }
        }
    }
    let mut at = home;
    while at - home < REACH {
        let (free, _, end) = region(at)?;
        if free && end - at >= len {
            if let Some(got) = reserve(at, len) {
                return Some(got);
            }
        }
        at = if free { at + STEP } else { end.next_multiple_of(STEP) };
    }
    None
}

/// Deja `code` en memoria nueva, ya ejecutable (y sin permiso de escritura).
fn place(code: &[u8], near: Option<usize>) -> Result<usize> {
    let at = match near {
        Some(of) => reserve_near(of, code.len()).ok_or(Fail::NoRoom { at: of })?,
        None => reserve(0, code.len()).ok_or_else(|| Fail::Windows(io::Error::last_os_error()))?,
    };
    let mut was = 0;
    // SAFETY: memoria recién reservada, del largo del código, que nadie más conoce todavía.
    unsafe {
        std::ptr::copy_nonoverlapping(code.as_ptr(), at as *mut u8, code.len());
        if VirtualProtect(at as *const _, code.len(), PAGE_EXECUTE_READ, &mut was) == 0 {
            return Err(Fail::Windows(io::Error::last_os_error()));
        }
        FlushInstructionCache(GetCurrentProcess(), at as *const _, code.len());
    }
    Ok(at)
}

/// Los `len` bytes de código que hay en `at`.
///
/// # Safety
/// `at` es código cargado, de por lo menos `len` bytes.
unsafe fn code_at<'a>(at: usize, len: usize) -> &'a [u8] {
    // SAFETY: lo promete quien llama.
    unsafe { std::slice::from_raw_parts(at as *const u8, len) }
}

/// # Safety
/// `at` es código cargado que ningún hilo está corriendo.
unsafe fn overwrite(at: usize, new: &[u8]) -> Result<()> {
    let mut was = 0;
    // SAFETY: lo promete quien llama; los permisos vuelven a como estaban.
    unsafe {
        if VirtualProtect(at as *const _, new.len(), PAGE_EXECUTE_READWRITE, &mut was) == 0 {
            return Err(Fail::Windows(io::Error::last_os_error()));
        }
        std::ptr::copy_nonoverlapping(new.as_ptr(), at as *mut u8, new.len());
        VirtualProtect(at as *const _, new.len(), was, &mut was);
        FlushInstructionCache(GetCurrentProcess(), at as *const _, new.len());
    }
    Ok(())
}

/// Si `code`, que está en `site`, es una llamada a `target`.
pub fn is_call_to(code: &[u8], site: usize, target: usize) -> bool {
    code.len() >= NEAR_LEN && code[0] == CALL && distance(site, target).is_some_and(|d| code[1..NEAR_LEN] == d)
}

/// Cambia la llamada a `target` que está en `site`: ahora corre `before` y después `target`.
///
/// # Safety
/// `site` es código cargado que ningún hilo está corriendo.
pub unsafe fn redirect_call(site: usize, target: usize, before: Before) -> Result<()> {
    // SAFETY: lo promete quien llama.
    let found = unsafe { code_at(site, NEAR_LEN) };
    if !is_call_to(found, site, target) {
        return Err(Fail::Different { at: site, found: found.to_vec() });
    }
    let bridge = place(&before_bridge(before as usize, &[], target), Some(site))?;
    let jump = distance(site, bridge).ok_or(Fail::NoRoom { at: site })?;
    // SAFETY: como arriba; solo cambia a dónde va la llamada.
    unsafe { overwrite(site + 1, &jump) }
}

/// Engancha la función que empieza en `entry`: corre `before` y después la función entera. `prologue` son
/// sus primeras instrucciones, enteras, de 5 bytes o más y que den igual en cualquier lugar (se mudan).
///
/// # Safety
/// `entry` es código cargado que ningún hilo está corriendo, y nada salta al medio del `prologue`.
pub unsafe fn hook_entry(entry: usize, prologue: &[u8], before: Before) -> Result<()> {
    // SAFETY: lo promete quien llama.
    let found = unsafe { code_at(entry, prologue.len()) };
    if found != prologue || prologue.len() < NEAR_LEN {
        return Err(Fail::Different { at: entry, found: found.to_vec() });
    }
    let bridge = place(&before_bridge(before as usize, prologue, entry + prologue.len()), Some(entry))?;
    let jump = distance(entry, bridge).ok_or(Fail::NoRoom { at: entry })?;
    let mut new = vec![0xcc; prologue.len()];
    new[0] = JMP;
    new[1..NEAR_LEN].copy_from_slice(&jump);
    // SAFETY: como arriba.
    unsafe { overwrite(entry, &new) }
}

/// A dónde mandar a volver una función (en `Regs::ret`) para que corra `after`. Hay uno por rutina.
pub fn after_stub(after: After) -> Result<usize> {
    static MADE: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());
    let mut made = MADE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((_, stub)) = made.iter().find(|(of, _)| *of == after as usize) {
        return Ok(*stub);
    }
    let stub = place(&after_bridge(after as usize), None)?;
    made.push((after as usize, stub));
    Ok(stub)
}

/// Una función que un módulo le pide a otro: el lugar de su tabla de importación donde está la dirección.
pub struct Import(&'static AtomicUsize);

impl Import {
    /// Busca la función `name` de `dll` en las importaciones del módulo cargado en `module`.
    ///
    /// # Safety
    /// `module` es la base de un módulo de 64 bits cargado, que no se descarga.
    pub unsafe fn find(module: usize, dll: &str, name: &str) -> Option<Self> {
        /// La tabla de importación en el encabezado opcional, y cuánto ocupa cada módulo en ella.
        const DIRECTORY: usize = 24 + 112 + 8;
        const ENTRY: usize = 20;
        // SAFETY: lo promete quien llama: todo sale de los encabezados y las tablas del módulo.
        unsafe {
            let long = |at: usize| ((module + at) as *const u32).read_unaligned() as usize;
            let text = |at: usize| std::ffi::CStr::from_ptr((module + at) as *const _).to_bytes();
            let (headers, table) = (long(0x3c), long(long(0x3c) + DIRECTORY));
            if text(0).get(..2) != Some(b"MZ") || long(headers) != 0x4550 || table == 0 {
                return None;
            }
            let mut modules = (0..).map(|n| table + n * ENTRY).take_while(|&m| long(m + 12) != 0);
            let found = modules.find(|&m| text(long(m + 12)).eq_ignore_ascii_case(dll.as_bytes()))?;
            let (names, slots) = (long(found), long(found + 16));
            if names == 0 {
                return None;
            }
            let wanted = |n: &usize| {
                let id = ((module + names + n * 8) as *const u64).read_unaligned();
                // El bit alto es una función pedida por número.
                id >> 63 == 0 && text(id as usize + 2) == name.as_bytes()
            };
            let mut all = (0..).take_while(|n| ((module + names + n * 8) as *const u64).read_unaligned() != 0);
            let n = all.find(wanted)?;
            Some(Self(AtomicUsize::from_ptr((module + slots + n * 8) as *mut usize)))
        }
    }

    /// A dónde va ahora.
    pub fn target(&self) -> usize {
        self.0.load(Ordering::Acquire)
    }

    /// Cambia a dónde va.
    ///
    /// # Safety
    /// `to` es una función con la misma firma, que vive lo que el proceso.
    pub unsafe fn redirect(&self, to: usize) -> Result<()> {
        let (at, mut was) = (self.0.as_ptr().cast(), 0);
        // SAFETY: un lugar de la tabla del módulo; los permisos vuelven a como estaban.
        unsafe {
            if VirtualProtect(at, size_of::<usize>(), PAGE_READWRITE, &mut was) == 0 {
                return Err(Fail::Windows(io::Error::last_os_error()));
            }
            self.0.store(to, Ordering::Release);
            VirtualProtect(at, size_of::<usize>(), was, &mut was);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// `a + 2b + 3c + 4d + 5e`; `e` va por la pila. Empieza con 3 `push` de un byte y un `sub rsp` de 4.
    const SUM: [u8; 45] = [
        0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20, // push rsi, rdi, rbx / sub rsp, 0x20
        0x48, 0x8d, 0x04, 0x51, // lea rax, [rcx+rdx*2]
        0x4f, 0x8d, 0x04, 0x40, // lea r8, [r8+r8*2]
        0x4c, 0x01, 0xc0, // add rax, r8
        0x4a, 0x8d, 0x04, 0x88, // lea rax, [rax+r9*4]
        0x48, 0x8b, 0x54, 0x24, 0x60, // mov rdx, [rsp+0x60]
        0x48, 0x8d, 0x14, 0x92, // lea rdx, [rdx+rdx*4]
        0x48, 0x01, 0xd0, // add rax, rdx
        0x48, 0x83, 0xc4, 0x20, 0x5b, 0x5f, 0x5e, 0xc3, // add rsp, 0x20 / pop rbx, rdi, rsi / ret
        0xcc, 0xcc, 0xcc,
    ];
    /// `x - y`, con coma flotante: los argumentos y el resultado van por xmm. Empieza con 5 `nop`.
    const MINUS: [u8; 10] = [0x90, 0x90, 0x90, 0x90, 0x90, 0xf2, 0x0f, 0x5c, 0xc1, 0xc3];
    type Sum = extern "C" fn(u64, u64, u64, u64, u64) -> u64;
    type Minus = extern "C" fn(f64, f64) -> f64;

    thread_local! {
        static SEEN: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
        static BACK: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
    }
    fn seen() -> Vec<u64> {
        SEEN.with(|s| std::mem::take(&mut *s.borrow_mut()))
    }
    /// Ensucia lo que una rutina cualquiera puede ensuciar.
    fn spoil() {
        // SAFETY: registros que la convención de Windows deja pisar, declarados.
        unsafe {
            std::arch::asm!("xorps xmm0, xmm0", "xorps xmm1, xmm1", "movups xmm2, xmm0", "movups xmm3, xmm0", "xorps xmm4, xmm4", "xorps xmm5, xmm5",
                "mov r10, -1", "mov r11, -1", "stc",
                out("xmm0") _, out("xmm1") _, out("xmm2") _, out("xmm3") _, out("xmm4") _, out("xmm5") _, out("r10") _, out("r11") _);
        }
    }
    unsafe extern "C" fn look(regs: *mut Regs) {
        // SAFETY: los registros del puente; el quinto argumento está 0x28 arriba de la vuelta.
        unsafe {
            let fifth = *((&raw const (*regs).ret) as *const u64).add(5);
            SEEN.with(|s| s.borrow_mut().extend([(*regs).rcx, (*regs).rdx, (*regs).r8, (*regs).r9, fifth]));
        }
        spoil();
    }
    unsafe extern "C" fn change(regs: *mut Regs) {
        // SAFETY: los registros del puente.
        unsafe {
            (*regs).rcx += 1000;
            (*regs).r9 = 0;
        }
        spoil();
    }
    unsafe extern "C" fn take_return(regs: *mut Regs) {
        let stub = after_stub(returned).unwrap();
        // SAFETY: los registros del puente.
        unsafe {
            BACK.with(|b| b.borrow_mut().push((*regs).ret));
            (*regs).ret = stub as u64;
        }
        spoil();
    }
    unsafe extern "C" fn returned(result: u64, slot: *mut u64) {
        // La pila tiene que llegar alineada: si no, esto se cae.
        #[repr(align(16))]
        struct Aligned(#[allow(dead_code)] [u8; 16]);
        let here = Aligned([1; 16]);
        assert_eq!((&raw const here) as usize % 16, 0);
        SEEN.with(|s| s.borrow_mut().push(result));
        // SAFETY: el lugar que da el puente.
        unsafe { *slot = BACK.with(|b| b.borrow_mut().pop()).unwrap() };
        spoil();
    }

    #[test]
    fn antes_de_una_funcion() {
        let at = place(&SUM, None).unwrap();
        // SAFETY: el código de arriba, con esa firma.
        let f: Sum = unsafe { std::mem::transmute(at) };
        assert_eq!(f(1, 2, 3, 4, 5), 55);
        // SAFETY: nadie más corre ese código; 7 bytes son 4 instrucciones enteras.
        unsafe { hook_entry(at, &SUM[..7], look) }.unwrap();
        for _ in 0..3 {
            assert_eq!(f(1, 2, 3, 4, 5), 55);
            assert_eq!(seen(), [1, 2, 3, 4, 5]);
        }
        // Ya no empieza igual: no se engancha dos veces ni se rompe lo que hay.
        // SAFETY: como arriba.
        assert!(matches!(unsafe { hook_entry(at, &SUM[..7], look) }, Err(Fail::Different { .. })));
        assert_eq!((f(1, 2, 3, 4, 5), seen().len()), (55, 5));
    }

    #[test]
    fn cambia_los_argumentos() {
        let at = place(&SUM, None).unwrap();
        // SAFETY: como en la otra prueba.
        let f: Sum = unsafe { std::mem::transmute(at) };
        // SAFETY: como en la otra prueba.
        unsafe { hook_entry(at, &SUM[..7], change) }.unwrap();
        assert_eq!(f(1, 2, 3, 4, 5), 55 + 1000 - 16);
    }

    #[test]
    fn a_la_vuelta() {
        let at = place(&SUM, None).unwrap();
        // SAFETY: como en la otra prueba.
        let f: Sum = unsafe { std::mem::transmute(at) };
        // SAFETY: como en la otra prueba.
        unsafe { hook_entry(at, &SUM[..7], take_return) }.unwrap();
        for k in 0..100 {
            assert_eq!(f(k, 2, 3, 4, 5), 54 + k);
            assert_eq!(seen(), [54 + k]);
        }
        assert_eq!(after_stub(returned).unwrap(), after_stub(returned).unwrap());
    }

    #[test]
    fn no_pierde_los_decimales() {
        for before in [look as Before, take_return as Before] {
            let at = place(&MINUS, None).unwrap();
            // SAFETY: el código de arriba, con esa firma.
            let f: Minus = unsafe { std::mem::transmute(at) };
            // SAFETY: nadie más corre ese código; son 5 `nop`.
            unsafe { hook_entry(at, &MINUS[..5], before) }.unwrap();
            assert_eq!(f(10.5, 0.25), 10.25);
            seen();
        }
    }

    #[test]
    fn una_llamada_puntual() {
        // Una función que llama a otra: sub rsp, 0x38 / mov rax, [rsp+0x60] / mov [rsp+0x20], rax / call / add / ret.
        let target = place(&SUM, None).unwrap();
        let caller = reserve_near(target, 64).unwrap();
        let mut code = vec![0x48, 0x83, 0xec, 0x38, 0x48, 0x8b, 0x44, 0x24, 0x60, 0x48, 0x89, 0x44, 0x24, 0x20, CALL];
        let site = caller + code.len() - 1;
        code.extend(distance(site, target).unwrap());
        code.extend([0x48, 0x83, 0xc4, 0x38, 0xc3]);
        // SAFETY: memoria propia recién reservada.
        unsafe { overwrite(caller, &code) }.unwrap();
        let mut was = 0;
        // SAFETY: como arriba.
        assert!(unsafe { VirtualProtect(caller as *const _, 64, PAGE_EXECUTE_READ, &mut was) } != 0);
        // SAFETY: el código de arriba, con esa firma.
        let (f, direct): (Sum, Sum) = unsafe { (std::mem::transmute(caller), std::mem::transmute(target)) };
        assert_eq!(f(1, 2, 3, 4, 5), 55);
        // SAFETY: nadie más corre ese código.
        assert!(is_call_to(unsafe { code_at(site, 5) }, site, target));
        // SAFETY: como arriba.
        assert!(matches!(unsafe { redirect_call(site, target + 1, look) }, Err(Fail::Different { .. })));
        // SAFETY: como arriba.
        unsafe { redirect_call(site, target, look) }.unwrap();
        assert_eq!((f(1, 2, 3, 4, 5), seen()), (55, vec![1, 2, 3, 4, 5]));
        // Las otras llamadas a la misma función siguen igual.
        assert_eq!((direct(1, 2, 3, 4, 5), seen()), (55, vec![]));
    }

    #[test]
    fn en_varios_hilos() {
        let at = place(&SUM, None).unwrap();
        // SAFETY: como en las otras pruebas.
        unsafe { hook_entry(at, &SUM[..7], take_return) }.unwrap();
        let threads: Vec<_> = (0..8)
            .map(|t| {
                std::thread::spawn(move || {
                    // SAFETY: como en las otras pruebas.
                    let f: Sum = unsafe { std::mem::transmute(at) };
                    for k in 0..20_000 {
                        assert_eq!(f(t * k, 2, 3, 4, 5), 54 + t * k);
                        assert_eq!(seen(), [54 + t * k]);
                    }
                })
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }
    }

    #[test]
    fn el_puente_queda_a_mano() {
        let of = place(&SUM, None).unwrap();
        for _ in 0..40 {
            let at = reserve_near(of, 300).unwrap();
            assert!(of.abs_diff(at) < REACH + STEP && at % STEP == 0);
        }
    }
}
