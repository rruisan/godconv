//! Verificación exacta de un torrent en disco y su reparación.
//!
//! librqbit, al reanudar con `fastresume`, solo vuelve a comprobar una pieza por archivo
//! y una muestra aleatoria del resto: un archivo dañado en disco (cortes de luz, archivos
//! movidos o recreados) puede quedar como "completo" para siempre. Aquí se vuelven a
//! leer **todas** las piezas elegidas y se comparan con los SHA-1 del `.torrent`.
//!
//! Para reparar, el torrent se quita de la sesión (eso borra su mapa de piezas guardado,
//! no los archivos) y se vuelve a añadir con la misma carpeta y selección: el motor
//! comprueba entonces cada pieza desde cero y baja solo las que no cuadran.

use std::path::{Path, PathBuf};

use librqbit::api::Api;
use librqbit::AddTorrent;

use crate::downloads::torrent::add::torrent_add_opts;
use crate::downloads::torrent::layout::hide_extra_files;
use crate::downloads::torrent::queries::reload_torrent_item;
use crate::downloads::torrent::selective_storage::SPILL_DIR;
use crate::downloads::torrent::session::torrent_id;
use crate::integrity::{PieceFile, PieceLayout, PieceSource};

/// Mapa de piezas del torrent y las piezas de los archivos elegidos.
pub(crate) struct TorrentPieces {
    pub layout: PieceLayout,
    pub pieces: Vec<u32>,
    pub output_dir: PathBuf,
}

fn source_for(
    output: &Path,
    index: usize,
    relative: &Path,
    selected: bool,
    padding: bool,
) -> PieceSource {
    if padding {
        return PieceSource::Zeros;
    }
    let real = output.join(relative);
    // Los no elegidos se apartan a `.godconv/spill/<índice>` (ver `selective_storage`).
    let spilled = output.join(SPILL_DIR).join("spill").join(index.to_string());
    let candidates = if selected {
        [real, spilled]
    } else {
        [spilled, real]
    };
    candidates
        .into_iter()
        .find(|p| p.is_file())
        .map(PieceSource::Disk)
        .unwrap_or(PieceSource::Missing)
}

pub(crate) fn torrent_pieces(api: &Api, engine_id: u32) -> Result<TorrentPieces, String> {
    let handle = api.mgr_handle(torrent_id(engine_id)).map_err(|e| {
        tr!(
            "No encuentro el torrent: {e}",
            "Can't find the torrent: {e}"
        )
    })?;
    let output = handle.output_folder().to_path_buf();
    let only = handle.only_files();
    let selected = |i: usize| only.as_ref().is_none_or(|list| list.contains(&i));
    let (layout, chosen) = handle
        .with_metadata(|m| {
            let lengths = m.lengths();
            let hashes: Vec<[u8; 20]> = (0..lengths.total_pieces())
                .map(|i| {
                    let mut out = [0u8; 20];
                    if let Some(hash) = m.info.info().get_hash(i) {
                        out.copy_from_slice(hash);
                    }
                    out
                })
                .collect();
            let mut chosen = Vec::new();
            let files: Vec<PieceFile> = m
                .file_infos
                .iter()
                .enumerate()
                .map(|(i, fi)| {
                    let is_selected = selected(i) && !fi.attrs.padding;
                    if is_selected {
                        chosen.push(i);
                    }
                    PieceFile {
                        name: fi.relative_filename.to_string_lossy().replace('\\', "/"),
                        offset: fi.offset_in_torrent,
                        len: fi.len,
                        source: source_for(
                            &output,
                            i,
                            &fi.relative_filename,
                            selected(i),
                            fi.attrs.padding,
                        ),
                    }
                })
                .collect();
            (
                PieceLayout {
                    piece_len: lengths.default_piece_length() as u64,
                    total_len: lengths.total_length(),
                    hashes,
                    files,
                },
                chosen,
            )
        })
        .map_err(|e| {
            tr!(
                "El torrent aún no tiene sus metadatos: {e}",
                "The torrent doesn't have its metadata yet: {e}"
            )
        })?;
    let pieces = layout.pieces_of_files(&chosen);
    Ok(TorrentPieces {
        layout,
        pieces,
        output_dir: output,
    })
}

