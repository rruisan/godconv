/**
 * Textos en español. Es el catálogo de referencia: su forma define el tipo `Messages`
 * y `en.ts` tiene que tener exactamente las mismas claves.
 */
import { esComposer } from "./sections/composer";
import { esConvert } from "./sections/convert";
import { esDownloads } from "./sections/downloads";

export const es = {
  app: {
    sections: "Secciones",
    downloads: "Descargas",
    convert: "Conversión",
    toLightTheme: "Cambiar a tema claro",
    toDarkTheme: "Cambiar a tema oscuro",
    lightTheme: "Tema claro",
    darkTheme: "Tema oscuro",
    language: "Idioma",
  },
  format: {
    almostDone: "casi listo",
  },
  updates: {
    newVersion: "Hay una versión nueva.",
    viewAndUpdate: "Ver y actualizar",
    later: "Más tarde",
    updateTo: (version: string) => `Actualizar a ${version}`,
    checking: "Buscando…",
    upToDate: "Estás al día",
    checkFailed: "No se pudo comprobar",
    checkForUpdates: "Buscar actualizaciones",
    version: (version: string) => (version ? `Versión ${version}` : "Versión"),
    dialogTitle: (version: string) => `Actualizar a GodConv ${version}`,
    youHave: (version: string) => `Tienes la ${version}`,
    publishedOn: (date: string) => `publicada el ${date}`,
    noNotes: "Esta versión no trae notas.",
    viewOnGitHub: "Ver la versión en GitHub",
    installing: "Abriendo el instalador… GodConv se cerrará y volverá a abrirse.",
    aside:
      "La app se cerrará para instalar y se abrirá sola. Las descargas siguen donde estaban; lo que se esté convirtiendo se cancela.",
    retry: "Reintentar",
    updating: "Actualizando…",
    updateNow: "Actualizar ahora",
    progressLabel: "Descarga de la actualización",
    downloading: (done: string, total: string | null) =>
      total ? `Descargando ${done} de ${total}` : `Descargando ${done}`,
  },
  common: {
    cancel: "Cancelar",
    close: "Cerrar",
    closeNotice: "Cerrar aviso",
    show: "Mostrar",
  },
  folder: {
    saveIn: "Guardar en",
    saveInTitle: (path: string) => `Guardar en ${path}. Pulsa para cambiarla.`,
    chooseTitle: "Elegir carpeta de destino",
    choose: "elegir carpeta…",
  },
  integrity: {
    verdict: {
      ok: "Sin problemas",
      warning: "Con avisos",
      damaged: "Dañado",
      unreadable: "Ilegible",
    },
    depth: {
      quick: {
        label: "Rápida",
        title: "Contenedor y marcas de tiempo de todo el archivo, y decodifica muestras repartidas.",
      },
      standard: {
        label: "Normal",
        title: "Además decodifica el vídeo y el audio enteros (saltando lo que no afecta a otros fotogramas).",
      },
      thorough: {
        label: "A fondo",
        title: "Decodifica cada fotograma y comprueba los CRC del audio. La más lenta.",
      },
    },
    status: {
      idle: "Sin verificar",
      pending: "Verificación en cola",
      repairing: "Reparando piezas dañadas…",
      checkingPieces: "Comprobando piezas",
      checking: "Verificando",
      error: "No se pudo verificar",
      verified: "Verificado",
    },
  },
  jobs: {
    remaining: (clock: string) => `${clock} restantes`,
    status: {
      error: "Error",
      cancelled: "Cancelado",
      verified: "Verificado",
      done: "Listo",
      queued: "En cola",
    },
    emptyTitle: "Sin conversiones",
    emptyBody: "Aquí verás el progreso de cada archivo al convertir.",
    waiting: "Esperando turno",
    estimating: "calculando tiempo…",
    elapsed: (clock: string) => `${clock} transcurridos`,
    encoded: (clock: string, audio: boolean) => `${clock} de ${audio ? "audio" : "subtítulos"}`,
  },
  verify: {
    preparing: "Preparando…",
    filesVerified: (n: number) => (n === 1 ? "1 archivo verificado" : `${n} archivos verificados`),
    damaged: (n: number) => (n === 1 ? "1 dañado" : `${n} dañados`),
    withWarnings: (n: number) => `${n} con avisos`,
    emptyTitle: "Sin verificaciones",
    emptyBody:
      "Comprueba que cada vídeo, audio o subtítulo se reproduce entero: trozos repetidos o solapados, saltos, cortes, errores de imagen o sonido y subtítulos con tiempos imposibles.",
  },
  downloadStatus: {
    labels: {
      checking: "Comprobando",
      queued: "En cola",
      downloading: "Descargando",
      transcribing: "Transcribiendo",
      seeding: "Compartiendo",
      paused: "Pausado",
      done: "Completado",
      error: "Error",
      missing: "Archivos no encontrados",
      extracting: "Extrayendo",
      extractQueued: "Extracción en cola",
    } as Record<string, string>,
    filters: {
      all: "Todas",
      active: "Activas",
      downloading: "Descargando",
      seeding: "Compartiendo",
      done: "Completadas",
      paused: "Pausadas",
      error: "Con error",
    },
    /** Etapa que pone el backend a una extracción que espera turno (`tr_str!` en extract.rs). */
    queuedStage: "En cola",
    torrent: "Torrent",
    audioOriginal: "Audio orig.",
    audio: (mode: string) => `Audio ${mode}`,
    subsOriginal: "Subs orig.",
    subs: (mode: string) => `Subs ${mode}`,
  },
  downloadIntegrity: {
    levels: {
      quick: "Rápida · unos segundos",
      standard: "Normal · uno o dos minutos",
      thorough: "A fondo · lo más lento",
    },
    piecesBad: (bad: number, checked: number) => `${bad} de ${checked} piezas no coinciden con el torrent publicado`,
    piecesOk: (checked: number) => `Las ${checked} piezas coinciden con el torrent publicado`,
    unverifiable: (n: number) => `${n} sin comprobar (compartidas con archivos no elegidos)`,
    pieces: (n: number) => (n === 1 ? "1 pieza" : `${n} piezas`),
    levelHeader: "Nivel de la comprobación",
    title: "Integridad",
    verify: "Verificar",
    verifyAgain: "Volver a verificar",
    repairedOnce: "Se repararon piezas dañadas volviendo a bajarlas una vez.",
    repairedTimes: (n: number) => `Se intentó reparar ${n} veces volviendo a bajar las piezas dañadas.`,
    explainTorrent:
      "Comprueba que cada pieza coincide con el torrent publicado (y repara las que no) y que cada vídeo, audio y subtítulo se reproduce entero sin saltos, trozos repetidos ni cortes.",
    explain: "Comprueba que cada vídeo, audio y subtítulo se reproduce entero sin saltos, trozos repetidos ni cortes.",
  },
  ocr: {
    downloadingMb: (done: number, total: number) => `descargando ${done} / ${total} MB`,
    installingPack: "instalando…",
    preparing: "preparando en Windows Update…",
    continueWithout: "Seguir sin instalar",
    titleDone: "OCR de subtítulos instalado",
    titlePartial: "No se pudo instalar todo",
    titleAsk: "Instalar el OCR de subtítulos",
    subtitle: "Componente de Windows",
    needs: (count: number) =>
      `Para pasar los subtítulos de imagen (PGS) a texto, Windows necesita el paquete de reconocimiento de ${count === 1 ? "este idioma" : "estos idiomas"}:`,
    howItWorks: (count: number) =>
      `Los instala Windows Update y te pedirá permiso de administrador. El primero puede tardar un buen rato (a veces 10–20 min): Windows descarga y prepara cientos de MB de componentes de idioma; los siguientes van más rápido. Sin ${count === 1 ? "él" : "ellos"}, el texto sale aproximado o el subtítulo se guarda como imagen (.sup).`,
    rebootPending:
      "Windows tiene actualizaciones pendientes de reiniciar. Hasta que reinicies, Windows Update suele dejar estas instalaciones paradas mucho tiempo. Mejor reinicia el PC antes y vuelve a intentarlo.",
    cancelling: "Cancelando…",
    waitingPermission: "Esperando el permiso de Windows…",
    finishing: "Terminando…",
    workingAlone: "Windows Update trabaja por su cuenta; aunque parezca parado, suele seguir avanzando.",
    pressYes: "Si aparece el aviso de Windows, pulsa «Sí» para continuar.",
    rebootStuck: "Hay un reinicio de Windows pendiente: si no avanza, cancela, reinicia el PC y vuelve a intentarlo.",
    installed: (names: string) => `Instalado: ${names}.`,
    restartNeeded: " Windows pide reiniciar para terminar de aplicarlo.",
    fallback:
      "Lo que no se pudo instalar se sigue procesando con el OCR que ya tienes (texto aproximado) o se guarda como imagen.",
    install: "Instalar",
    cancelTitle: "Corta la instalación; lo ya instalado se queda",
    hide: "Ocultar",
    hideTitle: "La instalación sigue en segundo plano",
    retry: "Reintentar",
    continue: "Continuar",
  },
  convert: esConvert,
  composer: esComposer,
  downloads: esDownloads,
};

type Widen<T> = T extends string
  ? string
  : T extends (...args: infer A) => infer R
    ? (...args: A) => Widen<R>
    : { [K in keyof T]: Widen<T[K]> };

export type Messages = Widen<typeof es>;
