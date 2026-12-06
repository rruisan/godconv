//! SUP (PGS) → cues de texto: decodifica, recorta y reconoce en paralelo.

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicUsize, Ordering};
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex};

use crate::formats::subtitles::Cue;
use crate::ocr::engine::{crop_for_ocr, ocr_engine, recognize_on_thread, upscale_for_ocr};
use crate::ocr::pgs_decode::{decode_sup_streaming, PgsFrame};
use crate::ocr::text_fix::fix_ocr_text;
use image::RgbaImage;
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

fn stage_decode() -> &'static str {
    tr_str!("Decodificando PGS…", "Decoding PGS…")
}

fn stage_ocr() -> &'static str {
    tr_str!("Reconociendo texto (OCR)…", "Recognizing text (OCR)…")
}

fn corrupt_state() -> String {
    tr_str!(
        "El estado del OCR se corrompió.",
        "The OCR state got corrupted."
    )
    .to_string()
}

fn no_text() -> String {
    tr_str!(
        "El OCR no reconoció texto en los subtítulos de imagen.",
        "OCR didn't recognize any text in the image subtitles."
    )
    .to_string()
}
/// Porcentaje en el que empieza el OCR; el resto de la barra es suyo.
pub const BASE_PERCENT: f32 = 4.0;

/// `(porcentaje, ms de vídeo ya cubiertos, etapa, forzar emisión)`.
pub type OcrProgress<'a> = dyn Fn(f32, i64, &'static str, bool) + Sync + 'a;

/// Tramo de tiempo de un cue; solo guarda el hash de su bitmap.
struct CueSpec {
    start_ms: i64,
    end_ms: i64,
    hash: u64,
}

/// Bitmap recortado pendiente de OCR. Viaja por un canal acotado.
struct OcrTask {
    hash: u64,
    image: RgbaImage,
}

