//! Language of everything the Rust side says: replies, tool results, errors,
//! notifications and speech. One process, one language: the Core reads it from
//! `ui.preferences` and the other programs ask the Core.

use std::sync::atomic::{AtomicBool, Ordering};

/// Portuguese until a program sets it, so unit tests are deterministic.
static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn set_english(english: bool) {
    ENGLISH.store(english, Ordering::Relaxed);
}

pub fn is_english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

/// Same code the desktop and `ui.preferences` use: `en` or `pt-BR`.
pub fn set_code(code: &str) {
    set_english(code == "en");
}

/// For a program that has not reached the Core yet: `pt*` in the system locale
/// means Portuguese, anything else English.
pub fn set_from_system() {
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()))
        .unwrap_or_default();
    set_english(!locale.to_lowercase().starts_with("pt"));
}

/// Picks between two values written side by side, Portuguese first.
pub fn tr<T>(portuguese: T, english: T) -> T {
    if is_english() {
        english
    } else {
        portuguese
    }
}

/// `format!` with one template per language, Portuguese first, same arguments.
#[macro_export]
macro_rules! trf {
    ($portuguese:literal, $english:literal $(, $($argument:tt)*)?) => {
        if $crate::is_english() {
            format!($english $(, $($argument)*)?)
        } else {
            format!($portuguese $(, $($argument)*)?)
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_text_of_the_current_language() {
        let count = 2;
        assert_eq!(tr("sim", "yes"), "sim");
        assert_eq!(trf!("{count} de {}", "{count} of {}", 3), "2 de 3");
        set_code("en");
        assert_eq!(tr("sim", "yes"), "yes");
        assert_eq!(trf!("{count} de {}", "{count} of {}", 3), "2 of 3");
        set_code("pt-BR");
        assert!(!is_english());
    }
}
