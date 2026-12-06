use std::time::Duration;

use librqbit::api::{Api, TorrentIdOrHash};
use tokio::io::AsyncReadExt;

use crate::probe;

pub(crate) async fn prefetch_container_header(
    api: &Api,
    engine_id: u32,
    file_index: u32,
    path: &str,
) -> Result<(), String> {
    let mut stream = api
        .api_stream(TorrentIdOrHash::Id(engine_id as usize), file_index as usize)
        .await
        .map_err(|err| format!("{err:#}"))?;
    let mut buf = vec![0u8; 1024 * 1024];
    let read_header = async {
        let mut got = 0usize;
        while got < 32 * 1024 * 1024 {
            if probe::container_header_ready(path) {
                return Ok(());
            }
            let n = stream.read(&mut buf).await.map_err(|err| {
                tr!(
                    "No se pudo leer el inicio del archivo: {err}",
                    "Couldn't read the start of the file: {err}"
                )
            })?;
            if n == 0 {
                break;
            }
            got += n;
            if probe::container_header_ready(path) {
                return Ok(());
            }
        }
        Err(tr!(
            "El inicio del archivo no trae una cabecera legible.",
            "The start of the file has no readable header."
        ))
    };
    match tokio::time::timeout(Duration::from_secs(45), read_header).await {
        Ok(result) => result,
        Err(_) => Err(tr!(
            "Sigo esperando el inicio del archivo para ver las pistas de dentro. Si está en pausa, reanúdalo.",
            "Still waiting for the start of the file to see the tracks inside. If it's paused, resume it."
        )),
    }
}
