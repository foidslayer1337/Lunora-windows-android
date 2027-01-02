//! Polish and English texts of the interface. Both stand next to each other in the code, so neither can go missing.

/// The same text in Polish and in English, for places that keep it while the language may change.
pub type Text = (&'static str, &'static str);

#[cfg(not(test))]
mod state {
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    static ENGLISH: AtomicBool = AtomicBool::new(false);
    pub fn get() -> bool {
        ENGLISH.load(Relaxed)
    }
    pub fn set(on: bool) {
        ENGLISH.store(on, Relaxed);
    }
}

/// Tests run side by side, so each thread has its own language.
#[cfg(test)]
mod state {
    use std::cell::{Cell, RefCell};
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::Mutex;
    /// Polish texts from threads where nobody chose a language, such as the ones for the network and the sound.
    pub static HELPERS: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
    thread_local! {
        static ENGLISH: Cell<bool> = const { Cell::new(false) };
        static CHOSEN: Cell<bool> = const { Cell::new(false) };
        /// Polish texts asked for so far, with their translations.
        pub static USED: RefCell<BTreeMap<String, String>> = const { RefCell::new(BTreeMap::new()) };
    }
    pub fn get() -> bool {
        ENGLISH.get()
    }
    pub fn set(on: bool) {
        ENGLISH.set(on);
        CHOSEN.set(true);
    }
    pub fn made(text: String) -> String {
        if !CHOSEN.get() {
            HELPERS.lock().unwrap_or_else(|e| e.into_inner()).insert(text.clone());
        }
        text
    }
}

pub fn english() -> bool {
    state::get()
}

/// `pl`, `en`, or anything else for the language of the system.
pub fn choose(code: &str) {
    state::set(match code {
        "pl" => false,
        "en" => true,
        _ => !is_polish(&crate::platform::language()),
    });
}

/// The system language as `pl`, `pl_PL.UTF-8` or `pl-PL`.
fn is_polish(code: &str) -> bool {
    code.split(['_', '-', '.', '@']).next().is_some_and(|c| c.eq_ignore_ascii_case("pl"))
}

pub fn tr<'a>(polish: &'a str, english: &'a str) -> &'a str {
    #[cfg(test)]
    state::USED.with_borrow_mut(|used| used.insert(state::made(polish.to_owned()), english.to_owned()));
    if self::english() { english } else { polish }
}

pub fn show(text: Text) -> &'static str {
    tr(text.0, text.1)
}

#[cfg(test)]
pub use state::made;
#[cfg(not(test))]
pub fn made(text: String) -> String {
    text
}

/// `format!` with a Polish and an English pattern.
macro_rules! trf {
    ($polish:literal, $english:literal $(, $value:expr)* $(,)?) => {
        if $crate::language::english() { format!($english $(, $value)*) } else { $crate::language::made(format!($polish $(, $value)*)) }
    };
}

/// Whether a text on an English page should have been translated. In the program all threads share one language.
/// In tests only this thread is in English, so a message from a helper thread rightly comes in Polish.
#[cfg(test)]
pub fn left_in_polish(text: &str) -> bool {
    match state::USED.with_borrow(|used| used.get(text).cloned()) {
        Some(english) => english != text,
        None => text.contains(|c| "ąćęłńóśźżĄĆĘŁŃÓŚŹŻ„".contains(c)) && !state::HELPERS.lock().unwrap_or_else(|e| e.into_inner()).contains(text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_of_the_system() {
        for code in ["pl", "pl_PL.UTF-8", "pl-PL", "PL"] {
            assert!(is_polish(code), "{code}");
        }
        for code in ["", "C", "C.UTF-8", "en_US.UTF-8", "plt_MG", "de"] {
            assert!(!is_polish(code), "{code}");
        }
        choose("en");
        let n = 2;
        assert_eq!((tr("Tak", "Yes"), trf!("{n} dni", "{n} days")), ("Yes", "2 days".to_owned()));
        choose("pl");
        assert_eq!(show(("Tak", "Yes")), "Tak");
    }
}
