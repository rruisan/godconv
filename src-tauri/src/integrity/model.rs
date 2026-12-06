//! Tipos del informe de integridad que viajan a la interfaz y se guardan en caché.

use serde::{Deserialize, Serialize};

/// Veredicto de un archivo, ordenado de mejor a peor (`max` da el peor de varios).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    /// Se leyó y decodificó entero sin errores.
    Ok,
    /// Detalles que no suelen notarse (un error suelto, duraciones algo distintas…).
    Warning,
    /// Daños que se ven o se oyen: saltos, trozos repetidos, cortes, piezas corruptas.
    Damaged,
    /// Ni siquiera se puede abrir o no tiene nada reproducible.
    Unreadable,
}

impl Verdict {
    pub fn label(self) -> &'static str {
        match self {
            Verdict::Ok => tr_str!("Sin problemas", "No problems"),
            Verdict::Warning => tr_str!("Con avisos", "With warnings"),
            Verdict::Damaged => tr_str!("Dañado", "Damaged"),
            Verdict::Unreadable => tr_str!("Ilegible", "Unreadable"),
        }
    }
}

/// Cuánto se mira. Cada nivel incluye lo del anterior.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum Depth {
    /// Contenedor + línea de tiempo de todos los paquetes + decodificación por muestras.
    Quick,
    /// Además decodifica el vídeo entero saltando lo que no afecta a otros fotogramas
    /// (fotogramas no referenciados y filtro de desbloqueo). El audio se decodifica entero.
    #[default]
    Standard,
    /// Decodificación completa de cada fotograma, con comprobación de CRC donde la haya.
    Thorough,
}

