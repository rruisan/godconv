//! Cruza las palabras de Whisper con los turnos de sherpa-onnx: cada palabra es de quien más
//! se solape con ella, las frases se parten donde cambia la voz y los cambios se marcan.
//!
//! Los tiempos de palabra de Whisper fallan unas décimas, así que en la frontera entre dos
//! voces suele caer alguna palabra del lado que no es. Esos restos cortos se devuelven a la
//! frase a la que pertenecen según la puntuación, salvo que sean una frase entera ("Sí.").

use std::collections::{HashMap, HashSet};

use super::diarize::Turn;
use super::words::{Segment, Word};
use crate::formats::subtitles::Cue;

/// Cómo se señala quién habla.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Marks {
    /// `[Hablante 1] Hola`, cada vez que cambia la voz.
    Label,
    /// Guion de diálogo: dos frases cortas seguidas de voces distintas comparten subtítulo,
    /// una por línea y cada una con su guion (`-Hola.` / `-Adiós.`).
    Dash,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Speakers {
    pub marks: Marks,
    /// Cuántas personas hay, si se sabe. `None`: que lo decida el agrupamiento.
    pub count: Option<u32>,
}

/// Una voz que en total habla menos que esto (y menos que [`MINOR_SPEAKER_SHARE`] de toda la
/// voz) se considera un grupo espurio (risas, música, la misma persona gritando) y sus turnos
/// pasan a la voz más cercana. Solo si no se ha dicho cuántas personas hay.
const MINOR_SPEAKER_MS: i64 = 3_000;
const MINOR_SPEAKER_SHARE: f64 = 0.015;
/// Una frase que no toca ningún turno es de la voz más cercana si está a menos de esto.
const NEAREST_TURN_MS: i64 = 1_500;
/// Un trozo de frase de hasta tantas palabras y menos de tanto tiempo no basta para partirla.
const WEAK_RUN_WORDS: usize = 2;
const WEAK_RUN_MS: i64 = 600;
/// Un subtítulo más corto no da tiempo a leerlo: se alarga si hay hueco antes del siguiente.
const MIN_CUE_MS: i64 = 800;
/// Límites para que dos frases compartan subtítulo con guiones (una línea cada una).
const DIALOGUE_GAP_MS: i64 = 1_000;
const DIALOGUE_MAX_MS: i64 = 7_000;
const DIALOGUE_LINE_CHARS: usize = 42;

/// Subtítulos con las voces marcadas. `None` si no se distingue a más de una persona: entonces
/// no hay nada que marcar y valen los subtítulos tal cual.
pub(super) fn mark_speakers(
    segments: &[Segment],
    turns: &[Turn],
    speakers: Speakers,
    language: &str,
) -> Option<Vec<Cue>> {
    let mut turns = turns.to_vec();
    turns.sort_by_key(|t| (t.start_ms, t.end_ms));
    if speakers.count.is_none() {
        absorb_minor_speakers(&mut turns);
    }
    let cues = attribute(segments, &turns);
    let distinct: HashSet<u32> = cues.iter().filter_map(|c| c.speaker).collect();
    if distinct.len() < 2 {
        return None;
    }
    Some(match speakers.marks {
        Marks::Label => label(cues, speaker_noun(language)),
        Marks::Dash => dialogue(cues),
    })
}

/// Un trozo de frase de una sola voz. `speaker` va numerado por orden de aparición (desde 0).
#[derive(Debug, Clone, PartialEq)]
struct Spoken {
    start_ms: i64,
    end_ms: i64,
    text: String,
    speaker: Option<u32>,
}

fn absorb_minor_speakers(turns: &mut [Turn]) {
    let mut totals: HashMap<u32, i64> = HashMap::new();
    for turn in turns.iter() {
        *totals.entry(turn.speaker).or_default() += turn.end_ms - turn.start_ms;
    }
    let speech: i64 = totals.values().sum();
    let limit = MINOR_SPEAKER_MS.max((speech as f64 * MINOR_SPEAKER_SHARE) as i64);
    let major: HashSet<u32> = totals
        .iter()
        .filter(|(_, total)| **total >= limit)
        .map(|(speaker, _)| *speaker)
        .collect();
    if major.is_empty() || major.len() == totals.len() {
        return;
    }
    let reference: Vec<Turn> = turns
        .iter()
        .filter(|t| major.contains(&t.speaker))
        .copied()
        .collect();
    for turn in turns.iter_mut().filter(|t| !major.contains(&t.speaker)) {
        if let Some(closest) = reference
            .iter()
            .min_by_key(|r| gap(r.start_ms, r.end_ms, turn.start_ms, turn.end_ms))
        {
            turn.speaker = closest.speaker;
        }
    }
}

