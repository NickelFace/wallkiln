# Wallpaper Engine — Mechanics Reference

This file documents every configurable number that affects how the engine
runs.  Sources are noted; estimated values are marked **[estimated]**.

---

## Rendering

| Parameter | Value | Unit | Source |
|-----------|-------|------|--------|
| Target frame rate | 60 | fps | `config.fps` default |
| Minimum frame rate | 1 | fps | `config.fps.max(1)` guard |
| Scene animation speed (gradient) | 0.3× | × real-time | `scene.rs` WGSL shader constant |
| Scene animation speed (nebula) | 0.1× | × real-time | `scene.rs` WGSL shader constant |
| Screenshot resolution | 1920 × 1080 | px | `main.rs` constants |
| Screenshot frame count | 120 | frames | `main.rs` constant |

## Wayland / Layer Shell

| Parameter | Value | Unit | Source |
|-----------|-------|------|--------|
| Layer | Background | enum | `zwlr_layer_shell_v1::Layer::Background` |
| Anchor | All sides | bitfield | set_anchor(TOP|BOTTOM|LEFT|RIGHT) |
| Exclusive zone | −1 | px | `layer_surface.set_exclusive_zone(-1)` |
| Keyboard interactivity | None | enum | `KeyboardInteractivity::None` |
| wl_compositor version cap | 5 | — | registry bind cap |
| zwlr_layer_shell version cap | 4 | — | registry bind cap |

## Fullscreen Pause

| Parameter | Value | Unit | Source |
|-----------|-------|------|--------|
| Fullscreen poll interval | 1 | seconds | `fullscreen.rs` POLL_SECS constant |
| dbus-send timeout | (default) | ms | system default |

## Video Playback (mpv)

| Parameter | Value | Note | Source |
|-----------|-------|------|--------|
| Video output | wlayer | — | `--vo=wlayer` **[estimated]** — requires mpv wlayer patch |
| Loop | inf | — | `--loop=inf` |
| Audio | off | — | `--no-audio` default; user can override via config **[estimated]** |
| Fill mode | panscan=1.0 | — | crop to fill screen **[estimated]** |
| mpv IPC connect retries | 20 | — | `video.rs` |
| mpv IPC retry delay | 100 | ms | `video.rs` |

## Config File

Located at `~/.config/wallpaper-engine/config.toml`.

```toml
[wallpaper]
type = "scene"
scene = "gradient"   # or "nebula"

fps = 60
pause_on_fullscreen = true
```

---

*Values marked **[estimated]** are reasonable defaults not taken from a
running original — they can be tuned by the user.*