impl Depth {
    pub fn parse(value: &str) -> Depth {
        match value.trim().to_ascii_lowercase().as_str() {
            "quick" | "rapida" | "rápida" => Depth::Quick,
            "thorough" | "full" | "fondo" => Depth::Thorough,
            _ => Depth::Standard,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum IssueKind {
    /// ffprobe/ffmpeg no pueden abrir el archivo.
    Unreadable,
    /// El archivo acaba antes de lo que dice su cabecera, o falta el final de una pista.
    Truncated,
    /// El tamaño en disco no coincide con el esperado.
    SizeMismatch,
    /// Sin pistas de vídeo ni audio.
    NoStreams,
    /// Una pista declarada no trae ningún paquete.
    EmptyStream,
    /// Las marcas de tiempo vuelven atrás: trozos repetidos o solapados.
    TimestampRegression,
    /// Las marcas de tiempo saltan hacia delante: falta un trozo.
    TimestampGap,
    /// El contenedor marca paquetes como corruptos.
    CorruptPacket,
    /// Errores del lector del contenedor (estructura rota).
    ContainerErrors,
    /// Errores al decodificar imagen o sonido.
    DecodeErrors,
    /// Ningún fotograma clave: no se puede empezar a reproducir.
    NoKeyframes,
    /// Duración distinta de la del original (pistas extraídas, conversiones).
    DurationMismatch,
    /// Subtítulo sin frases legibles.
    SubtitleEmpty,
    /// Frases con tiempos imposibles o desordenados.
    SubtitleTiming,
    /// Texto con caracteres irreconocibles (codificación equivocada).
    SubtitleEncoding,
    /// Frases más allá del final del vídeo (FPS u origen equivocados).
    SubtitleOutOfRange,
    /// Estructura de un subtítulo de imagen (PGS) rota.
    SubtitleStructure,
    /// Piezas del torrent cuyo hash no coincide con el original.
    PieceHashMismatch,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Issue {
    pub kind: IssueKind,
    pub severity: Verdict,
    /// Pista afectada en texto (`vídeo`, `audio 2`…), si aplica.
    pub stream: Option<String>,
    /// Segundo de la reproducción donde empieza el problema.
    pub at_secs: Option<f64>,
    /// Segundo donde acaba (para zonas).
    pub end_secs: Option<f64>,
    /// Cuántas veces se vio (paquetes, mensajes de error…).
    pub count: u32,
    pub detail: String,
}

impl Issue {
    pub fn new(kind: IssueKind, severity: Verdict, detail: impl Into<String>) -> Self {
        Self {
            kind,
            severity,
            stream: None,
            at_secs: None,
            end_secs: None,
            count: 1,
            detail: detail.into(),
        }
    }

    pub fn on(mut self, stream: impl Into<String>) -> Self {
        self.stream = Some(stream.into());
        self
    }

    pub fn at(mut self, start: f64, end: Option<f64>) -> Self {
        self.at_secs = Some(start);
        self.end_secs = end;
        self
    }

    pub fn times(mut self, count: u32) -> Self {
        self.count = count.max(1);
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FileKind {
    Video,
    Audio,
    Subtitle,
    Other,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IntegrityReport {
    pub path: String,
    pub name: String,
    pub kind: FileKind,
    pub verdict: Verdict,
    pub depth: Depth,
    pub duration_secs: Option<f64>,
    pub size: u64,
    pub issues: Vec<Issue>,
    /// Una frase para la interfaz.
    pub summary: String,
    /// Segundos Unix de cuándo se comprobó.
    pub checked_at: u64,
    pub elapsed_ms: u64,
}

impl IntegrityReport {
    pub fn is_bad(&self) -> bool {
        self.verdict >= Verdict::Damaged
    }
}

/// Máximo de problemas que se guardan por archivo; el resto se resume en el contador.
pub(crate) const MAX_ISSUES: usize = 40;

/// El peor veredicto entre los problemas (sin problemas: `Ok`).
pub(crate) fn worst(issues: &[Issue]) -> Verdict {
    issues
        .iter()
        .map(|issue| issue.severity)
        .max()
        .unwrap_or(Verdict::Ok)
}

/// `1:02:03` o `12:34` para enseñar en qué momento está algo.
pub fn clock(secs: f64) -> String {
    let total = secs.max(0.0).round() as u64;
    let (h, m, s) = (total / 3600, (total / 60) % 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Resumen legible de un informe: lo peor primero y dónde.
pub(crate) fn summarize(verdict: Verdict, issues: &[Issue]) -> String {
    if verdict == Verdict::Ok {
        return Verdict::Ok.label().into();
    }
    let mut sorted: Vec<&Issue> = issues.iter().filter(|i| i.severity == verdict).collect();
    sorted.sort_by(|a, b| {
        a.at_secs
            .unwrap_or(f64::MAX)
            .total_cmp(&b.at_secs.unwrap_or(f64::MAX))
    });
    let Some(first) = sorted.first() else {
        return verdict.label().into();
    };
    let mut text = first.detail.clone();
    let places: Vec<String> = sorted
        .iter()
        .filter_map(|i| i.at_secs)
        .take(4)
        .map(clock)
        .collect();
    if !places.is_empty() && first.at_secs.is_some() {
        text.push_str(&tr!(" (en {}", " (at {}", places.join(", ")));
        let more = sorted.iter().filter(|i| i.at_secs.is_some()).count();
        if more > places.len() {
            text.push_str(&tr!(
                " y {} sitios más",
                " and {} more places",
                more - places.len()
            ));
        }
        text.push(')');
    }
    if sorted.len() > 1 && first.at_secs.is_none() {
        text.push_str(&tr!(
            " · y {} problemas más",
            " · and {} more problems",
            sorted.len() - 1
        ));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verdicts_order_from_good_to_bad() {
        assert!(Verdict::Ok < Verdict::Warning);
        assert!(Verdict::Warning < Verdict::Damaged);
        assert!(Verdict::Damaged < Verdict::Unreadable);
        assert_eq!(worst(&[]), Verdict::Ok);
    }

    #[test]
    fn clock_formats_hours_only_when_needed() {
        assert_eq!(clock(5.0), "0:05");
        assert_eq!(clock(754.4), "12:34");
        assert_eq!(clock(3723.0), "1:02:03");
    }

    #[test]
    fn summary_lists_where_the_damage_is() {
        let issues = vec![
            Issue::new(
                IssueKind::DecodeErrors,
                Verdict::Damaged,
                "Vídeo con errores",
            )
            .at(754.0, None),
            Issue::new(
                IssueKind::DecodeErrors,
                Verdict::Damaged,
                "Vídeo con errores",
            )
            .at(60.0, None),
            Issue::new(IssueKind::TimestampGap, Verdict::Warning, "hueco").at(1.0, None),
        ];
        let text = summarize(Verdict::Damaged, &issues);
        assert_eq!(text, "Vídeo con errores (en 1:00, 12:34)");
    }

    #[test]
    fn summary_in_english() {
        crate::i18n::tests::english();
        assert_eq!(summarize(Verdict::Ok, &[]), "No problems");
        let issues = vec![
            Issue::new(IssueKind::DecodeErrors, Verdict::Damaged, "x").at(60.0, None),
            Issue::new(IssueKind::DecodeErrors, Verdict::Damaged, "x").at(754.0, None),
        ];
        assert_eq!(summarize(Verdict::Damaged, &issues), "x (at 1:00, 12:34)");
    }
}