fn attribute(segments: &[Segment], turns: &[Turn]) -> Vec<Spoken> {
    let longest = turns
        .iter()
        .map(|t| t.end_ms - t.start_ms)
        .max()
        .unwrap_or(0);
    let mut out = Vec::new();
    for segment in segments {
        let words = &segment.words;
        let mut found: Vec<Option<u32>> = words
            .iter()
            .map(|w| speaker_at(w.start_ms, w.end_ms, turns, longest))
            .collect();
        fill_gaps(&mut found);
        let labels: Option<Vec<u32>> = found.into_iter().collect();
        let Some(mut labels) = labels else {
            // Ninguna palabra toca un turno: toda la frase es de la voz más cercana, si la hay.
            out.push(Spoken {
                start_ms: segment.start_ms,
                end_ms: segment.end_ms,
                text: join(words),
                speaker: nearest_speaker(segment.start_ms, segment.end_ms, turns),
            });
            continue;
        };
        smooth(words, &mut labels);
        align_to_sentences(words, &mut labels);
        let runs = runs_of(&labels);
        for (index, run) in runs.iter().enumerate() {
            let start_ms = if index == 0 {
                segment.start_ms
            } else {
                words[run.from].start_ms
            };
            let end_ms = if index + 1 == runs.len() {
                segment.end_ms
            } else {
                words[run.to - 1].end_ms
            };
            out.push(Spoken {
                start_ms,
                end_ms: end_ms.max(start_ms),
                text: join(&words[run.from..run.to]),
                speaker: Some(run.speaker),
            });
        }
    }
    out.retain(|c| !c.text.is_empty());
    give_time_to_read(&mut out);
    number_by_appearance(&mut out);
    out
}

/// La voz que más se solapa con `[start, end)`. `turns` va ordenado por inicio y ninguno dura
/// más de `longest`, así que los que acaban antes se saltan sin mirarlos.
fn speaker_at(start: i64, end: i64, turns: &[Turn], longest: i64) -> Option<u32> {
    let end = end.max(start + 1);
    let first = turns.partition_point(|t| t.start_ms + longest <= start);
    let mut overlap: Vec<(u32, i64)> = Vec::new();
    for turn in turns[first..].iter().take_while(|t| t.start_ms < end) {
        let shared = end.min(turn.end_ms) - start.max(turn.start_ms);
        if shared <= 0 {
            continue;
        }
        match overlap.iter_mut().find(|(s, _)| *s == turn.speaker) {
            Some((_, total)) => *total += shared,
            None => overlap.push((turn.speaker, shared)),
        }
    }
    overlap
        .iter()
        .fold(
            None,
            |best: Option<(u32, i64)>, &(speaker, total)| match best {
                Some((_, top)) if top >= total => best,
                _ => Some((speaker, total)),
            },
        )
        .map(|(speaker, _)| speaker)
}

/// Las palabras que caen entre turnos son de la voz de antes (o de la de después si van al
/// principio de la frase).
fn fill_gaps(labels: &mut [Option<u32>]) {
    let mut last = None;
    for label in labels.iter_mut() {
        match label {
            Some(speaker) => last = Some(*speaker),
            None => *label = last,
        }
    }
    let mut next = None;
    for label in labels.iter_mut().rev() {
        match label {
            Some(speaker) => next = Some(*speaker),
            None => *label = next,
        }
    }
}

fn nearest_speaker(start: i64, end: i64, turns: &[Turn]) -> Option<u32> {
    turns
        .iter()
        .map(|t| (gap(t.start_ms, t.end_ms, start, end), t.speaker))
        .min_by_key(|(distance, _)| *distance)
        .filter(|(distance, _)| *distance <= NEAREST_TURN_MS)
        .map(|(_, speaker)| speaker)
}

