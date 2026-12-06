//! Turnos de disco y de CPU para las pasadas de ffmpeg.
//!
//! - **Disco**: una sola pasada a la vez por disco físico. En un disco duro, dos
//!   lecturas de vídeos de gigas a la par lo dejan al 100 % buscando y leyendo
//!   10–15 MB/s; una sola lee secuencial y le sobra para ir al ritmo del codificador.
//! - **CPU**: cada pista que se recodifica es un hilo de ffmpeg ocupado; entre todas
//!   las pasadas no se pasa de [`cpu_budget`]. Copiar pistas no cuenta.
//!
//! Siempre se pide primero el disco y luego la CPU, así que no hay esperas cruzadas.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::infra::disk::disk_key;

static DISKS: LazyLock<Mutex<HashMap<String, Arc<Semaphore>>>> = LazyLock::new(Mutex::default);
static CPU: LazyLock<Arc<Semaphore>> = LazyLock::new(|| Arc::new(Semaphore::new(cpu_budget())));

/// Núcleos físicos menos uno (la mitad de los hilos lógicos, por el SMT): deja
/// siempre un núcleo libre para la interfaz, la descarga y el resto del sistema.
pub(crate) fn cpu_budget() -> usize {
    let logical = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    (logical / 2).saturating_sub(1).max(1)
}

/// Turno concedido; se suelta al soltar el valor.
pub(crate) struct Turn {
    _disk: OwnedSemaphorePermit,
    _cpu: Option<OwnedSemaphorePermit>,
}

/// Espera turno para leer `video` con `encoders` pistas recodificándose.
/// `None` si se cancela mientras espera.
pub(crate) async fn take_turn(
    video: &Path,
    encoders: usize,
    cancelled: &AtomicBool,
    on_wait: impl Fn(&'static str),
) -> Option<Turn> {
    let disk = disk_slot(video);
    let disk = wait_for(disk, 1, cancelled, || {
        on_wait(tr_str!("esperando al disco", "waiting for the disk"))
    })
    .await?;
    let encoders = encoders.min(cpu_budget());
    let cpu = if encoders == 0 {
        None
    } else {
        Some(
            wait_for(CPU.clone(), encoders as u32, cancelled, || {
                on_wait(tr_str!("esperando CPU", "waiting for CPU"))
            })
            .await?,
        )
    };
    Some(Turn {
        _disk: disk,
        _cpu: cpu,
    })
}

fn disk_slot(video: &Path) -> Arc<Semaphore> {
    let key = disk_key(video);
    let mut disks = DISKS.lock().unwrap_or_else(|e| e.into_inner());
    disks
        .entry(key)
        .or_insert_with(|| Arc::new(Semaphore::new(1)))
        .clone()
}

/// Espera sin perder el sitio en la cola (el semáforo es FIFO) mirando la cancelación.
async fn wait_for(
    sem: Arc<Semaphore>,
    permits: u32,
    cancelled: &AtomicBool,
    on_wait: impl Fn(),
) -> Option<OwnedSemaphorePermit> {
    if let Ok(permit) = sem.clone().try_acquire_many_owned(permits) {
        return Some(permit);
    }
    on_wait();
    let acquire = sem.acquire_many_owned(permits);
    tokio::pin!(acquire);
    loop {
        tokio::select! {
            permit = &mut acquire => return permit.ok(),
            _ = tokio::time::sleep(Duration::from_millis(250)) => {
                if cancelled.load(Ordering::SeqCst) {
                    return None;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn budget_leaves_a_core_free() {
        let budget = cpu_budget();
        let logical = std::thread::available_parallelism().unwrap().get();
        assert!(budget >= 1);
        assert!(budget < logical.max(2));
    }

    #[tokio::test]
    async fn same_disk_waits_and_cancel_releases_the_wait() {
        let dir = std::env::temp_dir();
        let never = AtomicBool::new(false);
        let first = take_turn(&dir.join("a.mkv"), 0, &never, |_| {}).await;
        assert!(first.is_some());

        let cancelled = Arc::new(AtomicBool::new(false));
        let flag = cancelled.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(100)).await;
            flag.store(true, Ordering::SeqCst);
        });
        let waited = std::sync::atomic::AtomicBool::new(false);
        let second = take_turn(&dir.join("b.mkv"), 0, &cancelled, |_| {
            waited.store(true, Ordering::SeqCst)
        })
        .await;
        assert!(second.is_none());
        assert!(waited.load(Ordering::SeqCst));

        drop(first);
        assert!(take_turn(&dir.join("c.mkv"), 0, &never, |_| {})
            .await
            .is_some());
    }
}
