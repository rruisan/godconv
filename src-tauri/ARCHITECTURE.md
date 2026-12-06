# Arquitectura del backend (`src-tauri/src`)

El backend se organiza **por dominio** (lo que hace la app) y, dentro de cada dominio,
**por responsabilidad** (comandos, modelo, lógica, integración). Ningún archivo debería
pasar de unas 400–500 líneas: si crece, se parte siguiendo estas mismas líneas.

```
src/
├── main.rs              Punto de entrada del binario (solo llama a `run`).
├── lib.rs               Declara los módulos raíz.
├── app/                 Raíz de composición: plugins, `AppState`, arranque y registro de comandos.
├── i18n/                Idioma de la interfaz (es/en): se decide al arrancar (instalador, elección en la app o
│                        idioma de Windows) y los mensajes al usuario se escriben con `tr!`/`tr_str!`.
│
├── shared/              Utilidades puras, sin Tauri ni procesos (rutas seguras, nombres…).
├── infra/               Binarios externos (sidecars, ffmpeg/ffprobe/yt-dlp/7-Zip), disco físico de una ruta y turnos de disco/CPU (`throttle`).
├── formats/             Formatos de salida: argumentos de audio y lectura/escritura de subtítulos.
├── probe/               ffprobe: tipo de archivo, duración y pistas.
├── ocr/                 OCR de subtítulos PGS con Windows y sus paquetes de idioma (`ocr/packs`).
├── archives/            Descompresión segura (zip, tar.*, 7z, RAR…), un archivo por formato; RAR y 7z raros, con 7-Zip.
├── tracks/              Extracción de pistas de audio/subtítulos de vídeos (cada pista se verifica al extraerla).
├── integrity/           Integridad de archivos: marcas de tiempo de cada paquete, decodificación, subtítulos,
│                        SHA-1 de piezas de torrent, caché de resultados y verificación manual (comandos).
├── transcribe/          Voz a subtítulos en local (whisper.cpp, GPU CUDA) y separación de hablantes (sherpa-onnx, CPU): instalación bajo demanda y ejecución.
├── convert/             Pestaña de conversión: cola de trabajos locales y su progreso.
└── downloads/           Pestaña de descargas.
    ├── torrent/         librqbit: sesión, alta con vista previa, consultas, disposición en disco.
    ├── media/           yt-dlp: trabajos, persistencia, argumentos, lectura de su salida y subtítulos por IA.
    └── postprocess/     Al terminar una descarga: verificar (piezas + archivos, reparación automática),
                         descomprimir y extraer pistas (y esperar al OCR).
```

## Dependencias entre capas

Un módulo importa de su misma fila o de las de abajo, nunca de las de arriba.

```
app
 └─ convert, downloads                    (dominios con comandos y estado)
     └─ tracks, archives, ocr, probe, transcribe, integrity  (capacidades reutilizables)
         └─ formats, infra                (formatos y binarios externos)
             └─ shared                    (utilidades puras)
```

`i18n` es transversal, como los logs: cualquier módulo puede usar `tr!`/`tr_str!` para los
textos que ve el usuario. Los logs siguen en español y la lógica nunca depende del texto de
un mensaje traducido.

Excepciones conocidas:

- Los comandos de `convert` y `downloads` reciben `crate::app::AppState`, que es donde
  Tauri guarda el estado de cada dominio.
- `tracks` usa `integrity` para verificar cada pista extraída (ambas son capacidades;
  `integrity` no depende de `tracks`).
- Al terminar de instalar paquetes OCR, `ocr::packs` avisa a
  `downloads::after_ocr_install` para reanudar las extracciones en espera.

## Convenciones dentro de un dominio

| Archivo        | Contenido                                                                 |
|----------------|---------------------------------------------------------------------------|
| `mod.rs`       | Declara submódulos y reexporta **solo** lo que usan otros dominios.       |
| `commands.rs`  | Funciones `#[tauri::command]`: validan, delegan y devuelven. Sin lógica.  |
| `model.rs`     | Tipos serializables que van y vienen de la interfaz.                      |
| resto          | Lógica agrupada por responsabilidad (`session.rs`, `queries.rs`, …).      |

- **Visibilidad mínima**: privado por defecto; `pub(super)` si lo usa un hermano;
  `pub(crate)` si cruza carpetas. `pub` solo para la API del dominio.
- **Otros dominios** importan desde la fachada (`crate::probe::probe_tracks`), no desde
  sus archivos internos.
- **Comandos nuevos**: se definen en el `commands.rs` del dominio y se registran en
  `app/mod.rs`. El nombre de la función es el nombre del comando en el frontend.
- **Estado nuevo**: cada dominio tiene su propio tipo dentro de `AppState`
  (`convert: ConvertQueue`, `downloads`, `media`).
- **Tests**: junto al código que prueban (`#[cfg(test)] mod tests`), o en `tests.rs` del
  dominio cuando cubren varios archivos (`tracks/`, `archives/`).
