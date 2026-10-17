//! Torrents con librqbit: sesión, alta (con vista previa y selección de archivos),
//! consulta de estado y disposición de los archivos en disco.

pub mod commands;

pub(super) mod add;
pub(super) mod layout;
pub(super) mod mapping;
pub(super) mod prepare;
pub(super) mod queries;
mod selection;
mod selective_storage;
pub(super) mod session;
pub(super) mod source;
pub(super) mod stream;
