//! Comandos del idioma para la interfaz.

use tauri::AppHandle;

use super::Language;

/// Idioma activo (`es` o `en`), decidido al arrancar.
#[tauri::command]
pub fn i18n_language() -> &'static str {
    super::current().code()
}

/// Cambia el idioma desde la app y lo recuerda para los siguientes arranques.
#[tauri::command]
pub fn i18n_set_language(app: AppHandle, language: String) -> Result<(), String> {
    let chosen = Language::parse(&language).ok_or_else(|| {
        tr!(
            "Idioma desconocido: {language}",
            "Unknown language: {language}"
        )
    })?;
    super::set(chosen);
    super::save(&app, chosen).map_err(|err| {
        tr!(
            "No se pudo guardar el idioma: {err}",
            "Could not save the language: {err}"
        )
    })
}
