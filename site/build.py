#!/usr/bin/env python3
"""Builds the wallkiln.maks.top site into public/.

The wallpapers come from the live Discover catalogue and the download links from the
newest GitHub release (needs `gh`), so after a release or a new wallpaper just run it again.
"""
import hashlib, html, io, json, pathlib, re, shutil, subprocess, urllib.error, urllib.request, zipfile

HERE = pathlib.Path(__file__).parent
OUT = HERE / "public"
CACHE = HERE / ".cache"
SITE = "https://wallkiln.maks.top"
REPO = "NickelFace/wallkiln"
FIRST = "lagoon"          # shown on the stage at first
MAX = 100 << 20           # no wallpaper in the catalogue is near this


def get(path):
    with urllib.request.urlopen(urllib.request.Request(f"{SITE}/v1/{path}", headers={"User-Agent": "curl/8"}), timeout=60) as r:
        return r.read(MAX)


def wallpaper_zip(w):
    file = CACHE / f'{w["id"]}-{w["version"]}.zip'
    data = file.read_bytes() if file.exists() else get(f"wallpapers/{file.name}")
    if hashlib.sha256(data).hexdigest() != w["sha256"]:
        raise SystemExit(f"{file.name}: checksum differs from the catalogue")
    CACHE.mkdir(exist_ok=True)
    file.write_bytes(data)
    return zipfile.ZipFile(io.BytesIO(data))


def size(n):
    return f"{n / 1e6:.0f} MB" if n >= 1e7 else f"{n / 1e6:.1f} MB" if n >= 1e6 else f"{n / 1e3:.0f} kB"


def short(text, most=230):
    """The first sentences of a description, as many as fit beside the stage."""
    out = ""
    for part in re.split(r"(?<=[.!?]) ", text):
        if out and len(out) + len(part) > most:
            break
        out += (" " if out else "") + part
    return out


def tools():
    """FFmpeg and mpv, as the Setup of Windows downloads them."""
    text = (HERE.parent / "windows/installer/tools.iss").read_text("utf-8")
    pins = dict(re.findall(r'^#define (\w+) "(.*)"', text, re.M))
    fill = {}
    for name in "Ffmpeg", "Mpv":
        url = pins["ToolsUrl"] + pins[name + "File"]
        try:
            urllib.request.urlopen(urllib.request.Request(url, method="HEAD", headers={"User-Agent": "curl/8"}), timeout=60).close()
        except urllib.error.HTTPError:
            print(f"{url} is not there: the page links to the builder instead")
            url = pins[name + "Else"]
        up = name.upper()
        fill |= {up + "_URL": html.escape(url), up + "_SIZE": size(int(pins[name + "Bytes"])), up + "_VERSION": pins[name + "Version"]}
    return fill


def main():
    OUT.mkdir(exist_ok=True)
    for old in OUT.iterdir():                    # keep the folder itself: `wrangler dev` watches it
        shutil.rmtree(old) if old.is_dir() else old.unlink()
    shutil.copytree(HERE / "static", OUT, dirs_exist_ok=True)

    items = json.loads(get("catalogue.json"))["wallpapers"]
    items.sort(key=lambda w: w["id"] != FIRST)
    tiles = []
    for w in items:
        z = wallpaper_zip(w)
        project = json.loads(z.read("project.json"))
        name = f'{w["id"]}-{w["version"]}'
        (OUT / "img/w").mkdir(exist_ok=True)
        (OUT / f'img/w/{w["id"]}.jpg').write_bytes(z.read(project["preview"]))
        src = sound = ""
        if w["type"] == "web":
            home = OUT / "live" / w["id"]
            z.extractall(home)                       # zipfile drops .. and absolute paths
            (home / "project.json").unlink()
            (home / "preview.jpg").unlink(missing_ok=True)
            page = home / project["file"]
            text = page.read_text("utf-8")
            sound = "1" if "wallpaperRegisterAudioListener" in text else ""
            if sound:                                # stands in for the sound WallKiln would pass on
                tag = '<script src="/js/beat.js"></script>'
                at = text.index("<script")
                text = text[:at] + tag + text[at:]
            page.unlink()
            (home / "index.html").write_text(text, "utf-8")
            src = f'/live/{w["id"]}/'
        e = lambda s: html.escape(str(s), quote=True)
        on = ' aria-pressed="true"' if w["id"] == FIRST else ' aria-pressed="false"'
        tiles.append(
            f'<li><button type="button"{on} data-src="{src}" data-sound="{sound}" data-zip="/v1/wallpapers/{e(name)}.zip" '
            f'data-size="{size(w["bytes"])}" data-text="{e(short(w["description"]))}">'
            f'<img src="/img/w/{e(w["id"])}.jpg" alt="" width="640" height="360" loading="lazy">'
            f'<span>{e(w["title"])}</span></button></li>')
        if w["id"] == FIRST:
            first = w | {"zip": f"/v1/wallpapers/{name}.zip"}

    tag = json.loads(subprocess.check_output(["gh", "release", "list", "-R", REPO, "-L", "1", "--json", "tagName"]))[0]["tagName"]
    assets = json.loads(subprocess.check_output(["gh", "release", "view", tag, "-R", REPO, "--json", "assets"]))["assets"]
    pick = lambda end: next(a for a in assets if a["name"].endswith(end))
    exe, deb, sums = pick(".exe"), pick(".deb"), pick("SHA256SUMS")

    page = (HERE / "src/index.html").read_text("utf-8")
    fill = {
        "TILES": "\n".join(tiles), "COUNT": str(len(items)), "VERSION": tag.lstrip("v"),
        "EXE": exe["url"], "EXE_SIZE": size(exe["size"]), "DEB": deb["url"], "DEB_SIZE": size(deb["size"]),
        "DEB_NAME": html.escape(urllib.request.unquote(deb["url"].rsplit("/", 1)[1])), "SUMS": sums["url"],
        "NOTES": f"https://github.com/{REPO}/releases/tag/{tag}",
        "FIRST_ID": first["id"], "FIRST_TITLE": html.escape(first["title"]), "FIRST_TEXT": html.escape(short(first["description"])),
        "FIRST_ZIP": first["zip"], "FIRST_SIZE": size(first["bytes"]),
    }
    for k, v in (fill | tools()).items():
        page = page.replace("{{" + k + "}}", v)
    if "{{" in page:
        raise SystemExit("a placeholder was left in the page")
    (OUT / "index.html").write_text(page, "utf-8")
    print(f"{len(items)} wallpapers, WallKiln {tag}, {sum(f.stat().st_size for f in OUT.rglob('*') if f.is_file()) / 1e6:.1f} MB in {OUT}")


main()
