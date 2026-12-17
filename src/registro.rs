//! El registro: `delights-boys.log`, al lado del .dll. Se empieza de nuevo en cada partida.

use std::fmt::{Debug, Write as _};
use std::fs::{File, OpenOptions};
use std::io::Write as _;
use std::path::Path;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use tracing::field::{Field, Visit};
use tracing::{Event, Level, Metadata, Subscriber, span};

/// Avisos de `personajes` que salen por cualquier personaje del juego: acá no se anotan.
const NOISE: [&str; 3] = ["personajes: entrada de pedido", "personajes: pedido aplicado", "personajes: le cambió la ropa"];

struct FileLog(Mutex<File>);

#[derive(Default)]
struct Line {
    message: String,
    fields: String,
}

impl Visit for Line {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        let _ = match field.name() {
            "message" => write!(self.message, "{value:?}"),
            name => write!(self.fields, " {name}={value:?}"),
        };
    }
}

impl Subscriber for FileLog {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        *metadata.level() <= Level::INFO
    }
    fn new_span(&self, _: &span::Attributes<'_>) -> span::Id {
        span::Id::from_u64(1)
    }
    fn record(&self, _: &span::Id, _: &span::Record<'_>) {}
    fn record_follows_from(&self, _: &span::Id, _: &span::Id) {}
    fn event(&self, event: &Event<'_>) {
        let mut line = Line::default();
        event.record(&mut line);
        if NOISE.iter().any(|n| line.message.starts_with(n)) {
            return;
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let s = now.as_secs() % 86_400;
        let text = format!(
            "{:02}:{:02}:{:02}.{:03} {} {}{}\n",
            s / 3600,
            s / 60 % 60,
            s % 60,
            now.subsec_millis(),
            event.metadata().level(),
            line.message,
            line.fields
        );
        if let Ok(mut file) = self.0.lock() {
            let _ = file.write_all(text.as_bytes());
        }
    }
    fn enter(&self, _: &span::Id) {}
    fn exit(&self, _: &span::Id) {}
}

/// Vacía el archivo y manda ahí los avisos. Sin permiso para escribir, el mod anda igual, sin registro.
pub fn start(path: &Path) {
    let file = File::create(path).and_then(|_| OpenOptions::new().append(true).open(path));
    if let Ok(file) = file {
        let _ = tracing::subscriber::set_global_default(FileLog(Mutex::new(file)));
    }
}