/// `engine_tag` vacío usa los idiomas del perfil de Windows; `text_lang` es el
/// idioma real del subtítulo (BCP-47), para las correcciones posteriores.
pub fn ocr_sup_to_cues(
    bytes: &[u8],
    duration_ms: Option<i64>,
    cancelled: &AtomicBool,
    engine_tag: &str,
    text_lang: Option<&str>,
    report: &OcrProgress<'_>,
) -> Result<Vec<Cue>, String> {
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
    }
    // Falla aquí, con un mensaje claro, antes de arrancar hilos y decodificar.
    ocr_engine(engine_tag)?;

    report(BASE_PERCENT, 0, stage_decode(), true);

    let hint = engine_tag.to_string();
    let threads = std::thread::available_parallelism()
        .map(|n| n.get().clamp(2, 8))
        .unwrap_or(4);

    let texts: Mutex<HashMap<u64, String>> = Mutex::new(HashMap::new());
    let recognized = AtomicUsize::new(0);
    // 0 mientras el decodificador sigue produciendo; luego, total de bitmaps únicos.
    let queued_total = AtomicUsize::new(0);
    let live_percent = AtomicU32::new((BASE_PERCENT * 100.0) as u32);
    let live_encoded_ms = AtomicI64::new(0);

    let mut specs: Vec<CueSpec> = Vec::new();
    let mut seen: HashSet<u64> = HashSet::new();
    let mut frame_count = 0usize;

    std::thread::scope(|scope| -> Result<(), String> {
        // El canal acotado es lo que mantiene la memoria plana: el decodificador
        // se bloquea aquí en cuanto el OCR se queda atrás.
        let (tx, rx) = sync_channel::<OcrTask>(threads * 2);
        let rx = Arc::new(Mutex::new(rx));

        let texts = &texts;
        let recognized = &recognized;
        let queued_total = &queued_total;
        let live_percent = &live_percent;
        let live_encoded_ms = &live_encoded_ms;
        let hint = hint.as_str();

        let mut handles = Vec::with_capacity(threads);
        for _ in 0..threads {
            let rx = Arc::clone(&rx);
            handles.push(scope.spawn(move || -> Result<(), String> {
                unsafe {
                    let _ = RoInitialize(RO_INIT_MULTITHREADED);
                }
                loop {
                    let task = {
                        let guard = rx.lock().map_err(|_| {
                            tr_str!(
                                "La cola de OCR se corrompió.",
                                "The OCR queue got corrupted."
                            )
                            .to_string()
                        })?;
                        guard.recv()
                    };
                    let Ok(task) = task else { return Ok(()) };
                    if cancelled.load(Ordering::SeqCst) {
                        return Err("Cancelado".into());
                    }

                    let image = upscale_for_ocr(task.image);
                    let text = fix_ocr_text(&recognize_on_thread(hint, &image)?, text_lang);
                    drop(image);
                    texts
                        .lock()
                        .map_err(|_| corrupt_state())?
                        .insert(task.hash, text);

                    let n = recognized.fetch_add(1, Ordering::Relaxed) + 1;
                    let total = queued_total.load(Ordering::Relaxed);
                    let percent = if total > 0 {
                        97.0 + 2.5 * (n as f32 / total as f32)
                    } else {
                        live_percent.load(Ordering::Relaxed) as f32 / 100.0
                    };
                    report(
                        percent,
                        live_encoded_ms.load(Ordering::Relaxed),
                        stage_ocr(),
                        false,
                    );
                }
            }));
        }

        let mut pending: Option<(i64, u64)> = None;
        let produced = decode_sup_streaming(
            bytes,
            |frac, encoded_ms| {
                let percent = BASE_PERCENT + 93.0 * frac;
                live_percent.store((percent * 100.0) as u32, Ordering::Relaxed);
                if encoded_ms > 0 {
                    live_encoded_ms.store(encoded_ms, Ordering::Relaxed);
                }
                let stage = if frac < 0.01 {
                    stage_decode()
                } else {
                    stage_ocr()
                };
                report(
                    percent,
                    live_encoded_ms.load(Ordering::Relaxed),
                    stage,
                    false,
                );
            },
            |frame| {
                if cancelled.load(Ordering::SeqCst) {
                    return Err("Cancelado".into());
                }
                let PgsFrame { start_ms, image } = frame;
                frame_count += 1;

                // Un display set nuevo (o vacío) cierra el cue anterior.
                if let Some((from, hash)) = pending.take() {
                    specs.push(CueSpec {
                        start_ms: from,
                        end_ms: start_ms,
                        hash,
                    });
                }

                let Some(image) = image else { return Ok(()) };
                let crop = crop_for_ocr(&image);
                drop(image);
                let Some(crop) = crop else { return Ok(()) };

                let hash = hash_image(&crop);
                pending = Some((start_ms, hash));
                if seen.insert(hash) {
                    tx.send(OcrTask { hash, image: crop }).map_err(|_| {
                        tr_str!(
                            "Los hilos de OCR se detuvieron.",
                            "The OCR threads stopped."
                        )
                        .to_string()
                    })?;
                }
                Ok(())
            },
        );

        if let Some((from, hash)) = pending.take() {
            let end = duration_ms.unwrap_or(from + 2500).max(from + 800);
            specs.push(CueSpec {
                start_ms: from,
                end_ms: end,
                hash,
            });
        }
        queued_total.store(seen.len().max(1), Ordering::Relaxed);
        drop(tx);

        let mut worker_err = None;
        for handle in handles {
            let result = handle.join().unwrap_or_else(|_| {
                Err(tr_str!("Un hilo de OCR se cayó.", "An OCR thread crashed.").into())
            });
            if let Err(err) = result {
                worker_err.get_or_insert(err);
            }
        }
        // El fallo del worker explica mejor un envío roto que el error del canal.
        match worker_err {
            Some(err) => Err(err),
            None => produced,
        }
    })?;

    if frame_count == 0 {
        return Err(tr_str!(
            "El archivo SUP no contiene display sets de PGS.",
            "The SUP file has no PGS display sets."
        )
        .into());
    }
    if seen.is_empty() {
        return Err(no_text());
    }

    let texts = texts.into_inner().map_err(|_| corrupt_state())?;
    let mut cues = Vec::new();
    for spec in specs {
        let Some(text) = texts.get(&spec.hash) else {
            continue;
        };
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        cues.push(Cue {
            start_ms: spec.start_ms,
            end_ms: spec.end_ms.max(spec.start_ms + 400),
            text: text.to_string(),
        });
    }

    if cues.is_empty() {
        return Err(no_text());
    }
    report(99.5, duration_ms.unwrap_or(0), stage_ocr(), true);
    Ok(cues)
}

fn hash_image(img: &RgbaImage) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    img.width().hash(&mut hasher);
    img.height().hash(&mut hasher);
    hasher.write(img.as_raw());
    hasher.finish()
}

#[cfg(test)]
mod tests {
    /// `GODCONV_SUP=ruta.sup cargo test real_sup_ocr -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_sup_ocr() {
        let Ok(path) = std::env::var("GODCONV_SUP") else {
            return;
        };
        let bytes = std::fs::read(&path).expect("sup");
        let lang = std::env::var("GODCONV_SUP_LANG").ok();
        let choice =
            crate::ocr::resolve_language(lang.as_deref(), &crate::ocr::installed_languages());
        let tag = choice.engine_tag().expect("hay reconocedor").to_string();
        let started = std::time::Instant::now();
        let cancelled = std::sync::atomic::AtomicBool::new(false);
        let text_lang = lang.as_deref().and_then(crate::ocr::bcp47_for_iso);
        let cues =
            super::ocr_sup_to_cues(&bytes, None, &cancelled, &tag, text_lang, &|_, _, _, _| {})
                .expect("ocr");
        println!("{choice:?}: {} cues en {:?}", cues.len(), started.elapsed());
        for cue in cues.iter().take(12) {
            println!(
                "[{} → {}] {}",
                cue.start_ms,
                cue.end_ms,
                cue.text.replace('\n', " | ")
            );
        }
    }
}
