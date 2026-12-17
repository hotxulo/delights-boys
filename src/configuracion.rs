//! La configuración: `delights-boys.ini`, al lado del .dll (si no está, se crea con la de fábrica).
//!
//! `personajes` lee sus opciones de variables de entorno `DELIGHTS_*`; acá se arman desde el .ini. Las que ya
//! estén puestas (por ejemplo, en un .bat) ganan.

use std::collections::BTreeMap;
use std::path::Path;

const FACTORY: &str = include_str!("../delights-boys.ini");

/// Los nombres del .ini y sus piezas (hash, o hash@color).
const ACCESSORIES: [(&str, &str); 10] = [
    ("cadena", "f56a7197"),
    ("cadena2", "afd953d3@06ab1945"),
    ("reloj", "33771162"),
    ("reloj2", "c12ba7d3"),
    ("lentes", "d35b0cbd"),
    // De ver, con marco negro: los cargan los chicos que ya los traen puestos.
    ("anteojos", "8c9a2c93"),
    ("anteojos2", "a90d8b9a"),
    // Estas tres las entiende `personajes` por su nombre.
    ("gorra", "gorra"),
    ("cuerpo", "cuerpo"),
    ("chaleco", "chaleco"),
];
const THONGS: [(&str, &str); 2] = [("rosa", "f7c6df32"), ("amarilla", "f7ee5788")];

/// Los que traen de fábrica la tanga, el cuerpo y los accesorios: van primero para que se carguen al entrar.
const CARRIERS: [&str; 3] = ["babbfdb1:c9754acf", "2ba672c3:d8434bf9", "6def54f7:22d3fd8f"];

/// Lo que el mod usa siempre.
const FIXED: [(&str, &str); 12] = [
    ("DELIGHTS_STRIP_MUJER", "1"),
    ("DELIGHTS_STRIP_CATEGORIA", "1"),
    ("DELIGHTS_STRIP_TIPO", "1"),
    ("DELIGHTS_STRIP_MODELO", "1"),
    ("DELIGHTS_STRIP_JUEGO", "1"),
    ("DELIGHTS_STRIP_DESNUDOS", "0"),
    ("DELIGHTS_STRIP_ESPERA", "12"),
    ("DELIGHTS_DIAG_NATIVOS", "1"),
    ("DELIGHTS_PEDIDO_RESERVA", "0"),
    // Barba, gorras, lentes, auriculares y bandanas propias.
    ("DELIGHTS_STRIP_SACAR", "44d2709f,9925c067,f9cae184,8c8f5410,a228cc57,d49a5421,904bb7ce,aa762282,bcc9a791,b8f8d0ae"),
    // El cuerpo marcado.
    (
        "DELIGHTS_STRIP_CUERPO",
        "2dbd62d3,bec15f6b,ae407e41,bb53d042,3b5365db,dbae3055,f21716c8,41255628,4db43c13,2b7db278,7835c27c,c6c1ef24,2de666db,0c24c77c,128a6180,e3a5b95a,9b2c97b1,39eafc9b,5c732539,07168619,d495c9cc,e3a52d1f,fb971e2e,cc6eb932,effbd5b5,9adb4624,d72ba480",
    ),
    ("DELIGHTS_PERSONAJES", "1"),
];

#[derive(Default)]
struct Parsed {
    enabled: bool,
    vars: BTreeMap<String, String>,
    boys: Vec<(String, String)>,
    warnings: Vec<String>,
}

/// Un hash de 8 cifras hexadecimales.
fn is_hash(s: &str) -> bool {
    s.len() == 8 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Un nombre de la tabla, o el hash directo (con color opcional).
fn piece(table: &[(&str, &str)], name: &str) -> Option<String> {
    if let Some((_, hash)) = table.iter().find(|(n, _)| *n == name) {
        return Some((*hash).to_owned());
    }
    let (hash, color) = name.split_once('@').unwrap_or((name, "00000000"));
    (is_hash(hash) && is_hash(color)).then(|| name.to_owned())
}

fn pieces(table: &[(&str, &str)], value: &str, what: &str, warnings: &mut Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    for name in value.split(',').map(|n| n.trim().to_ascii_lowercase()).filter(|n| !n.is_empty()) {
        match piece(table, &name) {
            Some(p) => out.push(p),
            None => warnings.push(format!("{what}: no se conoce «{name}»")),
        }
    }
    out
}

fn parse(text: &str) -> Parsed {
    let mut p = Parsed { enabled: true, ..Parsed::default() };
    let mut section = String::new();
    for (n, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let line = line.split([';', '#']).next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = name.trim().to_ascii_lowercase();
            continue;
        }
        let (key, value) = line.split_once('=').unwrap_or((line, ""));
        let (key, value) = (key.trim().to_ascii_lowercase(), value.trim());
        let mut put = |name: &str, value: &str| {
            p.vars.insert(name.to_owned(), value.to_owned());
        };
        match (section.as_str(), key.as_str()) {
            ("opciones", "activado") => p.enabled = value != "0",
            ("opciones", "nombres_de_varon") => put("DELIGHTS_STRIP_NOMBRES", if value == "0" { "0" } else { "1" }),
            ("opciones", "registro") => put("DELIGHTS_PERSONAJES_REGISTRO", value),
            ("opciones", "altura_minima") if value.parse::<f32>().is_ok_and(|h| h == 0.0 || (0.8..=1.2).contains(&h)) => {
                put("DELIGHTS_STRIP_ALTURA", value);
            }
            ("opciones", "voz") if value == "0" || is_hash(value) => put("DELIGHTS_STRIP_VOZ", value),
            ("opciones", "tangas") => {
                let list = pieces(&THONGS, value, "tangas", &mut p.warnings);
                if !list.is_empty() {
                    p.vars.insert("DELIGHTS_STRIP_TANGA_FIJA".to_owned(), list.join(","));
                }
            }
            ("chicos", boy) => {
                let good = boy.split_once(':').is_some_and(|(m, l)| is_hash(m) && is_hash(l));
                if !good || p.boys.iter().any(|b| b.0 == boy) {
                    p.warnings.push(format!("línea {}: «{boy}» no es modelo:aspecto o está repetido", n + 1));
                    continue;
                }
                let kit = pieces(&ACCESSORIES, value, boy, &mut p.warnings).join(",");
                p.boys.push((boy.to_owned(), kit));
            }
            ("avanzado", name) if name.starts_with("delights_") => put(&name.to_ascii_uppercase(), value),
            _ => p.warnings.push(format!("línea {}: no se entiende «{line}»", n + 1)),
        }
    }
    // Los que traen la tanga, adelante.
    p.boys.sort_by_key(|b| CARRIERS.iter().position(|c| *c == b.0).unwrap_or(CARRIERS.len()));
    p
}

