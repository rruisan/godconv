//! Idioma de la interfaz (español o inglés), que es también el de los mensajes que el
//! backend le manda.
//!
//! Se decide al arrancar, por este orden:
//! 1. El elegido en el instalador, si se acaba de instalar: el instalador lo deja en
//!    `HKCU\Software\GodConv\Language` (no en las actualizaciones) y la app lo recoge y
//!    lo borra, así que solo cuenta una vez.
//! 2. El último elegido en la app (`language.json` en la carpeta de datos).
//! 3. El idioma de Windows: español si lo es, inglés si no.
//!
//! Los mensajes se escriben en los dos idiomas donde se generan: `tr!("Hola, {name}",
//! "Hello, {name}")` formatea el del idioma activo, y `tr_str!` hace lo mismo con
//! literales sin argumentos y devuelve `&'static str`.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

const FILE: &str = "language.json";

static ENGLISH: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    Es,
    En,
}

impl Language {
    pub fn code(self) -> &'static str {
        match self {
            Language::Es => "es",
            Language::En => "en",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "es" => Some(Language::Es),
            "en" => Some(Language::En),
            _ => None,
        }
    }
}

/// Formatea el mensaje en el idioma activo: `tr!("español {x}", "english {x}")`.
macro_rules! tr {
    ($es:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        if $crate::i18n::is_english() {
            format!($en $(, $arg)*)
        } else {
            format!($es $(, $arg)*)
        }
    };
}

/// Como `tr!` para literales sin argumentos; devuelve `&'static str`.
macro_rules! tr_str {
    ($es:literal, $en:literal $(,)?) => {
        if $crate::i18n::is_english() {
            $en
        } else {
            $es
        }
    };
}

// Después de las macros: los submódulos solo ven las definidas antes.
pub mod commands;

pub fn current() -> Language {
    if is_english() {
        Language::En
    } else {
        Language::Es
    }
}

pub fn is_english() -> bool {
    #[cfg(test)]
    if let Some(english) = tests::OVERRIDE.with(|o| o.get()) {
        return english;
    }
    ENGLISH.load(Ordering::Relaxed)
}

pub fn set(language: Language) {
    ENGLISH.store(language == Language::En, Ordering::Relaxed);
}

#[derive(Default, Serialize, Deserialize)]
struct Saved {
    language: Option<Language>,
}

fn file(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|dir| dir.join(FILE))
}

fn load(app: &AppHandle) -> Saved {
    file(app)
        .and_then(|path| std::fs::read(path).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub(crate) fn save(app: &AppHandle, language: Language) -> std::io::Result<()> {
    let path = file(app)
        .ok_or_else(|| std::io::Error::other(tr_str!("sin carpeta de datos", "no data folder")))?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let json = serde_json::to_vec_pretty(&Saved {
        language: Some(language),
    })?;
    std::fs::write(path, json)
}

/// Decide el idioma al arrancar (ver la doc del módulo).
pub fn init(app: &AppHandle) {
    let language = match take_installer_language() {
        Some(chosen) => {
            if let Err(err) = save(app, chosen) {
                tracing::warn!(%err, "no se pudo guardar el idioma del instalador");
            }
            chosen
        }
        None => load(app).language.unwrap_or_else(system_language),
    };
    set(language);
    tracing::info!(language = language.code(), "idioma de la interfaz");
}

#[cfg(windows)]
const INSTALLER_KEY: windows::core::PCWSTR = windows::core::w!("Software\\GodConv");
#[cfg(windows)]
const INSTALLER_VALUE: windows::core::PCWSTR = windows::core::w!("Language");

/// Lee y borra el idioma que dejó el instalador.
#[cfg(windows)]
fn take_installer_language() -> Option<Language> {
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        RegDeleteKeyValueW, RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ,
    };

    let mut buf = [0u16; 16];
    let mut size = std::mem::size_of_val(&buf) as u32;
    // SAFETY: el búfer y su tamaño en bytes son válidos durante la llamada.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            INSTALLER_KEY,
            INSTALLER_VALUE,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let len = (size as usize / 2).min(buf.len());
    let value = String::from_utf16_lossy(&buf[..len]);
    // SAFETY: claves y nombres son cadenas UTF-16 terminadas en nulo.
    unsafe {
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, INSTALLER_KEY, INSTALLER_VALUE);
    }
    Language::parse(value.trim_end_matches('\0'))
}

#[cfg(not(windows))]
fn take_installer_language() -> Option<Language> {
    None
}

#[cfg(windows)]
fn system_language() -> Language {
    use windows::Win32::Globalization::GetUserDefaultUILanguage;
    const LANG_SPANISH: u16 = 0x0a;
    // SAFETY: sin argumentos ni efectos secundarios.
    let id = unsafe { GetUserDefaultUILanguage() };
    if id & 0x3ff == LANG_SPANISH {
        Language::Es
    } else {
        Language::En
    }
}

#[cfg(not(windows))]
fn system_language() -> Language {
    let lang = std::env::var("LANG").unwrap_or_default();
    if lang.starts_with("es") {
        Language::Es
    } else {
        Language::En
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::cell::Cell;

    thread_local! {
        /// Idioma de los mensajes en el hilo del test, sin tocar el global.
        pub(crate) static OVERRIDE: Cell<Option<bool>> = const { Cell::new(None) };
    }

    /// Pone los mensajes del hilo actual en inglés (cada test corre en su hilo).
    pub(crate) fn english() {
        OVERRIDE.with(|o| o.set(Some(true)));
    }

    #[test]
    fn parse_accepts_known_codes() {
        assert_eq!(Language::parse("es"), Some(Language::Es));
        assert_eq!(Language::parse(" EN "), Some(Language::En));
        assert_eq!(Language::parse("fr"), None);
    }

    #[test]
    fn tr_formats_in_the_active_language() {
        let name = "GodConv";
        assert_eq!(tr!("Hola, {name}", "Hello, {name}"), "Hola, GodConv");
        assert_eq!(tr_str!("Sí", "Yes"), "Sí");
        english();
        assert_eq!(tr!("Hola, {name}", "Hello, {name}"), "Hello, GodConv");
        assert_eq!(tr!("{} de {}", "{} of {}", 1, 2), "1 of 2");
        assert_eq!(tr_str!("Sí", "Yes"), "Yes");
    }
}
