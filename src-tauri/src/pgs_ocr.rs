use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use image::{imageops, RgbaImage};
use tauri::{AppHandle, Emitter};
use windows::core::{Interface, HSTRING};
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapBufferAccessMode, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Win32::System::WinRT::{IMemoryBufferByteAccess, RoInitialize, RO_INIT_MULTITHREADED};

use crate::pgs_decode::{decode_sup_streaming, PgsFrame};
use crate::types::{Cue, JobProgress};

pub const STAGE_DECODE: &str = "Decodificando PGS…";
pub const STAGE_OCR: &str = "Reconociendo texto (OCR)…";
/// Porcentaje en el que empieza el OCR; el resto de la barra es suyo.
const BASE_PERCENT: f32 = 4.0;

/// `(porcentaje, ms de vídeo ya cubiertos, etapa, forzar emisión)`.
pub type OcrProgress<'a> = dyn Fn(f32, i64, &'static str, bool) + Sync + 'a;

/// Reconocedor elegido para una pista. `tag` vacío = idiomas del perfil de Windows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OcrLanguage {
    Exact { tag: String },
    /// No hay paquete OCR del idioma pedido; se usa otro del mismo alfabeto.
    Approx { tag: String, wanted: String },
    /// Ningún reconocedor instalado sirve para ese alfabeto.
    Missing { wanted: String },
}

impl OcrLanguage {
    pub fn engine_tag(&self) -> Option<&str> {
        match self {
            Self::Exact { tag } | Self::Approx { tag, .. } => Some(tag),
            Self::Missing { .. } => None,
        }
    }
}

/// ISO 639-1/639-2 (lo que traen los MKV) → etiqueta BCP-47 de Windows.
pub fn bcp47_for_iso(code: &str) -> Option<&'static str> {
    let code = code.trim().to_ascii_lowercase();
    let primary = code.split(['-', '_']).next().unwrap_or("");
    Some(match primary {
        "en" | "eng" => "en",
        "es" | "spa" => "es",
        "fr" | "fre" | "fra" => "fr",
        "de" | "ger" | "deu" => "de",
        "it" | "ita" => "it",
        "pt" | "por" | "pob" => "pt",
        "nl" | "dut" | "nld" => "nl",
        "da" | "dan" => "da",
        "nb" | "nn" | "no" | "nor" | "nob" | "nno" => "nb",
        "sv" | "swe" => "sv",
        "fi" | "fin" => "fi",
        "pl" | "pol" => "pl",
        "cs" | "cze" | "ces" => "cs",
        "sk" | "slo" | "slk" => "sk",
        "sl" | "slv" => "sl",
        "hr" | "hrv" => "hr",
        "bs" | "bos" => "bs",
        "sr" | "srp" => "sr-Latn",
        "ro" | "rum" | "ron" => "ro",
        "hu" | "hun" => "hu",
        "tr" | "tur" => "tr",
        "ca" | "cat" => "ca",
        "eu" | "baq" | "eus" => "eu",
        "gl" | "glg" => "gl",
        "et" | "est" => "et",
        "lv" | "lav" => "lv",
        "lt" | "lit" => "lt",
        "is" | "ice" | "isl" => "is",
        "id" | "ind" => "id",
        "ms" | "may" | "msa" => "ms",
        "vi" | "vie" => "vi",
        "el" | "gre" | "ell" => "el",
        "ru" | "rus" => "ru",
        "uk" | "ukr" => "uk",
        "bg" | "bul" => "bg",
        "ar" | "ara" => "ar",
        "he" | "heb" => "he",
        "fa" | "per" | "fas" => "fa",
        "hi" | "hin" => "hi",
        "th" | "tha" => "th",
        "ja" | "jpn" => "ja",
        "ko" | "kor" => "ko",
        "zh" | "chi" | "zho" => "zh-Hans",
        _ => return None,
    })
}

fn is_latin_script(tag: &str) -> bool {
    let primary = tag.split('-').next().unwrap_or("").to_ascii_lowercase();
    if primary == "sr" {
        return !tag.to_ascii_lowercase().contains("cyrl");
    }
    matches!(
        primary.as_str(),
        "en" | "es" | "fr" | "de" | "it" | "pt" | "nl" | "da" | "nb" | "nn" | "no" | "sv"
            | "fi" | "pl" | "cs" | "sk" | "sl" | "hr" | "bs" | "ro" | "hu" | "tr" | "ca"
            | "eu" | "gl" | "et" | "lv" | "lt" | "is" | "id" | "ms" | "vi"
    )
}

