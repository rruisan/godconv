; Ajustes del instalador NSIS que no tienen opción en tauri.conf.json.
; Tauri lo incluye antes de definir las páginas y los idiomas, así que los textos
; traducidos usan los identificadores numéricos: 1033 inglés, 1034 español.

; Logo de la cabecera a la derecha, con el título a la izquierda.
!define MUI_HEADERIMAGE_RIGHT

LangString GodConvWelcomeTitle 1033 "Install GodConv"
LangString GodConvWelcomeTitle 1034 "Instalar GodConv"
LangString GodConvWelcomeText 1033 "This wizard will install GodConv for your user account, with no administrator rights needed.$\r$\n$\r$\nGodConv downloads and converts videos, audio, torrents and subtitles on your computer, with no accounts and no cloud.$\r$\n$\r$\nClick Next to continue."
LangString GodConvWelcomeText 1034 "Este asistente instalará GodConv para tu usuario, sin permisos de administrador.$\r$\n$\r$\nGodConv descarga y convierte vídeos, audio, torrents y subtítulos en tu equipo, sin cuentas ni nube.$\r$\n$\r$\nPulsa Siguiente para continuar."

!define MUI_WELCOMEPAGE_TITLE "$(GodConvWelcomeTitle)"
!define MUI_WELCOMEPAGE_TEXT "$(GodConvWelcomeText)"

; El idioma elegido en el instalador pasa a ser el de la app: se deja aquí y la app
; lo recoge (y lo borra) al arrancar. Las actualizaciones no lo tocan, para no pisar
; el idioma que se haya elegido después dentro de la app.
!macro NSIS_HOOK_POSTINSTALL
  ${If} $UpdateMode <> 1
    ${If} $LANGUAGE = 1034
      WriteRegStr HKCU "Software\GodConv" "Language" "es"
    ${Else}
      WriteRegStr HKCU "Software\GodConv" "Language" "en"
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\GodConv" "Language"
    DeleteRegKey /ifempty HKCU "Software\GodConv"
  ${EndIf}
!macroend