/// Bencode mínimo de un `.torrent` a partir del diccionario `info` (para los añadidos
/// por magnet, que no guardan el archivo entero).
fn torrent_from_info(info: &[u8], tracker: Option<&str>) -> Vec<u8> {
    let mut out = b"d".to_vec();
    if let Some(url) = tracker {
        out.extend(format!("8:announce{}:{}", url.len(), url).as_bytes());
    }
    out.extend(b"4:info");
    out.extend(info);
    out.push(b'e');
    out
}

/// Quita el torrent y lo vuelve a añadir para que el motor recompruebe todo y baje lo
/// que esté mal. Devuelve el id nuevo.
pub(crate) async fn repair_torrent(api: &Api, engine_id: u32) -> Result<u32, String> {
    let handle = api.mgr_handle(torrent_id(engine_id)).map_err(|e| {
        tr!(
            "No encuentro el torrent: {e}",
            "Can't find the torrent: {e}"
        )
    })?;
    let output = handle.output_folder().to_string_lossy().into_owned();
    let only = handle.only_files();
    let tracker = handle
        .shared()
        .trackers
        .iter()
        .next()
        .map(|u| u.to_string());
    let bytes = handle
        .with_metadata(|m| {
            if m.torrent_bytes.is_empty() {
                torrent_from_info(&m.info_bytes, tracker.as_deref())
            } else {
                m.torrent_bytes.to_vec()
            }
        })
        .map_err(|e| {
            tr!(
                "El torrent aún no tiene sus metadatos: {e}",
                "The torrent doesn't have its metadata yet: {e}"
            )
        })?;
    drop(handle);
    tracing::warn!(
        engine_id,
        "reparando torrent: se quita y se vuelve a añadir"
    );
    api.api_torrent_action_forget(torrent_id(engine_id))
        .await
        .map_err(|e| {
            tr!(
                "No se pudo quitar el torrent para repararlo: {e}",
                "Couldn't remove the torrent to repair it: {e}"
            )
        })?;
    let mut last_err = String::new();
    for _ in 0..2 {
        match api
            .api_add_torrent(
                AddTorrent::from_bytes(bytes.clone()),
                Some(torrent_add_opts(output.clone(), only.clone(), false, false)),
            )
            .await
        {
            Ok(added) => {
                let id = added
                    .id
                    .or(added.details.id)
                    .and_then(|id| u32::try_from(id).ok())
                    .ok_or_else(|| {
                        tr!(
                            "El motor no devolvió un id de torrent.",
                            "The engine didn't return a torrent id."
                        )
                    })?;
                if let Ok(item) = reload_torrent_item(api, id) {
                    hide_extra_files(&item);
                }
                return Ok(id);
            }
            Err(err) => last_err = err.to_string(),
        }
    }
    Err(tr!(
        "Se quitó el torrent para repararlo pero no se pudo volver a añadir: {last_err}. \
         Añádelo de nuevo a la misma carpeta: se aprovechará lo que ya está bien.",
        "The torrent was removed to repair it but couldn't be added back: {last_err}. \
         Add it again to the same folder: whatever is already fine will be reused."
    ))
}

#[cfg(test)]
mod tests {
    #[test]
    fn builds_a_valid_torrent_dictionary_from_info() {
        let info = b"d6:lengthi3e4:name1:ae";
        let out = super::torrent_from_info(info, Some("udp://t.example:80"));
        assert_eq!(
            out,
            b"d8:announce18:udp://t.example:804:infod6:lengthi3e4:name1:aee".to_vec()
        );
    }
}
