"""Draws assets/tapka.svg at every size the project needs: icons/icon.ico for the exe, the installer
and the tray, assets/logo.png for the README header, assets/social.png for link previews.
Chrome draws the SVG once, the sizes are scaled down from that. Run with: python scripts/make-icons.py"""
from pathlib import Path
from subprocess import run
from tempfile import TemporaryDirectory
from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parent.parent
CHROME = next(p for p in (Path(r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
                          Path(r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe")) if p.exists())
SIDE = 2048


def drawn() -> Image.Image:
    with TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        out = Path(tmp) / "icon.png"
        run([CHROME, "--headless=new", "--disable-gpu", "--hide-scrollbars", "--force-device-scale-factor=1",
             "--default-background-color=00000000", f"--user-data-dir={tmp}", f"--window-size={SIDE},{SIDE}",
             f"--screenshot={out}", (ROOT / "assets" / "tapka.svg").as_uri()],
            check=True, capture_output=True, timeout=60)
        img = Image.open(out).convert("RGBA")
    assert img.size == (SIDE, SIDE) and img.getpixel((0, 0))[3] == 0, "Chrome drew something else"
    return img


BIG = drawn()


def icon(size: int) -> Image.Image:
    # Not LANCZOS: it draws a dark ring around the white bar
    return BIG.resize((size, size), Image.BOX)


def social() -> Image.Image:
    img = Image.new("RGB", (1280, 640), "#0e0f12")
    img.paste(icon(256), (150, 192), icon(256))
    d = ImageDraw.Draw(img)
    d.text((470, 215), "Tapka", font=ImageFont.truetype("segoeuib.ttf", 120), fill="#ffffff")
    d.text((476, 370), "Touch panel for Windows 11", font=ImageFont.truetype("segoeui.ttf", 44), fill="#8b8f9a")
    return img


sizes = [16, 20, 24, 32, 40, 48, 64, 256]
images = [icon(s) for s in sizes]
images[-1].save(ROOT / "icons" / "icon.ico", format="ICO", append_images=images[:-1], sizes=[(s, s) for s in sizes])
icon(256).save(ROOT / "assets" / "logo.png")
social().save(ROOT / "assets" / "social.png")
