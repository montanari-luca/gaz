#!/usr/bin/env python3
import argparse
import base64
import io
import json
from pathlib import Path

import potrace
from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont
from PIL import Image, ImageColor, ImageFilter, ImageOps

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
MAC = ROOT / "crates/ardia-app/resources"
UI = ROOT / "crates/ardia-ui/assets"
IOS = ROOT / "apps/iphone/App/Assets.xcassets"
IOS_UI = ROOT / "apps/iphone/ArdiaUI/Sources"
ANDROID_APP = ROOT / "apps/android/app/src/main/res"
PHONE = ROOT / "packages/phone/android"
SITE = ROOT / "apps/site"
DOCS = ROOT / "apps/docs"
DASHBOARD = ROOT / "apps/dashboard/public"
LZ = Image.Resampling.LANCZOS
FONT = DOCS / "public/fonts/allo.woff2"

PLATES = {
    "default": ("FFFFFF E4ECF5", False),
    "midnight": ("263B54 0B1425", False),
    "daylight": ("FFF6EA F4D6B8", False),
    "plum": ("FAE9F2 D3A9C6", False),
    "ocean": ("E6F8FC 9BD3E8", False),
    "mono": ("F3F5F7 C8CED5", True),
    "noir": ("333438 0D0F13", True),
}
DARK_PLATE = "1B2736 0A101A"
TINTED_PLATE = "8E96A0 68717C"
MARK_SHARE = 0.72
ICO_SIZES = [(n, n) for n in (16, 20, 24, 32, 40, 48, 64, 96, 128, 256)]


