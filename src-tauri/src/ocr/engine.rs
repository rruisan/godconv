//! Acceso al OCR de Windows (`Windows.Media.Ocr`).

use image::{imageops, RgbaImage};
use windows::core::{Interface, HSTRING};
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapBufferAccessMode, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Win32::System::WinRT::{IMemoryBufferByteAccess, RoInitialize, RO_INIT_MULTITHREADED};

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

pub(super) fn recognize_on_thread(hint: &str, img: &RgbaImage) -> Result<String, String> {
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

pub(super) fn ocr_engine(tag: &str) -> Result<OcrEngine, String> {
    if tag.is_empty() {
        return OcrEngine::TryCreateFromUserProfileLanguages().map_err(|e| {
            tr!(
                "No se pudo iniciar el OCR de Windows: {e}",
                "Could not start Windows OCR: {e}"
            )
        });
    }
    let lang = Language::CreateLanguage(&HSTRING::from(tag)).map_err(|e| {
        tr!(
            "Idioma OCR no válido ({tag}): {e}",
            "Invalid OCR language ({tag}): {e}"
        )
    })?;
    OcrEngine::TryCreateFromLanguage(&lang).map_err(|e| {
        tr!(
            "Windows no tiene el OCR de {tag} instalado: {e}",
            "Windows doesn't have the {tag} OCR installed: {e}"
        )
    })
}

/// Recorta al texto visible y lo deja en gris oscuro sobre blanco, que es lo
/// que mejor lee el OCR de Windows (el borde negro del PGS se funde con el
/// fondo). Sin escalar: el bitmap pequeño es el que espera en la cola, y el
/// reescalado lo hace cada worker.
pub(super) fn crop_for_ocr(img: &RgbaImage) -> Option<RgbaImage> {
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
            let luma =
                (raw[si] as u32 * 299 + raw[si + 1] as u32 * 587 + raw[si + 2] as u32 * 114) / 1000;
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

pub(super) fn upscale_for_ocr(img: RgbaImage) -> RgbaImage {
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
