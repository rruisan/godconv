use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartJobsRequest {
    pub files: Vec<String>,
    pub mode: String,
    pub output_format: String,
    pub quality: String,
    pub output_dir: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobStarted {
    pub id: String,
    pub input: String,
    pub output: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobProgress {
    pub id: String,
    pub percent: f32,
    pub eta_secs: Option<u64>,
    pub encoded_ms: i64,
    pub elapsed_secs: u64,
    pub stage: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobDone {
    pub id: String,
    pub ok: bool,
    pub error: Option<String>,
    pub output_path: Option<String>,
    /// Comprobación del archivo de salida (se decodifica entero y se compara con el original).
    pub integrity: Option<crate::integrity::IntegrityReport>,
}
