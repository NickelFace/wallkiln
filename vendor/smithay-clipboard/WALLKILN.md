smithay-clipboard 0.7.3 (MIT, see LICENSE) with one addition: `src/dnd.rs` and
the drag handlers in `src/state.rs` hand files dragged over the window to
WallKiln, which winit 0.30 does not do on Wayland. Nothing else is changed;
the examples and dev-dependencies are left out. Drop this copy once winit
takes drops on Wayland itself.
