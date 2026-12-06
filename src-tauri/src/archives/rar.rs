//! RAR (RAR4, RAR5, sólidos y multivolumen `.partN.rar` / `.rNN`) con el 7-Zip que
//! acompaña a la app. 7-Zip encuentra solo los volúmenes siguientes junto al primero.

use crate::archives::seven_zip;
use std::path::Path;

pub(super) fn extract_rar(archive: &Path, temp: &Path) -> Result<(), String> {
    seven_zip::extract(archive, temp, "RAR")
}
