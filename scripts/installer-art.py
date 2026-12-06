"""Genera las imagenes del instalador NSIS a partir del logo.

    python scripts/installer-art.py

Necesita Pillow y las fuentes Segoe UI de Windows. Deja en src-tauri/installer/
los BMP que usa tauri.conf.json (bundle > windows > nsis): la barra lateral de las
paginas de bienvenida y final (164x314) y la cabecera del resto (150x57). Son los
tamanos a 100 % de escala; NSIS los estira si el sistema usa mas.
"""

from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = Path(__file__).resolve().parent.parent
LOGO = ROOT / "public" / "icons" / "logo-1024.png"
OUT = ROOT / "src-tauri" / "installer"
FONTS = Path("C:/Windows/Fonts")

BG_TOP = (24, 24, 27)  # zinc-900, el fondo del logo
BG_BOTTOM = (12, 12, 14)
AMBER = (245, 158, 11)
TEXT = (250, 250, 250)
MUTED = (161, 161, 170)  # zinc-400


def font(name: str, size: int) -> ImageFont.FreeTypeFont:
    return ImageFont.truetype(str(FONTS / name), size)


def logo(size: int) -> Image.Image:
    return Image.open(LOGO).convert("RGBA").resize((size, size), Image.LANCZOS)


def centered_text(draw: ImageDraw.ImageDraw, width: int, y: int, text: str, fnt, fill) -> None:
    left, _, right, _ = draw.textbbox((0, 0), text, font=fnt)
    draw.text(((width - (right - left)) / 2 - left, y), text, font=fnt, fill=fill)


def sidebar() -> Image.Image:
    w, h = 164, 314
    img = Image.new("RGB", (w, h))
    px = img.load()
    for y in range(h):
        t = y / (h - 1)
        row = tuple(round(a + (b - a) * t) for a, b in zip(BG_TOP, BG_BOTTOM))
        for x in range(w):
            px[x, y] = row

    # Halo ambar detras del logo.
    glow = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    ImageDraw.Draw(glow).ellipse((22, 18, 142, 138), fill=AMBER + (70,))
    glow = glow.filter(ImageFilter.GaussianBlur(26))
    img.paste(glow, (0, 0), glow)

    mark = logo(88)
    img.paste(mark, ((w - 88) // 2, 34), mark)

    draw = ImageDraw.Draw(img)
    centered_text(draw, w, 140, "GodConv", font("seguisb.ttf", 22), TEXT)
    small = font("segoeui.ttf", 11)
    centered_text(draw, w, 174, "Descarga y convierte", small, MUTED)
    centered_text(draw, w, 189, "en local", small, MUTED)

    draw.line((62, 220, 102, 220), fill=AMBER, width=2)
    return img


def header() -> Image.Image:
    w, h = 150, 57
    img = Image.new("RGB", (w, h), (255, 255, 255))
    mark = logo(42)
    img.paste(mark, (w - 42 - 16, (h - 42) // 2), mark)
    return img


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    sidebar().save(OUT / "sidebar.bmp")
    header().save(OUT / "header.bmp")
    print(f"Imagenes en {OUT}")


if __name__ == "__main__":
    main()