fn primary_subtag(tag: &str) -> String {
    tag.split('-').next().unwrap_or("").to_ascii_lowercase()
}

/// Etiquetas de los reconocedores OCR instalados en Windows.
pub fn installed_languages() -> Vec<String> {
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
    }
    let Ok(list) = OcrEngine::AvailableRecognizerLanguages() else {
        return Vec::new();
    };
    list.into_iter()
        .filter_map(|lang| lang.LanguageTag().ok())
        .map(|tag| tag.to_string())
        .collect()
}

/// Elige el reconocedor para una pista cuyo idioma es `iso` (o desconocido).
pub fn resolve_language(iso: Option<&str>, installed: &[String]) -> OcrLanguage {
    let wanted = iso.and_then(bcp47_for_iso);
    pick_language(wanted, installed)
}

/// ¿Hay un reconocedor instalado del mismo idioma que `bcp47`?
pub fn has_engine_for(bcp47: &str, installed: &[String]) -> bool {
    let primary = primary_subtag(bcp47);
    installed.iter().any(|tag| primary_subtag(tag) == primary)
}

fn pick_language(wanted: Option<&str>, installed: &[String]) -> OcrLanguage {
    if let Some(wanted) = wanted {
        let primary = primary_subtag(wanted);
        if let Some(tag) = installed.iter().find(|tag| primary_subtag(tag) == primary) {
            return OcrLanguage::Exact { tag: tag.clone() };
        }
        if !is_latin_script(wanted) {
            return OcrLanguage::Missing {
                wanted: wanted.to_string(),
            };
        }
    }
    let latin = ["es", "en"]
        .iter()
        .find_map(|want| installed.iter().find(|tag| primary_subtag(tag) == *want))
        .or_else(|| installed.iter().find(|tag| is_latin_script(tag)));
    match (wanted, latin) {
        (Some(wanted), Some(tag)) => OcrLanguage::Approx {
            tag: tag.clone(),
            wanted: wanted.to_string(),
        },
        (None, Some(tag)) => OcrLanguage::Exact { tag: tag.clone() },
        // Sin idioma conocido y sin reconocedor latino: el del perfil de Windows.
        (None, None) if !installed.is_empty() => OcrLanguage::Exact { tag: String::new() },
        (wanted, None) => OcrLanguage::Missing {
            wanted: wanted.unwrap_or("und").to_string(),
        },
    }
}

/// Idioma deducido del nombre del archivo (`peli.spa.sup`, `[eng]`, …).
pub fn language_from_hint(hint: &str) -> Option<&'static str> {
    let hint = hint.to_ascii_lowercase();
    if hint.contains("[spa]") || hint.contains("_spa") || hint.contains(".es.") || hint.contains(".spa.")
        || hint.contains("spanish")
    {
        return Some("spa");
    }
    if hint.contains("[eng]") || hint.contains("_eng") || hint.contains(".en.") || hint.contains(".eng.")
        || hint.contains("english")
    {
        return Some("eng");
    }
    None
}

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

/// Corrige las confusiones típicas del OCR sobre subtítulos. Solo reglas que
/// casi nunca estropean texto correcto.
pub fn fix_ocr_text(text: &str, text_lang: Option<&str>) -> String {
    let primary = text_lang.map(primary_subtag).unwrap_or_default();
    text.lines()
        .map(|line| fix_ocr_line(line.trim(), &primary))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn fix_ocr_line(line: &str, primary: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let lower = |i: Option<usize>| i.and_then(|i| chars.get(i)).is_some_and(|c| c.is_lowercase());
    let boundary = |i: usize| chars.get(i).is_none_or(|c| !c.is_alphanumeric());
    let mut out = String::with_capacity(line.len());
    for (i, &c) in chars.iter().enumerate() {
        let prev = i.checked_sub(1);
        let fixed = match c {
            // "detaiL" → "detail"
            'L' if lower(prev) && lower(i.checked_sub(2)) && boundary(i + 1) => 'l',
            // "copperp/ate", "manchma/" → l
            '/' if lower(prev) && (lower(Some(i + 1)) || (boundary(i + 1) && chars.get(i + 1) != Some(&'/'))) => 'l',
            'õ' if matches!(primary, "de" | "sv" | "fi" | "tr" | "hu" | "is") => 'ö',
            _ => c,
        };
        out.push(fixed);
    }
    // El punto final se lee a menudo como guion: "chulas-" → "chulas."
    let mut tail = out.chars().rev();
    if tail.next() == Some('-') && tail.next().is_some_and(char::is_alphabetic) {
        out.pop();
        out.push('.');
    }
    if primary == "es" && out.contains('!') {
        let dash = out.len() - out.trim_start_matches(['-', ' ']).len();
        let mut rest = out[dash..].chars();
        if rest.next() == Some('i') && rest.next().is_some_and(char::is_uppercase) {
            out.replace_range(dash..dash + 1, "¡");
        }
    }
    out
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

    report(BASE_PERCENT, 0, STAGE_DECODE, true);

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
                        let guard = rx
                            .lock()
                            .map_err(|_| "La cola de OCR se corrompió.".to_string())?;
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
                        .map_err(|_| "El estado del OCR se corrompió.".to_string())?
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
                        STAGE_OCR,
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
                let stage = if frac < 0.01 { STAGE_DECODE } else { STAGE_OCR };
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
                    tx.send(OcrTask { hash, image: crop })
                        .map_err(|_| "Los hilos de OCR se detuvieron.".to_string())?;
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
            let result = handle
                .join()
                .unwrap_or_else(|_| Err("Un hilo de OCR se cayó.".into()));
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
        return Err("El archivo SUP no contiene display sets de PGS.".into());
    }
    if seen.is_empty() {
        return Err("El OCR no reconoció texto en los subtítulos de imagen.".into());
    }

    let texts = texts
        .into_inner()
        .map_err(|_| "El estado del OCR se corrompió.".to_string())?;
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
        return Err("El OCR no reconoció texto en los subtítulos de imagen.".into());
    }
    report(99.5, duration_ms.unwrap_or(0), STAGE_OCR, true);
    Ok(cues)
}

