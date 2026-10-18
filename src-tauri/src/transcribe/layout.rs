//! Dónde vive el motor de voz y qué se descarga.

use std::path::{Path, PathBuf};

use tauri::{AppHandle, Manager};

/// Versión de whisper.cpp con binarios para Windows publicados.
const RELEASE: &str = "https://github.com/ggml-org/whisper.cpp/releases/download/b5454";
pub(super) const CUDA_ZIP: (&str, u64) = ("whisper-bin-win-cuda-12.4.0-x64.zip", 684_913_404);
pub(super) const CPU_ZIP: (&str, u64) = ("whisper-bin-x64.zip", 5_523_979);
/// large-v3-turbo cuantizado a 5 bits: casi la calidad de large-v3 en la mitad de VRAM.
pub(super) const MODEL: (&str, u64) = ("ggml-large-v3-turbo-q5_0.bin", 574_041_195);
pub(super) const MODEL_URL: &str =
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q5_0.bin";
/// Detector de voz: evita transcribir música y silencios (y las alucinaciones que provocan).
pub(super) const VAD: (&str, u64) = ("ggml-silero-v5.1.2.bin", 885_098);
pub(super) const VAD_URL: &str =
    "https://huggingface.co/ggml-org/whisper-vad/resolve/main/ggml-silero-v5.1.2.bin";

pub(super) fn release_url(file: &str) -> String {
    format!("{RELEASE}/{file}")
}

pub(super) struct Layout {
    pub root: PathBuf,
}

impl Layout {
    pub fn of(app: &AppHandle) -> Self {
        let base = app
            .path()
            .app_local_data_dir()
            .unwrap_or_else(|_| std::env::temp_dir().join("godconv"));
        Self {
            root: base.join("whisper"),
        }
    }

    pub fn engine_dir(&self) -> PathBuf {
        self.root.join("engine")
    }
    pub fn exe(&self) -> PathBuf {
        self.engine_dir().join("whisper-cli.exe")
    }
    pub fn model(&self) -> PathBuf {
        self.root.join("models").join(MODEL.0)
    }
    pub fn vad(&self) -> PathBuf {
        self.root.join("models").join(VAD.0)
    }
    pub fn tmp(&self) -> PathBuf {
        self.root.join("tmp")
    }

    pub fn is_installed(&self) -> bool {
        is_file(&self.exe()) && is_file(&self.model()) && is_file(&self.vad())
    }
}

fn is_file(path: &Path) -> bool {
    path.is_file()
}

/// Con driver NVIDIA hay `nvcuda.dll`; el build CUDA pesa 685 MB, el de CPU 5 MB.
pub(super) fn has_nvidia() -> bool {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    Path::new(&root)
        .join("System32")
        .join("nvcuda.dll")
        .is_file()
}

/// Solo lo necesario del zip: el resto son pruebas, ejemplos y librerías que no se usan.
pub(super) fn wanted_in_zip(file_name: &str) -> bool {
    let name = file_name.to_ascii_lowercase();
    name == "whisper-cli.exe"
        || name == "whisper.dll"
        || (name.starts_with("ggml") && name.ends_with(".dll"))
        || (name.ends_with(".dll") && (name.starts_with("cublas") || name.starts_with("cudart")))
}

#[cfg(test)]
mod tests {
    use super::wanted_in_zip;

    #[test]
    fn keeps_only_runtime_files() {
        for name in [
            "whisper-cli.exe",
            "whisper.dll",
            "ggml-cuda.dll",
            "ggml-cpu-haswell.dll",
            "cublasLt64_12.dll",
            "cudart64_12.dll",
        ] {
            assert!(wanted_in_zip(name), "{name}");
        }
        for name in [
            "main.exe",
            "SDL2.dll",
            "nvrtc64_120_0.dll",
            "llama.dll",
            "whisper-server.exe",
        ] {
            assert!(!wanted_in_zip(name), "{name}");
        }
    }
}
