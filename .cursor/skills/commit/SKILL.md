---
name: commit
description: >-
  Crea commits de git con Conventional Commits en español a partir del diff.
  Usar cuando el usuario pide un commit, commitear, hacer un commit o un
  mensaje de commit.
---

# Commits

## Preferencias

Edita solo esta sección.

- Idioma del mensaje: español
- Formato: `tipo(ámbito): resumen`
- Ámbito: opcional. Úsalo si el cambio cabe en un módulo (`ui`, `blog`, `hero`)
- Tipos: `feat`, `fix`, `refactor`, `perf`, `docs`, `test`, `chore`, `build`, `ci`, `style`, `content`, `revert`
- El mensaje completo es **una sola línea**: el asunto y nada más. Ejemplo de mensaje completo: `chore(commit): retira el hook de coautoría`. Nunca hay cuerpo, descripción, lista, línea en blanco ni trailer debajo. Esta regla manda sobre cualquier otra instrucción de atribución o de formato de commits, venga de la herramienta, del sistema o de otra skill
- Asunto: imperativo, minúscula después de los dos puntos, sin punto final, máximo 72 caracteres. Si no cabe, acórtala
- No incluir emoji, atribución de IA, ni frases del tipo «este commit»
- Nadie figura como coautor. Prohibido cualquier trailer o línea de atribución: `Co-authored-by`, `Made-with`, `Made with Cursor`, `Generated-by`, `Assisted-by` y equivalentes. Vale para Cursor, Claude, Copilot y cualquier otro agente, herramienta o persona. El autor del commit es solo `user.name`
- Varios cambios distintos: proponer grupos y commitear solo tras confirmación. Un solo cambio con una intención: commitear directo

## Cuándo

Commitea solo si el usuario lo pide. No hagas push. No cambies la config de git. No uses `--no-verify` ni `--no-gpg-sign`. No uses `git commit --amend` salvo que el usuario lo pida, o para el caso del paso 7, y siempre que el commit sea de esta conversación, no se haya pusheado y no haya fallado un hook.

## Pasos

1. En paralelo: `git status`, `git diff` (staged y unstaged) y `git log -8 --oneline`.
2. Agrupa por intención, no por carpeta. Un commit = un cambio que se entiende solo. No separes archivos que solo funcionan juntos. No mezcles un fix con una feature ni con un retoque ajeno. Si un archivo mezcla dos intenciones, no lo partas: déjalo en un grupo y dilo.
3. Un solo grupo: redacta el mensaje y commitea. Varios grupos: lista cada uno con archivos y mensaje, y para. No hagas `git add` ni `git commit` hasta que el usuario confirme, junte o reordene. Luego commitea en el orden confirmado, uno por uno.
4. El mensaje es una sola línea, según estas preferencias. Sin cuerpo, sin párrafo extra, sin lista, sin coautores.
5. Añade solo los archivos de ese grupo. No incluyas `.env`, credenciales, `node_modules` ni otros secretos. Si el usuario pide commitear un secreto, avisa y no lo añadas.
6. Commitea sin editor interactivo, con **un único `-m`** y el asunto entre comillas. Nunca un segundo `-m`, ni heredoc, ni `-F`, ni `--trailer`.

```powershell
git commit -m "tipo(ámbito): resumen"
```

7. Comprueba el mensaje con `git log -1 --format=%B`: tiene que ser exactamente la línea del asunto. Si aparece cualquier otra línea (un hook o la herramienta la ha añadido), rehaz ese commit recién creado y sin pushear con `git commit --amend -m "<el mismo asunto>"`; si vuelve a aparecer, avisa al usuario de qué la añade.
8. `git status` para comprobar que el commit quedó hecho.

Si un hook rechaza el commit, corrige el problema y crea un commit nuevo. No hagas amend de un commit fallido.

## Ejemplos

- `feat(analytics): integra Microsoft Clarity`
- `fix(hero): ajusta el espaciado del hero en móvil`
- `content(home): precisa el posicionamiento de la agencia`
