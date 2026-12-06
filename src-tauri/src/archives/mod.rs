//! Descompresión segura (zip-slip, enlaces) de lo que traen las descargas:
//! zip, tar(.gz/.bz2/.xz), gz/bz2/xz sueltos, 7z y RAR multivolumen (estos dos, con
//! 7-Zip como programa aparte cuando hace falta).

mod compressed;
mod detect;
mod errors;
mod merge;
mod rar;
mod seven_zip;
mod sevenz;
mod tarball;
#[cfg(test)]
mod tests;
mod unpack;
mod zipfile;

pub use detect::{is_archive_path, is_archive_set_path};
pub use errors::is_incomplete;
pub use unpack::unpack_completed;

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
