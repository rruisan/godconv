//! Integridad de archivos multimedia: comprueba que un vídeo, audio o subtítulo se
//! puede reproducir de principio a fin sin daños, y que un torrent en disco es idéntico
//! al publicado.
//!
//! - `timeline`: marcas de tiempo de todos los paquetes (trozos repetidos, huecos, cortes).
//! - `decode`: decodificación con ffmpeg (errores de imagen y sonido).
//! - `subcheck`: subtítulos de texto y de imagen (PGS).
//! - `pieces`: SHA-1 de cada pieza de un torrent.
//! - `check`: orquesta los pases y arma el informe; `cache` guarda los ya hechos.

pub mod commands;

mod cache;
mod check;
mod decode;
mod model;
mod pieces;
mod process;
mod subcheck;
mod timeline;

pub use cache::init as init_cache;
pub use check::{check_file, compare_duration, CheckOptions};
pub use model::{Depth, FileKind, IntegrityReport, Verdict};
pub use pieces::{check_pieces, PieceFile, PieceLayout, PieceSource};

pub(crate) use cache::forget as forget_cached;
pub(crate) use check::kind_of_path;
