# SPDX-License-Identifier: GPL-3.0-or-later
"""Print the installed games as JSON: menu entries of the Game category and
Steam games."""
import glob
import json
import os
import re
import shlex

home = os.path.expanduser("~")
data_home = os.environ.get("XDG_DATA_HOME") or os.path.join(home, ".local/share")
data_dirs = (os.environ.get("XDG_DATA_DIRS") or "/usr/local/share:/usr/share").split(":")
data_dirs += ["/var/lib/flatpak/exports/share", os.path.join(data_home, "flatpak/exports/share"),
              "/var/lib/snapd/desktop"]

games, seen, steam_ids = [], set(), set()
# Not games, though Steam installs them the same way.
tools = re.compile(r"^(Proton|Steam Linux Runtime|Steamworks|Wallpaper Engine)")

libraries = {os.path.join(data_home, "Steam")}
for folder in list(libraries):
    try:
        with open(os.path.join(folder, "steamapps/libraryfolders.vdf"), errors="replace") as f:
            libraries.update(re.findall(r'"path"\s+"([^"]+)"', f.read()))
    except OSError:
        pass
for library in libraries:
    for manifest in glob.glob(os.path.join(glob.escape(library), "steamapps/appmanifest_*.acf")):
        with open(manifest, errors="replace") as f:
            text = f.read()
        appid = re.search(r'"appid"\s+"(\d+)"', text)
        name = re.search(r'"name"\s+"([^"]+)"', text)
        if appid and name and not tools.match(name[1]) and appid[1] not in steam_ids:
            steam_ids.add(appid[1])
            games.append({"name": name[1], "icon": "steam_icon_" + appid[1],
                          "command": "xdg-open steam://rungameid/" + appid[1]})

for base in [data_home] + data_dirs:
    for path in glob.glob(os.path.join(glob.escape(base), "applications/**/*.desktop"), recursive=True):
        ident = os.path.basename(path)
        if ident in seen:
            continue
        seen.add(ident)
        entry, group = {}, None
        try:
            with open(path, errors="replace") as f:
                for line in f:
                    line = line.strip()
                    if line.startswith("["):
                        group = line
                    elif group == "[Desktop Entry]" and "=" in line:
                        key, value = line.split("=", 1)
                        entry[key] = value
        except OSError:
            continue
        if ("Game" not in entry.get("Categories", "").split(";") or "Name" not in entry
                or entry.get("NoDisplay") == "true" or entry.get("Hidden") == "true"
                or ident == "steam.desktop"):
            continue
        shortcut = re.search(r"steam://rungameid/(\d+)", entry.get("Exec", ""))
        if shortcut and shortcut[1] in steam_ids:
            continue
        games.append({"name": entry["Name"], "icon": entry.get("Icon", "applications-games"),
                      "command": "kioclient exec " + shlex.quote(path)})

print(json.dumps(sorted(games, key=lambda g: g["name"].lower()), ensure_ascii=False))
