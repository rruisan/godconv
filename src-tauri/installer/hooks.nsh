; Ajustes del instalador NSIS que no tienen opción en tauri.conf.json.
; Tauri lo incluye antes de definir las páginas.

; Logo de la cabecera a la derecha, con el título a la izquierda.
!define MUI_HEADERIMAGE_RIGHT

!define MUI_WELCOMEPAGE_TITLE "Instalar GodConv"
!define MUI_WELCOMEPAGE_TEXT "Este asistente instalará GodConv para tu usuario, sin permisos de administrador.$\r$\n$\r$\nGodConv descarga y convierte vídeos, audio, torrents y subtítulos en tu equipo, sin cuentas ni nube.$\r$\n$\r$\nPulsa Siguiente para continuar."