fn hash_image(img: &RgbaImage) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    img.width().hash(&mut hasher);
    img.height().hash(&mut hasher);
    hasher.write(img.as_raw());
    hasher.finish()
}

fn recognize_on_thread(hint: &str, img: &RgbaImage) -> Result<String, String> {
    thread_local! {
        static ENGINE: std::cell::RefCell<Option<(String, OcrEngine)>> = const { std::cell::RefCell::new(None) };
    }
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
    }
    ENGINE.with(|slot| {
        let mut slot = slot.borrow_mut();
        let needs_new = slot
            .as_ref()
            .map(|(h, _)| h.as_str() != hint)
            .unwrap_or(true);
        if needs_new {
            *slot = Some((hint.to_string(), ocr_engine(hint)?));
        }
        let engine = &slot.as_ref().unwrap().1;
        recognize(engine, img)
    })
}

fn ocr_engine(tag: &str) -> Result<OcrEngine, String> {
    if tag.is_empty() {
        return OcrEngine::TryCreateFromUserProfileLanguages()
            .map_err(|e| format!("No se pudo iniciar el OCR de Windows: {e}"));
    }
    let lang = Language::CreateLanguage(&HSTRING::from(tag))
        .map_err(|e| format!("Idioma OCR no válido ({tag}): {e}"))?;
    OcrEngine::TryCreateFromLanguage(&lang)
        .map_err(|e| format!("Windows no tiene el OCR de {tag} instalado: {e}"))
}

