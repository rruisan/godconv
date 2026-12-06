# Contribuir a GodConv

Gracias por querer ayudar. Se aceptan errores, ideas y pull requests.

## Antes de empezar

- **Errores**: abre un issue con qué hiciste, qué esperabas y qué pasó. Adjunta el log si puedes (`%LOCALAPPDATA%\com.rober.godconv\logs`), revisando antes que no lleve datos tuyos.
- **Cambios grandes**: abre primero un issue para hablarlo, así nadie trabaja en balde.

## Preparar el entorno

```powershell
npm install
npm run fetch-tools
npm run tauri dev
```

Requisitos y detalles en el [README](README.es.md).

## Pull requests

1. Haz un fork y crea una rama desde `develop`. Los pull requests van a `develop`; `main` solo recibe las versiones.
2. Un PR por cambio, con una descripción de qué cambia y por qué. Si tocas el README, cambia las dos versiones: [`README.md`](README.md) (inglés) y [`README.es.md`](README.es.md) (español).
3. Antes de mandarlo:

   ```powershell
   cd src-tauri
   cargo fmt
   cargo clippy --all-targets
   cargo test
   cd ..
   npm run build
   ```

   GitHub pasa lo mismo (salvo clippy) en cada pull request, y no se puede fusionar hasta que el check **Tests** salga en verde.

4. Commits en español con [Conventional Commits](https://www.conventionalcommits.org/es/) y en una sola línea, por ejemplo `fix(descargas): reintenta cuando falta un volumen`.

## Licencia de las contribuciones

Al mandar un pull request aceptas que tu aportación se publique bajo la misma licencia que el proyecto, la [GPL-3.0](LICENSE) (`GPL-3.0-only`), y confirmas que tienes derecho a aportarla (es tuya o su licencia lo permite).

El nombre y el logo de GodConv siguen las reglas de [TRADEMARKS.md](TRADEMARKS.md).
