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

/// Separador de hablantes: sherpa-onnx en CPU. Solo se descarga si alguien lo pide.
const SHERPA: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download";
/// Build `MT`: lleva el runtime de C++ dentro y no pide instalar Visual C++.
pub(super) const DIARIZER_TAR: (&str, u64) = (
    "sherpa-onnx-v1.13.8-win-x64-shared-MT-Release-no-tts.tar.bz2",
    23_271_851,
);
/// Qué tramos tienen voz y cuántas personas hablan a la vez en cada uno (pyannote 3.0).
pub(super) const SEGMENTATION_TAR: (&str, u64) =
    ("sherpa-onnx-pyannote-segmentation-3-0.tar.bz2", 6_958_444);
/// Huella de cada voz para agrupar tramos por persona. Es la que usa pyannote 3.1 con esa
/// segmentación; se entrenó con VoxCeleb (miles de voces en decenas de idiomas).
pub(super) const EMBEDDING: (&str, u64) = ("wespeaker_en_voxceleb_resnet34_LM.onnx", 26_530_550);
/// Lo que se saca del paquete del motor. El `.exe` va el último: su presencia marca la
/// instalación como completa.
pub(super) const DIARIZER_FILES: [&str; 3] = [
    "onnxruntime.dll",
    "onnxruntime_providers_shared.dll",
    "sherpa-onnx-offline-speaker-diarization.exe",
];
/// El modelo dentro del paquete de segmentación.
pub(super) const SEGMENTATION_IN_TAR: &str = "model.onnx";

pub(super) fn release_url(file: &str) -> String {
    format!("{RELEASE}/{file}")
}

pub(super) fn diarizer_url() -> String {
    format!("{SHERPA}/v1.13.8/{}", DIARIZER_TAR.0)
}

pub(super) fn segmentation_url() -> String {
    format!(
        "{SHERPA}/speaker-segmentation-models/{}",
        SEGMENTATION_TAR.0
    )
}

/// `recongition` es el nombre real (con la errata) de la release de sherpa-onnx.
pub(super) fn embedding_url() -> String {
    format!("{SHERPA}/speaker-recongition-models/{}", EMBEDDING.0)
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

    pub fn speakers_dir(&self) -> PathBuf {
        self.root.join("speakers")
    }
    pub fn diarizer_dir(&self) -> PathBuf {
        self.speakers_dir().join("engine")
    }
    pub fn diarizer_exe(&self) -> PathBuf {
        self.diarizer_dir()
            .join("sherpa-onnx-offline-speaker-diarization.exe")
    }
    pub fn segmentation(&self) -> PathBuf {
        self.speakers_dir()
            .join("models")
            .join("pyannote-segmentation-3-0.onnx")
    }
    pub fn embedding(&self) -> PathBuf {
        self.speakers_dir().join("models").join(EMBEDDING.0)
    }

    pub fn is_installed(&self) -> bool {
        is_file(&self.exe()) && is_file(&self.model()) && is_file(&self.vad())
    }

    pub fn has_diarizer(&self) -> bool {
        is_file(&self.diarizer_exe()) && is_file(&self.segmentation()) && is_file(&self.embedding())
    }

    /// `path` relativa a `root`. sherpa-onnx abre los archivos con la página de códigos ANSI:
    /// con un usuario de Windows con tildes la ruta absoluta no se abriría, la relativa sí.
    pub fn relative(&self, path: &Path) -> PathBuf {
        path.strip_prefix(&self.root)
            .map(Path::to_path_buf)
            .unwrap_or_else(|_| path.to_path_buf())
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
    use std::path::{Path, PathBuf};

    use super::{wanted_in_zip, Layout};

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

    #[test]
    fn diarizer_paths_are_relative_to_root() {
        let layout = Layout {
            root: PathBuf::from(r"C:\Users\José\AppData\Local\godconv\whisper"),
        };
        assert_eq!(
            layout.relative(&layout.segmentation()),
            Path::new(r"speakers\models\pyannote-segmentation-3-0.onnx")
        );
        assert_eq!(
            layout.relative(&layout.tmp().join("abc").join("audio.wav")),
            Path::new(r"tmp\abc\audio.wav")
        );
        let outside = PathBuf::from(r"D:\otro\audio.wav");
        assert_eq!(layout.relative(&outside), outside);
    }
}