/// Recorta al texto visible y lo deja en gris oscuro sobre blanco, que es lo
/// que mejor lee el OCR de Windows (el borde negro del PGS se funde con el
/// fondo). Sin escalar: el bitmap pequeño es el que espera en la cola, y el
/// reescalado lo hace cada worker.
fn crop_for_ocr(img: &RgbaImage) -> Option<RgbaImage> {
    let (w, h) = img.dimensions();
    let raw = img.as_raw();
    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0u32;
    let mut max_y = 0u32;
    for y in 0..h {
        for x in 0..w {
            let a = raw[((y * w + x) * 4 + 3) as usize];
            if a > 24 {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    if min_x >= max_x || min_y >= max_y {
        return None;
    }
    let pad = 8u32;
    let x = min_x.saturating_sub(pad);
    let y = min_y.saturating_sub(pad);
    let cw = (max_x + pad + 1).min(w).saturating_sub(x).max(1);
    let ch = (max_y + pad + 1).min(h).saturating_sub(y).max(1);

    let mut composed = RgbaImage::new(cw, ch);
    let dst: &mut [u8] = &mut composed;
    for py in 0..ch {
        for px in 0..cw {
            let sx = x + px;
            let sy = y + py;
            let si = ((sy * w + sx) * 4) as usize;
            let a = raw[si + 3] as u32;
            let luma = (raw[si] as u32 * 299 + raw[si + 1] as u32 * 587 + raw[si + 2] as u32 * 114)
                / 1000;
            let ink = (255 - luma * a / 255) as u8;
            let di = ((py * cw + px) * 4) as usize;
            dst[di] = ink;
            dst[di + 1] = ink;
            dst[di + 2] = ink;
            dst[di + 3] = 255;
        }
    }
    Some(composed)
}

fn upscale_for_ocr(img: RgbaImage) -> RgbaImage {
    let (cw, ch) = img.dimensions();
    let mut scale: u32 = if cw < 400 || ch < 80 { 3 } else { 2 };
    // Un display set enorme reescalado ×3 cuesta más de lo que aporta al OCR.
    while scale > 1 && (cw as u64 * scale as u64) * (ch as u64 * scale as u64) > 6_000_000 {
        scale -= 1;
    }
    if scale <= 1 {
        return img;
    }
    imageops::resize(
        &img,
        cw * scale,
        ch * scale,
        imageops::FilterType::CatmullRom,
    )
}

fn recognize(engine: &OcrEngine, img: &RgbaImage) -> Result<String, String> {
    let width = img.width() as i32;
    let height = img.height() as i32;
    let bitmap = SoftwareBitmap::Create(BitmapPixelFormat::Rgba8, width, height)
        .map_err(|e| format!("OCR bitmap: {e}"))?;
    {
        let buffer = bitmap
            .LockBuffer(BitmapBufferAccessMode::Write)
            .map_err(|e| format!("OCR lock: {e}"))?;
        let reference = buffer
            .CreateReference()
            .map_err(|e| format!("OCR ref: {e}"))?;
        let access: IMemoryBufferByteAccess =
            reference.cast().map_err(|e| format!("OCR access: {e}"))?;
        let mut ptr = std::ptr::null_mut();
        let mut capacity = 0u32;
        unsafe {
            access
                .GetBuffer(&mut ptr, &mut capacity)
                .map_err(|e| format!("OCR buffer: {e}"))?;
        }
        let dst = unsafe { std::slice::from_raw_parts_mut(ptr, capacity as usize) };
        let src = img.as_raw();
        let n = src.len().min(dst.len());
        dst[..n].copy_from_slice(&src[..n]);
        drop(access);
        drop(reference);
        drop(buffer);
    }
    let result = engine
        .RecognizeAsync(&bitmap)
        .map_err(|e| format!("OCR recognize: {e}"))?
        .join()
        .map_err(|e| format!("OCR wait: {e}"))?;
    // Una línea OCR por línea de subtítulo: `Text()` las junta con espacios.
    if let Ok(lines) = result.Lines() {
        let joined: Vec<String> = lines
            .into_iter()
            .filter_map(|line| line.Text().ok())
            .map(|text| text.to_string().trim().to_string())
            .filter(|text| !text.is_empty())
            .collect();
        if !joined.is_empty() {
            return Ok(joined.join("\n"));
        }
    }
    let text = result.Text().map_err(|e| format!("OCR text: {e}"))?;
    Ok(text.to_string().replace('\r', "").trim().to_string())
}

/// Estado de emisión por job: con dos conversiones a la vez, unos estáticos
/// globales se pisarían el throttle y el porcentaje entre sí.
pub struct JobEmitter {
    app: AppHandle,
    job_id: String,
    duration_ms: Option<i64>,
    started: Instant,
    last_emit_ms: AtomicU64,
    last_pct_x10: AtomicU32,
}

impl JobEmitter {
    pub fn new(app: &AppHandle, job_id: &str, duration_ms: Option<i64>) -> Self {
        Self {
            app: app.clone(),
            job_id: job_id.to_string(),
            duration_ms,
            started: Instant::now(),
            last_emit_ms: AtomicU64::new(0),
            last_pct_x10: AtomicU32::new(0),
        }
    }

    pub fn emit(&self, percent: f32, encoded_ms: i64, stage: &str, force: bool) {
        let pct_x10 = (percent.clamp(1.0, 99.5) * 10.0) as u32;
        let last_pct = self.last_pct_x10.load(Ordering::Relaxed);
        let jumped = pct_x10 >= last_pct.saturating_add(4);
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        if !force
            && now_ms.saturating_sub(self.last_emit_ms.load(Ordering::Relaxed)) < 120
            && !jumped
        {
            return;
        }
        self.last_emit_ms.store(now_ms, Ordering::Relaxed);
        let percent = self
            .last_pct_x10
            .fetch_max(pct_x10, Ordering::Relaxed)
            .max(pct_x10) as f32
            / 10.0;

        // El OCR arranca en BASE_PERCENT, no en cero: extrapolar sobre el
        // porcentaje absoluto daría un ETA corto que solo sabe crecer.
        let elapsed = self.started.elapsed().as_secs_f32().max(0.4);
        let phase = ((percent - BASE_PERCENT) / (99.5 - BASE_PERCENT)).clamp(0.0, 1.0);
        let eta = if phase >= 0.02 {
            Some((elapsed * (1.0 - phase) / phase).max(0.0) as u64)
        } else {
            None
        };
        let _ = self.app.emit(
            "job-progress",
            JobProgress {
                id: self.job_id.clone(),
                percent,
                eta_secs: eta,
                encoded_ms: match self.duration_ms {
                    Some(d) if d > 0 => encoded_ms.clamp(0, d),
                    _ => encoded_ms.max(0),
                },
                elapsed_secs: self.started.elapsed().as_secs(),
                stage: Some(stage.to_string()),
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{bcp47_for_iso, fix_ocr_text, pick_language, OcrLanguage};

    #[test]
    fn fixes_common_ocr_confusions() {
        assert_eq!(
            fix_ocr_text("Western detaiL Attention to detail.", Some("en")),
            "Western detail Attention to detail."
        );
        assert_eq!(fix_ocr_text("from a copperp/ate", Some("en")), "from a copperplate");
        assert_eq!(fix_ocr_text("Nun, manchma/ machen", Some("de")), "Nun, manchmal machen");
        assert_eq!(fix_ocr_text("ein schõnes Detail", Some("de")), "ein schönes Detail");
        assert_eq!(fix_ocr_text("Son muy chulas-", Some("es")), "Son muy chulas.");
        assert_eq!(
            fix_ocr_text("- iMadre mía!\n- Hay que pasar", Some("es")),
            "- ¡Madre mía!\n- Hay que pasar"
        );
        assert_eq!(fix_ocr_text("1/2 de ALL", Some("en")), "1/2 de ALL");
        assert_eq!(fix_ocr_text("- Sí.\n-", Some("es")), "- Sí.\n-");
    }

    fn installed(tags: &[&str]) -> Vec<String> {
        tags.iter().map(|t| t.to_string()).collect()
    }

    #[test]
    fn maps_mkv_language_codes() {
        assert_eq!(bcp47_for_iso("ger"), Some("de"));
        assert_eq!(bcp47_for_iso("deu"), Some("de"));
        assert_eq!(bcp47_for_iso("nob"), Some("nb"));
        assert_eq!(bcp47_for_iso("pt-BR"), Some("pt"));
        assert_eq!(bcp47_for_iso("und"), None);
    }

    #[test]
    fn picks_exact_then_same_script_then_gives_up() {
        let only_es = installed(&["es-ES"]);
        assert_eq!(
            pick_language(Some("es"), &only_es),
            OcrLanguage::Exact { tag: "es-ES".into() }
        );
        assert_eq!(
            pick_language(Some("en"), &only_es),
            OcrLanguage::Approx {
                tag: "es-ES".into(),
                wanted: "en".into()
            }
        );
        assert_eq!(
            pick_language(Some("ar"), &only_es),
            OcrLanguage::Missing { wanted: "ar".into() }
        );
        assert_eq!(
            pick_language(None, &only_es),
            OcrLanguage::Exact { tag: "es-ES".into() }
        );
        assert_eq!(
            pick_language(Some("en"), &installed(&["ru-RU"])),
            OcrLanguage::Missing { wanted: "en".into() }
        );
        assert_eq!(
            pick_language(Some("ru"), &installed(&["es-ES", "ru-RU"])),
            OcrLanguage::Exact { tag: "ru-RU".into() }
        );
    }

    /// `GODCONV_SUP=ruta.sup cargo test real_sup_ocr -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_sup_ocr() {
        let Ok(path) = std::env::var("GODCONV_SUP") else {
            return;
        };
        let bytes = std::fs::read(&path).expect("sup");
        let lang = std::env::var("GODCONV_SUP_LANG").ok();
        let choice = super::resolve_language(lang.as_deref(), &super::installed_languages());
        let tag = choice.engine_tag().expect("hay reconocedor").to_string();
        let started = std::time::Instant::now();
        let cancelled = std::sync::atomic::AtomicBool::new(false);
        let text_lang = lang.as_deref().and_then(super::bcp47_for_iso);
        let cues =
            super::ocr_sup_to_cues(&bytes, None, &cancelled, &tag, text_lang, &|_, _, _, _| {})
                .expect("ocr");
        println!("{choice:?}: {} cues en {:?}", cues.len(), started.elapsed());
        for cue in cues.iter().take(12) {
            println!("[{} → {}] {}", cue.start_ms, cue.end_ms, cue.text.replace('\n', " | "));
        }
    }
}