/// Lo que separa dos tramos; 0 si se tocan o se solapan.
fn gap(a_start: i64, a_end: i64, b_start: i64, b_end: i64) -> i64 {
    (a_start.max(b_start) - a_end.min(b_end)).max(0)
}

#[derive(Debug, Clone, Copy)]
struct Run {
    from: usize,
    to: usize,
    speaker: u32,
}

fn runs_of(labels: &[u32]) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    for (index, &speaker) in labels.iter().enumerate() {
        match runs.last_mut() {
            Some(run) if run.speaker == speaker => run.to = index + 1,
            _ => runs.push(Run {
                from: index,
                to: index + 1,
                speaker,
            }),
        }
    }
    runs
}

/// Devuelve los trozos débiles a su vecino hasta que no quede ninguno. Cada vuelta junta al
/// menos dos trozos, así que termina.
fn smooth(words: &[Word], labels: &mut [u32]) {
    loop {
        let runs = runs_of(labels);
        let Some((run, speaker)) = (0..runs.len())
            .find_map(|index| absorb_into(words, &runs, index).map(|s| (runs[index], s)))
        else {
            return;
        };
        labels[run.from..run.to].fill(speaker);
    }
}

/// A qué voz pasa el trozo `index`, o `None` si se queda como está.
fn absorb_into(words: &[Word], runs: &[Run], index: usize) -> Option<u32> {
    let run = runs[index];
    let duration = words[run.to - 1].end_ms - words[run.from].start_ms;
    if run.to - run.from > WEAK_RUN_WORDS || duration >= WEAK_RUN_MS {
        return None;
    }
    let opens_sentence = run.from == 0 || ends_sentence(&words[run.from - 1].text);
    if opens_sentence && ends_sentence(&words[run.to - 1].text) {
        // Una frase entera, aunque sea corta: una respuesta de otra persona.
        return None;
    }
    let before = index.checked_sub(1).map(|i| runs[i].speaker);
    let after = runs.get(index + 1).map(|r| r.speaker);
    match (before, after) {
        // Si empieza frase va con lo que sigue; si no, termina la de antes.
        (Some(before), Some(after)) => Some(if opens_sentence { after } else { before }),
        (Some(only), None) | (None, Some(only)) => Some(only),
        (None, None) => None,
    }
}

/// Si un cambio de voz no cae en un final de frase pero hay uno a [`WEAK_RUN_WORDS`] palabras o
/// menos, se lleva ahí ("Nos vemos | mañana. Vale…" → "Nos vemos mañana. | Vale…"). Cada vuelta
/// deja una frontera en final de frase sin mover las demás, así que termina.
fn align_to_sentences(words: &[Word], labels: &mut [u32]) {
    loop {
        let runs = runs_of(labels);
        let shift = runs.windows(2).find_map(|pair| {
            let (before, after) = (pair[0], pair[1]);
            if ends_sentence(&words[before.to - 1].text) {
                return None;
            }
            // Hacia delante: la frase sigue en el trozo de después (sin llevárselo entero).
            let forward = (after.from..(after.from + WEAK_RUN_WORDS).min(after.to - 1))
                .find(|&i| ends_sentence(&words[i].text));
            // Hacia atrás: la frase nueva empezó ya en el trozo de antes (sin dejarlo vacío).
            let backward = (before
                .to
                .saturating_sub(WEAK_RUN_WORDS + 1)
                .max(before.from)..before.to - 1)
                .rev()
                .find(|&i| ends_sentence(&words[i].text));
            match (forward, backward) {
                (Some(f), Some(b)) if before.to - 1 - b < f + 1 - after.from => {
                    Some((b + 1, before.to, after.speaker))
                }
                (Some(f), _) => Some((after.from, f + 1, before.speaker)),
                (None, Some(b)) => Some((b + 1, before.to, after.speaker)),
                (None, None) => None,
            }
        });
        let Some((from, to, speaker)) = shift else {
            return;
        };
        labels[from..to].fill(speaker);
    }
}

