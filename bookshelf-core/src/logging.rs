use log::{Level, LevelFilter, Log, Metadata, Record};

struct Stderr;

impl Log for Stderr {
    fn enabled(&self, metadata: &Metadata) -> bool {
        shown(metadata.target(), metadata.level())
    }

    fn log(&self, record: &Record) {
        if self.enabled(record.metadata()) {
            eprintln!("[bookshelf] {}", record.args());
        }
    }

    fn flush(&self) {}
}

fn shown(target: &str, level: Level) -> bool {
    level <= Level::Info && target.starts_with("bookshelf")
}

pub fn log_to_stderr() {
    if log::set_logger(&Stderr).is_ok() {
        log::set_max_level(LevelFilter::Info);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_own_messages_are_printed() {
        assert!(shown("bookshelf_core::service", Level::Warn));
        assert!(shown("bookshelf_core::backup", Level::Info));
        assert!(!shown("bookshelf_core::service", Level::Debug));
        assert!(!shown("reqwest::connect", Level::Warn));
        assert!(!shown("rustls::client", Level::Info));
    }
}