/// Las variables para `personajes`.
fn variables(p: &Parsed) -> BTreeMap<String, String> {
    let mut vars: BTreeMap<String, String> = FIXED.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect();
    let first = p.boys.iter().filter(|b| CARRIERS.contains(&b.0.as_str())).count();
    let asked: Vec<String> = p
        .boys
        .iter()
        .filter_map(|(b, _)| b.split_once(':'))
        .map(|(model, look)| format!("{model}:?:{look}:ff010404"))
        .collect();
    vars.insert("DELIGHTS_PEDIDO_A".to_owned(), asked.join("/"));
    vars.insert("DELIGHTS_PEDIDO_PRIMEROS".to_owned(), first.to_string());
    vars.insert("DELIGHTS_STRIP_CHICOS".to_owned(), p.boys.iter().map(|(b, kit)| format!("{b}={kit}")).collect::<Vec<_>>().join(";"));
    vars.extend(p.vars.iter().map(|(k, v)| (k.clone(), v.clone())));
    vars
}

/// Lee el .ini y deja puestas las variables. `false` si está apagado.
pub fn apply(ini: &Path, log: &Path) -> bool {
    let text = match std::fs::read(ini) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(_) => {
            if let Err(e) = std::fs::write(ini, FACTORY) {
                tracing::warn!(error = %e, "no se pudo crear delights-boys.ini; va la configuración de fábrica");
            }
            FACTORY.to_owned()
        }
    };
    let mut p = parse(&text);
    for w in &p.warnings {
        tracing::warn!("delights-boys.ini: {w}");
    }
    if p.enabled && p.boys.is_empty() {
        tracing::warn!("delights-boys.ini: no hay ningún chico en la lista; van los de fábrica");
        p.boys = parse(FACTORY).boys;
    }
    if !p.boys.iter().any(|b| CARRIERS.contains(&b.0.as_str())) {
        tracing::warn!("delights-boys.ini: no está ninguno de los que traen la tanga ({}): pueden tardar en cambiarse", CARRIERS.join(", "));
    }
    tracing::info!(chicos = p.boys.len(), "configuración leída");
    let mut vars = variables(&p);
    vars.insert("DELIGHTS_PERSONAJES_ARCHIVO".to_owned(), log.to_string_lossy().into_owned());
    for (name, value) in vars {
        if std::env::var_os(&name).is_none() {
            // SAFETY: estamos en el `DllMain` de la carga de mods: Vodka todavía no arrancó otros hilos
            // que lean el entorno.
            unsafe { std::env::set_var(name, value) };
        }
    }
    p.enabled
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn de_fabrica() {
        let p = parse(FACTORY);
        assert!(p.warnings.is_empty(), "{:?}", p.warnings);
        assert!(p.enabled && p.boys.len() >= 30);
        assert_eq!(CARRIERS.map(str::to_owned).to_vec(), p.boys[..3].iter().map(|b| b.0.clone()).collect::<Vec<_>>());
        let v = variables(&p);
        assert_eq!(v["DELIGHTS_PEDIDO_PRIMEROS"], "3");
        assert_eq!(v["DELIGHTS_STRIP_TANGA_FIJA"], "f7c6df32,f7ee5788");
        assert!(v["DELIGHTS_STRIP_CHICOS"].starts_with("babbfdb1:c9754acf=d35b0cbd,afd953d3@06ab1945,33771162;"));
        assert!(v["DELIGHTS_PEDIDO_A"].starts_with("babbfdb1:?:c9754acf:ff010404/"));
    }

    #[test]
    fn errores_no_cortan() {
        let p = parse("[opciones]\naltura_minima = alto\ntangas = rosa, verde\n[chicos]\nzzz = reloj\n6def54f7:22d3fd8f = reloj, sombrero\n6def54f7:22d3fd8f =\n[avanzado]\nDELIGHTS_STRIP_ESPERA = 5\n");
        assert_eq!(p.warnings.len(), 5, "{:?}", p.warnings);
        assert_eq!(p.boys, vec![("6def54f7:22d3fd8f".to_owned(), "33771162".to_owned())]);
        assert_eq!(variables(&p)["DELIGHTS_STRIP_ESPERA"], "5");
        assert!(!parse("[opciones]\nactivado = 0").enabled);
    }
}
