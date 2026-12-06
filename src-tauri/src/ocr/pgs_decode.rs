use std::collections::HashMap;

use image::RgbaImage;

#[derive(Clone)]
pub struct PgsFrame {
    pub start_ms: i64,
    pub image: Option<RgbaImage>,
}

/// Decodifica el SUP entregando cada display set según se genera.
///
/// `on_frame` puede bloquear: eso frena el decodificador y mantiene acotada la
/// memoria, porque los bitmaps se liberan en cuanto el consumidor los procesa.
pub fn decode_sup_streaming(
    data: &[u8],
    mut progress: impl FnMut(f32, i64),
    mut on_frame: impl FnMut(PgsFrame) -> Result<(), String>,
) -> Result<(), String> {
    // El escaneo es un recorrido lineal casi gratis frente al rasterizado, así
    // que apenas ocupa barra: si no, el ETA arranca absurdamente optimista.
    let segments = scan_segments(data, &mut |frac, ms| progress(frac * 0.01, ms));
    if segments.is_empty() {
        return Err(tr_str!(
            "No se encontraron segmentos PGS (cabecera PG) en el archivo.",
            "No PGS segments (PG header) were found in the file."
        )
        .into());
    }
    build_frames_streaming(
        &segments,
        &mut |frac, ms| progress(0.01 + 0.99 * frac, ms),
        &mut on_frame,
    )
}

struct Segment<'a> {
    pts: u32,
    kind: u8,
    payload: &'a [u8],
}

fn scan_segments<'a>(data: &'a [u8], progress: &mut impl FnMut(f32, i64)) -> Vec<Segment<'a>> {
    let mut out = Vec::new();
    let mut i = 0usize;
    let mut last = 0usize;
    let total = data.len().max(1);
    while i + 13 <= data.len() {
        if data[i] != b'P' || data[i + 1] != b'G' {
            i += 1;
            continue;
        }
        let pts = u32::from_be_bytes(data[i + 2..i + 6].try_into().unwrap());
        let kind = data[i + 10];
        let size = u16::from_be_bytes(data[i + 11..i + 13].try_into().unwrap()) as usize;
        let start = i + 13;
        if start.saturating_add(size) > data.len() {
            i += 2;
            continue;
        }
        if matches!(kind, 0x14 | 0x15 | 0x16 | 0x17 | 0x80) {
            out.push(Segment {
                pts,
                kind,
                payload: &data[start..start + size],
            });
        }
        i = start + size;
        if i.saturating_sub(last) > total / 40 {
            last = i;
            progress(i as f32 / total as f32, (pts as i64) / 90);
        }
    }
    progress(1.0, 0);
    out
}

struct ObjectBuf {
    width: u16,
    height: u16,
    rle: Vec<u8>,
}

struct Palette {
    entries: HashMap<u8, [u8; 4]>,
}

struct CompObj {
    id: u16,
    x: u16,
    y: u16,
}

struct Pcs {
    width: u16,
    height: u16,
    objects: Vec<CompObj>,
    palette_id: u8,
}