fn ends_sentence(word: &str) -> bool {
    word.trim_end_matches(['"', '\'', '»', '”', '’', ')', ']'])
        .ends_with(['.', '?', '!', '…', '。', '？', '！'])
}

/// Las palabras unidas, sin el guion de diálogo que Whisper a veces pone él mismo: el cambio de
/// voz ya lo marca esto.
fn join(words: &[Word]) -> String {
    let text = words
        .iter()
        .map(|w| w.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    text.trim_start_matches(['-', '–', '—'])
        .trim_start()
        .to_string()
}

fn give_time_to_read(cues: &mut [Spoken]) {
    for index in 0..cues.len() {
        let limit = cues.get(index + 1).map_or(i64::MAX, |next| next.start_ms);
        let cue = &mut cues[index];
        if cue.end_ms - cue.start_ms < MIN_CUE_MS {
            cue.end_ms = (cue.start_ms + MIN_CUE_MS).min(limit).max(cue.end_ms);
        }
    }
}

/// "Hablante 1" es quien habla primero, aunque sherpa-onnx le haya dado otro número.
fn number_by_appearance(cues: &mut [Spoken]) {
    let mut order: HashMap<u32, u32> = HashMap::new();
    for cue in cues.iter_mut() {
        if let Some(speaker) = cue.speaker {
            let next = order.len() as u32;
            cue.speaker = Some(*order.entry(speaker).or_insert(next));
        }
    }
}

fn label(cues: Vec<Spoken>, noun: &str) -> Vec<Cue> {
    let mut last = None;
    cues.into_iter()
        .map(|cue| {
            let text = match cue.speaker {
                Some(speaker) if last != Some(speaker) => {
                    last = Some(speaker);
                    format!("[{noun} {}] {}", speaker + 1, cue.text)
                }
                _ => cue.text,
            };
            Cue {
                start_ms: cue.start_ms,
                end_ms: cue.end_ms,
                text,
            }
        })
        .collect()
}

fn dialogue(cues: Vec<Spoken>) -> Vec<Cue> {
    let mut out = Vec::with_capacity(cues.len());
    let mut index = 0;
    while index < cues.len() {
        let cue = &cues[index];
        if let Some(next) = cues.get(index + 1).filter(|next| can_share(cue, next)) {
            out.push(Cue {
                start_ms: cue.start_ms,
                end_ms: next.end_ms,
                text: format!("-{}\n-{}", cue.text, next.text),
            });
            index += 2;
            continue;
        }
        out.push(Cue {
            start_ms: cue.start_ms,
            end_ms: cue.end_ms,
            text: cue.text.clone(),
        });
        index += 1;
    }
    out
}

fn can_share(a: &Spoken, b: &Spoken) -> bool {
    let fits = |c: &Spoken| c.text.chars().count() <= DIALOGUE_LINE_CHARS && !c.text.contains('\n');
    matches!((a.speaker, b.speaker), (Some(x), Some(y)) if x != y)
        && b.start_ms - a.end_ms <= DIALOGUE_GAP_MS
        && b.end_ms - a.start_ms <= DIALOGUE_MAX_MS
        && fits(a)
        && fits(b)
}

/// La etiqueta en el idioma del subtítulo; si no se conoce, en inglés.
fn speaker_noun(language: &str) -> &'static str {
    let code = language.get(..2).unwrap_or(language).to_ascii_lowercase();
    match code.as_str() {
        "es" => "Hablante",
        "ca" => "Parlant",
        "gl" => "Falante",
        "pt" => "Orador",
        "fr" => "Intervenant",
        "it" => "Interlocutore",
        "de" => "Sprecher",
        "nl" => "Spreker",
        _ => "Speaker",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Una frase con palabras de `ms` milisegundos seguidas, empezando en `start`.
    fn segment(start: i64, text: &str, ms: i64) -> Segment {
        let words: Vec<Word> = text
            .split_whitespace()
            .enumerate()
            .map(|(i, w)| Word {
                start_ms: start + i as i64 * ms,
                end_ms: start + (i as i64 + 1) * ms,
                text: w.into(),
            })
            .collect();
        Segment {
            start_ms: start,
            end_ms: words.last().map_or(start, |w| w.end_ms),
            words,
        }
    }

    fn turn(start_ms: i64, end_ms: i64, speaker: u32) -> Turn {
        Turn {
            start_ms,
            end_ms,
            speaker,
        }
    }

    const LABEL: Speakers = Speakers {
        marks: Marks::Label,
        count: None,
    };

    fn texts(cues: &[Cue]) -> Vec<&str> {
        cues.iter().map(|c| c.text.as_str()).collect()
    }

    #[test]
    fn splits_a_phrase_where_the_voice_changes() {
        // 8 palabras de 500 ms: las 4 primeras de una voz y las 4 últimas de otra.
        let segments = [segment(
            0,
            "Hola, ¿qué tal estás? Muy bien, gracias Ana.",
            500,
        )];
        let turns = [turn(0, 2_000, 7), turn(2_000, 4_000, 3)];
        let cues = mark_speakers(&segments, &turns, LABEL, "es").unwrap();
        assert_eq!(
            texts(&cues),
            [
                "[Hablante 1] Hola, ¿qué tal estás?",
                "[Hablante 2] Muy bien, gracias Ana."
            ]
        );
        assert_eq!((cues[0].start_ms, cues[0].end_ms), (0, 2_000));
        assert_eq!((cues[1].start_ms, cues[1].end_ms), (2_000, 4_000));
    }

    #[test]
    fn labels_only_when_the_voice_changes() {
        let segments = [
            segment(0, "Primera frase.", 500),
            segment(1_000, "Sigo yo.", 500),
            segment(3_000, "Ahora otra persona.", 500),
        ];
        let turns = [turn(0, 2_000, 0), turn(3_000, 4_500, 1)];
        let cues = mark_speakers(&segments, &turns, LABEL, "en").unwrap();
        assert_eq!(
            texts(&cues),
            [
                "[Speaker 1] Primera frase.",
                "Sigo yo.",
                "[Speaker 2] Ahora otra persona."
            ]
        );
    }

    #[test]
    fn hands_boundary_words_back_to_their_sentence() {
        // "mañana." es de la primera voz, pero su tiempo cae ya en el turno de la segunda.
        let segments = [segment(0, "Nos vemos mañana. Vale, hasta luego.", 400)];
        let turns = [turn(0, 750, 0), turn(750, 2_400, 1)];
        let cues = mark_speakers(&segments, &turns, LABEL, "es").unwrap();
        assert_eq!(
            texts(&cues),
            [
                "[Hablante 1] Nos vemos mañana.",
                "[Hablante 2] Vale, hasta luego."
            ]
        );
    }

    #[test]
    fn keeps_a_short_reply_that_is_a_whole_sentence() {
        let segments = [segment(0, "¿Vienes? Sí. Pues vamos ya.", 300)];
        let turns = [turn(0, 300, 0), turn(300, 600, 1), turn(600, 1_500, 0)];
        let cues = mark_speakers(&segments, &turns, LABEL, "es").unwrap();
        assert_eq!(
            texts(&cues),
            [
                "[Hablante 1] ¿Vienes?",
                "[Hablante 2] Sí.",
                "[Hablante 1] Pues vamos ya."
            ]
        );
    }

    #[test]
    fn single_voice_needs_no_marks() {
        let segments = [
            segment(0, "Solo hablo yo.", 500),
            segment(2_000, "Y sigo.", 500),
        ];
        let turns = [turn(0, 1_500, 4), turn(2_000, 3_000, 4)];
        assert!(mark_speakers(&segments, &turns, LABEL, "es").is_none());
        assert!(mark_speakers(&segments, &[], LABEL, "es").is_none());
    }

    #[test]
    fn folds_spurious_voices_unless_the_count_is_known() {
        let segments = [
            segment(0, "Una frase larga de la primera persona.", 1_000),
            segment(7_000, "Ja.", 500),
            segment(8_000, "Y esto lo dice la segunda persona.", 1_000),
        ];
        let turns = [
            turn(0, 7_000, 0),
            turn(7_000, 7_500, 2),
            turn(8_000, 15_000, 1),
        ];
        let auto = mark_speakers(&segments, &turns, LABEL, "es").unwrap();
        assert_eq!(auto[1].text, "Ja.", "la voz de 0,5 s pasa a la más cercana");
        let known = Speakers {
            marks: Marks::Label,
            count: Some(3),
        };
        let kept = mark_speakers(&segments, &turns, known, "es").unwrap();
        assert_eq!(kept[1].text, "[Hablante 2] Ja.");
        assert_eq!(
            kept[2].text,
            "[Hablante 3] Y esto lo dice la segunda persona."
        );
    }

    #[test]
    fn phrases_between_turns_go_to_the_nearest_voice() {
        let segments = [
            segment(0, "Empiezo yo.", 500),
            segment(1_500, "Hueco.", 500),
            segment(10_000, "Lejos de todo.", 500),
            segment(20_000, "Contesto yo.", 500),
        ];
        let turns = [turn(0, 1_000, 0), turn(20_000, 21_000, 1)];
        let cues = mark_speakers(&segments, &turns, LABEL, "es").unwrap();
        assert_eq!(
            texts(&cues),
            [
                "[Hablante 1] Empiezo yo.",
                "Hueco.",
                "Lejos de todo.",
                "[Hablante 2] Contesto yo."
            ]
        );
    }

    #[test]
    fn dash_pairs_short_exchanges_only() {
        let segments = [
            segment(0, "¿Vienes?", 500),
            segment(800, "Ahora voy.", 500),
            segment(
                5_000,
                "Esta frase es demasiado larga para compartir línea con nadie.",
                300,
            ),
            segment(9_000, "Vale.", 500),
        ];
        let turns = [
            turn(0, 500, 0),
            turn(800, 1_800, 1),
            turn(5_000, 8_000, 0),
            turn(9_000, 9_500, 1),
        ];
        let dash = Speakers {
            marks: Marks::Dash,
            count: Some(2),
        };
        let cues = mark_speakers(&segments, &turns, dash, "es").unwrap();
        assert_eq!(
            texts(&cues),
            [
                "-¿Vienes?\n-Ahora voy.",
                "Esta frase es demasiado larga para compartir línea con nadie.",
                "Vale."
            ]
        );
        assert_eq!((cues[0].start_ms, cues[0].end_ms), (0, 1_800));
    }

    #[test]
    fn drops_whispers_own_dialogue_dash() {
        let segments = [segment(0, "Hola. - Adiós.", 500)];
        let turns = [turn(0, 500, 0), turn(500, 1_500, 1)];
        let cues = mark_speakers(&segments, &turns, LABEL, "es").unwrap();
        assert_eq!(texts(&cues), ["[Hablante 1] Hola.", "[Hablante 2] Adiós."]);
    }

    #[test]
    fn short_cues_get_time_to_be_read() {
        let segments = [
            segment(0, "Sí.", 200),
            segment(2_000, "No.", 200),
            segment(2_500, "Tal vez.", 200),
        ];
        let turns = [
            turn(0, 200, 0),
            turn(2_000, 2_200, 1),
            turn(2_500, 2_900, 0),
        ];
        let cues = mark_speakers(&segments, &turns, LABEL, "es").unwrap();
        assert_eq!(cues[0].end_ms, 800, "hay hueco: se alarga");
        assert_eq!(cues[1].end_ms, 2_500, "hasta donde empieza el siguiente");
    }

    #[test]
    fn overlap_decides_and_ties_keep_the_first() {
        let turns = [turn(0, 1_000, 0), turn(500, 2_000, 1)];
        let longest = 1_500;
        assert_eq!(speaker_at(0, 600, &turns, longest), Some(0));
        assert_eq!(speaker_at(700, 1_500, &turns, longest), Some(1));
        assert_eq!(speaker_at(500, 1_000, &turns, longest), Some(0), "empate");
        assert_eq!(speaker_at(2_500, 3_000, &turns, longest), None);
    }

    #[test]
    fn speaker_noun_follows_the_language() {
        assert_eq!(speaker_noun("es"), "Hablante");
        assert_eq!(speaker_noun("pt-BR"), "Orador");
        assert_eq!(speaker_noun("und"), "Speaker");
        assert_eq!(speaker_noun(""), "Speaker");
    }
}
