import { mkdir, readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { Resvg } from "@resvg/resvg-js";
import pngToIco from "png-to-ico";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const svgPath = path.join(root, "public", "logo.svg");
const outDir = path.join(root, "public", "icons");

const SIZES = [16, 24, 32, 48, 64, 128, 180, 256, 512, 1024];

function renderPng(svg, size) {
  const resvg = new Resvg(svg, {
    fitTo: { mode: "width", value: size },
    dpi: 384,
    shapeRendering: 2,
    font: { loadSystemFonts: false },
  });
  return resvg.render().asPng();
}

const svg = await readFile(svgPath);
await mkdir(outDir, { recursive: true });

const written = [];
for (const size of SIZES) {
  const png = renderPng(svg, size);
  const file = path.join(outDir, `logo-${size}.png`);
  await writeFile(file, png);
  written.push({ size, file, bytes: png.byteLength });
}

const ico = await pngToIco([
  path.join(outDir, "logo-16.png"),
  path.join(outDir, "logo-32.png"),
  path.join(outDir, "logo-48.png"),
]);
const icoPath = path.join(root, "public", "favicon.ico");
await writeFile(icoPath, ico);

console.log("PNG");
for (const item of written) {
  console.log(`  ${path.basename(item.file)}  ${item.bytes} bytes`);
}
console.log(`ICO  favicon.ico  ${ico.byteLength} bytes`);