fn build_frames_streaming(
    segments: &[Segment<'_>],
    progress: &mut impl FnMut(f32, i64),
    on_frame: &mut impl FnMut(PgsFrame) -> Result<(), String>,
) -> Result<(), String> {
    let mut palettes: HashMap<u8, Palette> = HashMap::new();
    let mut objects: HashMap<u16, ObjectBuf> = HashMap::new();
    let mut current_pcs: Option<(u32, Pcs)> = None;
    let total = segments.len().max(1);

    for (index, seg) in segments.iter().enumerate() {
        match seg.kind {
            0x16 => {
                if pcs_is_epoch_start(seg.payload) {
                    palettes.clear();
                    objects.clear();
                }
                current_pcs = parse_pcs(seg.payload).map(|pcs| (seg.pts, pcs));
            }
            0x14 => {
                if let Some((id, pal)) = parse_palette(seg.payload) {
                    // Dentro de una época, un PDS puede traer solo las entradas que cambian.
                    palettes
                        .entry(id)
                        .or_insert_with(|| Palette {
                            entries: HashMap::new(),
                        })
                        .entries
                        .extend(pal.entries);
                }
            }
            0x15 => {
                parse_ods(seg.payload, &mut objects);
            }
            0x80 => {
                let frame = match current_pcs.take() {
                    Some((pts, pcs)) => PgsFrame {
                        start_ms: (pts as i64) / 90,
                        image: render_pcs(&pcs, &palettes, &objects),
                    },
                    None => PgsFrame {
                        start_ms: (seg.pts as i64) / 90,
                        image: None,
                    },
                };
                on_frame(frame)?;
            }
            _ => {}
        }
        if index % 6 == 0 || index + 1 == total {
            progress(index as f32 / total as f32, (seg.pts as i64) / 90);
        }
    }
    progress(1.0, 0);
    Ok(())
}

fn pcs_is_epoch_start(payload: &[u8]) -> bool {
    payload.get(7).copied().unwrap_or(0) == 0x80
}

fn parse_pcs(payload: &[u8]) -> Option<Pcs> {
    if payload.len() < 11 {
        return None;
    }
    let width = u16::from_be_bytes(payload[0..2].try_into().ok()?);
    let height = u16::from_be_bytes(payload[2..4].try_into().ok()?);
    let palette_id = payload[9];
    let count = payload[10] as usize;
    let mut objects = Vec::new();
    let mut i = 11;
    for _ in 0..count {
        if i + 8 > payload.len() {
            break;
        }
        let id = u16::from_be_bytes(payload[i..i + 2].try_into().ok()?);
        let cropped = payload[i + 3] & 0x80 != 0;
        let x = u16::from_be_bytes(payload[i + 4..i + 6].try_into().ok()?);
        let y = u16::from_be_bytes(payload[i + 6..i + 8].try_into().ok()?);
        i += 8;
        if cropped {
            i += 8;
        }
        objects.push(CompObj { id, x, y });
    }
    Some(Pcs {
        width,
        height,
        objects,
        palette_id,
    })
}

fn parse_palette(payload: &[u8]) -> Option<(u8, Palette)> {
    if payload.len() < 2 {
        return None;
    }
    let id = payload[0];
    let mut entries = HashMap::new();
    let mut i = 2;
    while i + 5 <= payload.len() {
        let pid = payload[i];
        let y = payload[i + 1] as i32;
        let cr = payload[i + 2] as i32;
        let cb = payload[i + 3] as i32;
        let a = payload[i + 4];
        entries.insert(pid, ycrcb_to_rgba(y, cr, cb, a));
        i += 5;
    }
    Some((id, Palette { entries }))
}

fn parse_ods(payload: &[u8], objects: &mut HashMap<u16, ObjectBuf>) {
    if payload.len() < 4 {
        return;
    }
    let id = u16::from_be_bytes(payload[0..2].try_into().unwrap());
    let seq = payload[3];
    let first = seq & 0x80 != 0;
    if first {
        if payload.len() < 11 {
            return;
        }
        let width = u16::from_be_bytes(payload[7..9].try_into().unwrap());
        let height = u16::from_be_bytes(payload[9..11].try_into().unwrap());
        let rle = payload[11..].to_vec();
        objects.insert(id, ObjectBuf { width, height, rle });
    } else if let Some(obj) = objects.get_mut(&id) {
        obj.rle.extend_from_slice(&payload[4..]);
    }
}

fn ycrcb_to_rgba(y: i32, cr: i32, cb: i32, a: u8) -> [u8; 4] {
    let y = y.saturating_sub(16);
    let cr = cr - 128;
    let cb = cb - 128;
    let r = (298 * y + 459 * cr + 128) >> 8;
    let g = (298 * y - 55 * cb - 136 * cr + 128) >> 8;
    let b = (298 * y + 541 * cb + 128) >> 8;
    [
        r.clamp(0, 255) as u8,
        g.clamp(0, 255) as u8,
        b.clamp(0, 255) as u8,
        a,
    ]
}

fn decode_rle(data: &[u8], width: usize, height: usize) -> Vec<u8> {
    let mut out = vec![0u8; width.saturating_mul(height)];
    if width == 0 || height == 0 {
        return out;
    }
    let mut x = 0usize;
    let mut y = 0usize;
    let mut i = 0usize;
    while i < data.len() && y < height {
        let b0 = data[i];
        i += 1;
        if b0 != 0 {
            put_run(&mut out, &mut x, &mut y, width, height, 1, b0);
            continue;
        }
        if i >= data.len() {
            break;
        }
        let b1 = data[i];
        i += 1;
        if b1 == 0 {
            x = 0;
            y += 1;
            continue;
        }
        match b1 >> 6 {
            0 => put_run(
                &mut out,
                &mut x,
                &mut y,
                width,
                height,
                (b1 & 0x3F) as usize,
                0,
            ),
            1 => {
                if i >= data.len() {
                    break;
                }
                let b2 = data[i];
                i += 1;
                let count = (((b1 as usize) & 0x3F) << 8) | b2 as usize;
                put_run(&mut out, &mut x, &mut y, width, height, count, 0);
            }
            2 => {
                if i >= data.len() {
                    break;
                }
                let color = data[i];
                i += 1;
                put_run(
                    &mut out,
                    &mut x,
                    &mut y,
                    width,
                    height,
                    (b1 & 0x3F) as usize,
                    color,
                );
            }
            _ => {
                if i + 1 >= data.len() {
                    break;
                }
                let b2 = data[i];
                i += 1;
                let color = data[i];
                i += 1;
                let count = (((b1 as usize) & 0x3F) << 8) | b2 as usize;
                put_run(&mut out, &mut x, &mut y, width, height, count, color);
            }
        }
    }
    out
}

fn put_run(
    out: &mut [u8],
    x: &mut usize,
    y: &mut usize,
    w: usize,
    h: usize,
    count: usize,
    color: u8,
) {
    for _ in 0..count {
        if *y >= h {
            return;
        }
        if *x >= w {
            *x = 0;
            *y += 1;
            if *y >= h {
                return;
            }
        }
        out[*y * w + *x] = color;
        *x += 1;
    }
}

fn render_pcs(
    pcs: &Pcs,
    palettes: &HashMap<u8, Palette>,
    objects: &HashMap<u16, ObjectBuf>,
) -> Option<RgbaImage> {
    if pcs.objects.is_empty() {
        return None;
    }
    let palette = palettes.get(&pcs.palette_id);
    let plane_w = pcs.width as usize;
    let plane_h = pcs.height as usize;
    let mut decoded: Vec<(&CompObj, usize, usize, Vec<u8>)> = Vec::new();
    let mut min_x = usize::MAX;
    let mut min_y = usize::MAX;
    let mut max_x = 0usize;
    let mut max_y = 0usize;
    for obj in &pcs.objects {
        let Some(buf) = objects.get(&obj.id) else {
            continue;
        };
        let ow = buf.width as usize;
        let oh = buf.height as usize;
        if ow == 0 || oh == 0 {
            continue;
        }
        let ox = obj.x as usize;
        let oy = obj.y as usize;
        if plane_w > 0 && ox >= plane_w {
            continue;
        }
        if plane_h > 0 && oy >= plane_h {
            continue;
        }
        let clip_w = if plane_w > 0 {
            ow.min(plane_w - ox)
        } else {
            ow
        };
        let clip_h = if plane_h > 0 {
            oh.min(plane_h - oy)
        } else {
            oh
        };
        if clip_w == 0 || clip_h == 0 {
            continue;
        }
        let indexed = decode_rle(&buf.rle, ow, oh);
        min_x = min_x.min(ox);
        min_y = min_y.min(oy);
        max_x = max_x.max(ox + clip_w);
        max_y = max_y.max(oy + clip_h);
        decoded.push((obj, ow, oh, indexed));
    }
    if decoded.is_empty() || min_x >= max_x || min_y >= max_y {
        return None;
    }
    let pad = 8usize;
    let x0 = min_x.saturating_sub(pad);
    let y0 = min_y.saturating_sub(pad);
    let w = (max_x + pad).saturating_sub(x0).max(1);
    let h = (max_y + pad).saturating_sub(y0).max(1);
    if w.saturating_mul(h) > 8_000_000 {
        return None;
    }
    let mut rgba = vec![0u8; w * h * 4];
    for (obj, ow, oh, indexed) in &decoded {
        let ox = obj.x as usize;
        let oy = obj.y as usize;
        for py in 0..*oh {
            for px in 0..*ow {
                let dx = ox + px - x0;
                let dy = oy + py - y0;
                if dx >= w || dy >= h {
                    continue;
                }
                let idx = indexed[py * ow + px];
                // Una entrada que la paleta no define es transparente (así lo
                // pinta cualquier reproductor); pintarla opaca tapa el texto.
                let color = match palette {
                    Some(p) => p.entries.get(&idx).copied().unwrap_or([0, 0, 0, 0]),
                    None => [255, 255, 255, if idx == 0 { 0 } else { 255 }],
                };
                if color[3] == 0 {
                    continue;
                }
                let di = (dy * w + dx) * 4;
                rgba[di] = color[0];
                rgba[di + 1] = color[1];
                rgba[di + 2] = color[2];
                rgba[di + 3] = color[3];
            }
        }
    }
    RgbaImage::from_raw(w as u32, h as u32, rgba)
}
