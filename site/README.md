# wallkiln.maks.top

Landing page of WallKiln. Plain HTML, CSS and JavaScript, no framework.

```bash
python3 build.py                 # reads the live catalogue and the newest release, writes public/
npx wrangler dev                 # look at it on http://localhost:8787
npx wrangler deploy              # publish
```

Text is in `src/index.html`, everything else in `static/`. Build and deploy again after a release or a new wallpaper in Discover.

The hostname also serves the Discover catalogue and the update feed (`/v1/`, R2 bucket `wallkiln-catalogue`). The Worker
passes `/v1/` through. After each deploy check that `/v1/catalogue.json` and `/v1/release.json` still answer 200.

The bucket keeps the Setup of the newest release only (`v1/releases/`): only WallKiln 0.10.2 and older download from there, and
they ask for the version `release.json` names. After a release, upload the new Setup, then `release.json`, then delete the
former Setup. All versions stay in the releases on GitHub.
`v1/tools/` keeps the archives of FFmpeg and mpv that Setup downloads, named in `windows/installer/tools.iss`. Put a new one
there before the release that names it, and never delete one: the Setups of older versions ask for it.
To take the site down, delete the Worker route; the bucket is not touched.