def ingest(path):
    image = Image.open(path).convert("RGBA")
    alpha = image.getchannel("A").point(lambda v: 0 if v < 16 else v)
    image.putalpha(alpha)
    image = image.crop(alpha.getbbox())
    side = max(image.size)
    square = Image.new("RGBA", (side, side))
    square.paste(image, ((side - image.width) // 2, (side - image.height) // 2))
    square.resize((1024, 1024), LZ).save(HERE / "logo.png", optimize=True)


def logo():
    return Image.open(HERE / "logo.png").convert("RGBA")


def gray(image, light=False):
    tone = ImageOps.autocontrast(image.convert("L"), mask=image.getchannel("A").point(lambda v: 255 if v > 200 else 0))
    if light:
        tone = tone.point(lambda v: 110 + v * 145 // 255)
    out = Image.merge("RGBA", (tone, tone, tone, image.getchannel("A")))
    return out


def centred(image, size, share):
    side = round(size * share)
    canvas = Image.new("RGBA", (size, size))
    canvas.alpha_composite(image.resize((side, side), LZ), ((size - side) // 2, (size - side) // 2))
    return canvas


def gradient(colors, size):
    top, bottom = colors.split()
    ramp = Image.linear_gradient("L").resize((1, size))
    return ImageOps.colorize(ramp, "#" + top, "#" + bottom).resize((size, size)).convert("RGBA")


def shadow(mark, size, strength=0.28):
    blur = mark.getchannel("A").filter(ImageFilter.GaussianBlur(size * 0.014))
    layer = Image.new("RGBA", mark.size, (12, 22, 40, 0))
    layer.putalpha(blur.point(lambda v: round(v * strength)))
    moved = Image.new("RGBA", mark.size)
    moved.alpha_composite(layer, (0, round(size * 0.014)))
    return moved


def artwork(name):
    _, plain = PLATES[name]
    return gray(logo(), light=name == "noir") if plain else logo()


def square(name, flat=False, size=1024):
    plate, _ = PLATES[name]
    if flat:
        out = Image.new("RGBA", (size, size), ImageColor.getrgb("#" + plate.split()[0]) + (255,))
    else:
        out = gradient(plate, size)
    mark = centred(artwork(name), size, MARK_SHARE)
    if not flat:
        out.alpha_composite(shadow(mark, size))
    out.alpha_composite(mark)
    return out


def tile_mask(size=1024):
    return Image.open(HERE / "tile-mask.png").convert("L").resize((size, size), LZ)


def tile(name, flat=False):
    out = square(name, flat)
    mask = tile_mask()
    if not flat:
        inner = mask.filter(ImageFilter.MinFilter(9)).filter(ImageFilter.GaussianBlur(2))
        rim = Image.new("RGBA", out.size, (255, 255, 255, 0))
        rim.putalpha(Image.eval(inner, lambda v: round((255 - v) * 0.55)))
        out.alpha_composite(rim)
    out.putalpha(mask)
    return out


def mac_icon(face, size=1024):
    side = round(size * 412 / 512)
    at = (size - side) // 2
    face = face.resize((side, side), LZ)
    spread = Image.new("L", (size, size))
    spread.paste(face.getchannel("A"), (at, at + round(size * 3 / 512)))
    spread = spread.filter(ImageFilter.GaussianBlur(size * 7 / 512))
    out = Image.new("RGBA", (size, size))
    out.putalpha(spread.point(lambda v: round(v * 0.30)))
    out.alpha_composite(face, (at, at))
    return out


def outlined(image, size, weight=0.075):
    inner = 1 - weight * 1.1
    mark = centred(image, size, inner)
    reach = round(size * weight / 2)
    halo = mark.getchannel("A").filter(ImageFilter.GaussianBlur(reach / 2)).point(lambda v: min(255, max(0, (v - 12) * 9)))
    out = Image.new("RGBA", (size, size), (255, 255, 255, 0))
    out.putalpha(halo)
    out.alpha_composite(mark)
    return out


def png_bytes(image):
    data = io.BytesIO()
    image.save(data, "PNG", optimize=True)
    return data.getvalue()


def save(image, path, **options):
    path.parent.mkdir(parents=True, exist_ok=True)
    if path.suffix == ".png":
        options.setdefault("optimize", True)
    if path.suffix == ".webp":
        options = {"lossless": True, "method": 6, **options}
    image.save(path, **options)


def opaque(image, path):
    save(image.convert("RGB"), path)


def embedded(image, size, view=None):
    view = view or size
    data = base64.b64encode(png_bytes(image)).decode()
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}" viewBox="0 0 {view} {view}">'
        f'<image width="{view}" height="{view}" href="data:image/png;base64,{data}"/></svg>\n'
    )


def silhouette_path():
    mask = logo().getchannel("A").point(lambda v: 255 if v >= 128 else 0)
    curves = potrace.Bitmap(mask.point(lambda v: 255 - v)).trace(turdsize=40, opttolerance=0.6)
    point = lambda p: f"{p.x:.1f},{p.y:.1f}"
    parts = []
    for curve in curves:
        parts.append(f"M{point(curve.start_point)}")
        for segment in curve.segments:
            if segment.is_corner:
                parts.append(f"L{point(segment.c)} L{point(segment.end_point)}")
            else:
                parts.append(f"C{point(segment.c1)} {point(segment.c2)} {point(segment.end_point)}")
        parts.append("Z")
    return " ".join(parts)


def silhouette(size):
    mark = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    mark.putalpha(logo().getchannel("A").resize((size, size), LZ))
    return mark


def fill(colors):
    stops = ["srgb:" + ",".join(f"{v / 255:.5f}" for v in ImageColor.getrgb("#" + color)) + ",1.00000" for color in colors.split()]
    return {"linear-gradient": stops, "orientation": {"start": {"x": 0.5, "y": 0}, "stop": {"x": 0.5, "y": 1}}}


def composer(folder, light, grid=False):
    assets = folder / "Assets"
    for old in assets.iterdir():
        if old.name != "grid.svg":
            old.unlink()
    mark = centred(logo(), 1024, 0.70)
    save(mark, assets / "mark-light.png")
    save(mark, assets / "mark-dark.png")
    save(centred(gray(logo(), light=True), 1024, 0.70), assets / "mark-tinted.png")
    groups = [
        {
            "name": "mark",
            "layers": [
                {
                    "name": "mark",
                    "glass": False,
                    "image-name-specializations": [
                        {"value": "mark-light.png"},
                        {"appearance": "dark", "value": "mark-dark.png"},
                        {"appearance": "tinted", "value": "mark-tinted.png"},
                    ],
                }
            ],
            "shadow": {"kind": "neutral", "opacity": 0.3},
            "specular": False,
            "translucency": {"enabled": False, "value": 0.5},
        }
    ]
    if grid:
        groups.append(
            {
                "name": "grid",
                "layers": [{"name": "grid", "glass": False, "image-name": "grid.svg"}],
                "shadow": {"kind": "none", "opacity": 0},
                "specular": False,
                "translucency": {"enabled": False, "value": 0.5},
            }
        )
    config = folder / "icon.json"
    document = json.loads(config.read_text())
    document["groups"] = groups
    document.pop("fill", None)
    document["fill-specializations"] = [
        {"value": fill(light)},
        {"appearance": "dark", "value": fill(DARK_PLATE)},
        {"appearance": "tinted", "value": fill(TINTED_PLATE)},
    ]
    config.write_text(json.dumps(document, indent=2) + "\n")


def desktop():
    composer(MAC / "AppIcon.icon", PLATES["default"][0])
    composer(MAC / "AppIcon-Dev.icon", DARK_PLATE, grid=True)
    icon = mac_icon(tile("default"))
    catalog = MAC / "AppIcon.appiconset"
    for entry in json.loads((catalog / "Contents.json").read_text())["images"]:
        size = int(entry["size"].split("x")[0]) * int(entry["scale"][0])
        save(icon.resize((size, size), LZ), catalog / entry["filename"])
    for name in PLATES:
        for flat in (False, True):
            if name == "default" and not flat:
                continue
            save(mac_icon(tile(name, flat)).resize((512, 512), LZ), MAC / f"app-icons/{name}{'-flat' if flat else ''}.png")
    face = tile("default")
    face.save(MAC / "windows-app.ico", sizes=ICO_SIZES)
    for path in (
        UI / "app-icon.png",
        UI / "onboarding/app-icon.png",
        ROOT / "apps/browser/assets/app-icon.png",
        ROOT / "extras/raycast-ardia/assets/icon.png",
    ):
        save(face.resize((512, 512), LZ), path)
    save(logo().resize((512, 512), LZ), ROOT / "crates/ardia-theme/assets/logo.png")
    save(silhouette(32), UI / "new-tab-mark.png")


def iphone():
    composer(ROOT / "apps/iphone/App/AppIcon.icon", PLATES["default"][0])
    for name in PLATES:
        for flat in (False, True):
            ident = name + ("-flat" if flat else "")
            picture = square(name, flat)
            standard = ident == "default"
            side = 360 if standard else 240
            opaque(picture.resize((side, side), LZ), IOS / f"AppIconPreview-{ident}.imageset/AppIconPreview-{ident}.png")
            if not standard:
                opaque(picture, IOS / f"AppIcon-{ident}.appiconset/icon.png")
    start = square("default").resize((360, 360), LZ)
    opaque(start, IOS / "StartAppIcon.imageset/StartAppIcon.png")
    opaque(start, IOS_UI / "ArdiaOnboarding/Resources/Onboarding.xcassets/AppIconPreview.imageset/AppIconPreview.png")
    catalog = IOS_UI / "ArdiaSystem/Resources/System.xcassets"
    info = {"author": "xcode", "version": 1}
    catalog.mkdir(parents=True, exist_ok=True)
    (catalog / "Contents.json").write_text(json.dumps({"info": info}) + "\n")
    for name, image in (("LogoMark", logo().resize((264, 264), LZ)), ("LogoMarkOutlined", outlined(logo(), 264))):
        save(image, catalog / f"{name}.imageset/{name}.png")
        (catalog / f"{name}.imageset/Contents.json").write_text(
            json.dumps({"images": [{"filename": f"{name}.png", "idiom": "universal"}], "info": info}) + "\n"
        )


def android():
    launcher = PHONE / "res-launcher"
    bitmaps = launcher / "drawable-xxxhdpi"
    for name, (plate, _) in PLATES.items():
        for flat in (False, True):
            ident = name + ("_flat" if flat else "")
            mark = centred(artwork(name), 432, 0.52)
            standard = ident == "default"
            save(mark, bitmaps / ("ic_launcher_foreground.webp" if standard else f"ic_launcher_{ident}_foreground.webp"))
            if standard:
                continue
            top, bottom = plate.split()
            bottom = top if flat else bottom
            (launcher / f"drawable/ic_launcher_{ident}_background.xml").write_text(
                f"""<vector xmlns:android="http://schemas.android.com/apk/res/android" xmlns:aapt="http://schemas.android.com/aapt" android:width="108dp" android:height="108dp" android:viewportWidth="108" android:viewportHeight="108">
    <path android:pathData="M0,0 H108 V108 H0 Z">
        <aapt:attr name="android:fillColor"><gradient android:type="linear" android:startX="0" android:startY="18" android:endX="0" android:endY="90" android:startColor="#FF{top}" android:endColor="#FF{bottom}" /></aapt:attr>
    </path>
</vector>
"""
            )
    (launcher / "drawable/ic_launcher_foreground.xml").unlink(missing_ok=True)
    scale = 108 * 0.52 / 1024
    edge = 108 * 0.24
    (launcher / "drawable/ic_launcher_monochrome.xml").write_text(
        f"""<?xml version="1.0" encoding="utf-8"?>
<vector xmlns:android="http://schemas.android.com/apk/res/android"
    android:width="108dp"
    android:height="108dp"
    android:viewportWidth="108"
    android:viewportHeight="108">
    <group android:scaleX="{scale:.5f}" android:scaleY="{scale:.5f}" android:translateX="{edge:.2f}" android:translateY="{edge:.2f}">
        <path android:pathData="{silhouette_path()}" android:fillColor="#FF000000" />
    </group>
</vector>
"""
    )
    save(centred(silhouette(1024), 432, 0.52), bitmaps / "ic_launcher_minimal_monochrome.webp")
    system = PHONE / "res-system"
    for name, image in (("ardia_logo", outlined(logo(), 264)), ("ardia_logo_plain", logo().resize((264, 264), LZ))):
        (system / f"drawable/{name}.xml").unlink(missing_ok=True)
        save(image, system / f"drawable-xxxhdpi/{name}.webp")
        save(image, PHONE / f"ardia-design/src/main/res/drawable-xxxhdpi/{name.replace('ardia_logo', 'logo_mark')}.webp")
    opaque(square("default").resize((360, 360), LZ), ANDROID_APP / "drawable-nodpi/start_app_icon.png")
    save(tile("default").resize((512, 512), LZ), ROOT / "apps/android/store/icon-512.png")


def lettering(text, size):
    font = TTFont(FONT)
    if "fvar" in font:
        font = instantiateVariableFont(font, {axis.axisTag: 650 if axis.axisTag == "wght" else axis.defaultValue for axis in font["fvar"].axes})
    glyphs, names, scale = font.getGlyphSet(), font.getBestCmap(), size / font["head"].unitsPerEm
    parts, x = [], 0
    for letter in text:
        pen = SVGPathPen(glyphs, ntos=lambda v: f"{v:.2f}")
        name = names[ord(letter)]
        glyphs[name].draw(TransformPen(pen, (scale, 0, 0, -scale, x, 0)))
        parts.append(pen.getCommands())
        x += glyphs[name].width * scale
    return "".join(parts), x


def wordmark(color):
    path, width = lettering("Gaz", 25)
    data = base64.b64encode(png_bytes(logo().resize((120, 120), LZ))).decode()
    total = f"{38 + width:.1f}"
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{total}" height="30" viewBox="0 0 {total} 30" role="img" aria-label="Gaz">'
        f'<image width="30" height="30" href="data:image/png;base64,{data}"/><path fill="{color}" transform="translate(37 23.9)" d="{path}"/></svg>\n'
    )


def web():
    face = tile("default")
    mark = logo()
    save(face.resize((256, 256), LZ), SITE / "src/assets/app-icon.png")
    (SITE / "src/assets/app-icon.svg").write_text(embedded(face.resize((512, 512), LZ), 1024))
    save(mark, SITE / "src/assets/ardia-mark.png")
    path = silhouette_path()
    (SITE / "src/assets/ardia-mark.svg").write_text(
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="1024" height="1024"><path id="mark" d="{path}" fill="#1F2937"/></svg>\n'
    )
    small = mark.resize((64, 64), LZ)
    for path in (SITE / "public/favicon.png", DOCS / "icon.png", DASHBOARD / "favicon.png"):
        save(small, path)
    for path in (SITE / "public/favicon.ico", DOCS / "public/favicon.ico"):
        mark.resize((256, 256), LZ).save(path, sizes=[(16, 16), (32, 32), (48, 48)])
    touch = square("default").resize((180, 180), LZ)
    opaque(touch, SITE / "public/apple-touch-icon.png")
    opaque(touch, DOCS / "apple-icon.png")
    save(face.resize((128, 128), LZ), DASHBOARD / "app-icon.png")
    save(mark.resize((96, 96), LZ), DASHBOARD / "ardia-mark.png")
    save(tile("default").resize((80, 80), LZ), SITE / "src/assets/winter-flat.png")
    save(tile("midnight").resize((80, 80), LZ), SITE / "src/assets/midnight-flat.png")
    save(mac_icon(face).resize((560, 560), LZ), SITE / "src/assets/features/ardia-winter.webp", lossless=False, quality=92)
    for ink, color in (("light", "#0F1926"), ("dark", "#F2F6FA")):
        (DOCS / f"public/logo-{ink}.svg").write_text(wordmark(color))


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--from", dest="source", type=Path)
    args = parser.parse_args()
    if args.source:
        ingest(args.source)
    for step in (desktop, iphone, android, web):
        step()
