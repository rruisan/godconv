use std::net::{Ipv6Addr, SocketAddr};
use std::path::PathBuf;
use std::time::Duration;

use crate::app::AppState;
use librqbit::api::{Api, TorrentIdOrHash};
use librqbit::{
    ConnectionOptions, ListenerMode, ListenerOptions, PeerConnectionOptions, Session,
    SessionOptions, SessionPersistenceConfig,
};

const LISTEN_PORT: u16 = 16881;

pub(crate) async fn require_api(state: &AppState) -> Result<Api, String> {
    let hub = state.downloads.lock().await;
    if let Some(err) = hub.init_error.as_ref() {
        return Err(format!("No se pudo iniciar el motor de descargas: {err}"));
    }
    hub.api
        .clone()
        .ok_or_else(|| "Inicializando motor de descargas…".into())
}

pub(crate) fn torrent_id(id: u32) -> TorrentIdOrHash {
    TorrentIdOrHash::from(id as usize)
}

pub(crate) async fn start_bt_session(
    download_dir: PathBuf,
    persist_dir: PathBuf,
) -> Result<std::sync::Arc<Session>, String> {
    let mut last_err = None;
    for port in [LISTEN_PORT, 0] {
        match Session::new_with_opts(
            download_dir.clone(),
            bt_session_opts(persist_dir.clone(), port),
        )
        .await
        {
            Ok(session) => return Ok(session),
            Err(err) => last_err = Some(err),
        }
    }
    Err(last_err
        .map(|err| format!("{err:#}"))
        .unwrap_or_else(|| "No se pudo iniciar la sesión torrent.".into()))
}

fn bt_session_opts(persist_dir: PathBuf, port: u16) -> SessionOptions {
    SessionOptions {
        persistence: Some(SessionPersistenceConfig::Json {
            folder: Some(persist_dir),
        }),
        fastresume: true,
        listen: Some(ListenerOptions {
            mode: ListenerMode::TcpAndUtp,
            listen_addr: SocketAddr::from((Ipv6Addr::UNSPECIFIED, port)),
            enable_upnp_port_forwarding: true,
            ..Default::default()
        }),
        connect: Some(ConnectionOptions {
            enable_tcp: true,
            proxy_url: None,
            peer_opts: Some(PeerConnectionOptions {
                connect_timeout: Some(Duration::from_secs(20)),
                read_write_timeout: Some(Duration::from_secs(20)),
                keep_alive_interval: Some(Duration::from_secs(20)),
            }),
        }),
        peer_limit: Some(200),
        client_name_and_version: Some(format!("GodConv {}", env!("CARGO_PKG_VERSION"))),
        ..Default::default()
    }
}
