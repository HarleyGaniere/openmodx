# Vendored nih-plug

A copy of [nih-plug](https://github.com/robbert-vdh/nih-plug) at commit `de42101`
(`nih_plug`, `nih_plug_derive` and `nih_plug_egui` only), ISC licensed (see `LICENSE`).
The workspace's `Cargo.toml` patches the git dependency with it.

## Changes

Host-driven editor resizing, so the plugin window follows the DAW's window:

- `src/editor.rs`: `Editor::can_resize()`, `Editor::adjust_size()` and `Editor::set_size()`,
  with defaults that keep the old fixed-size behaviour.
- `src/wrapper/clap/wrapper.rs`: `clap_plugin_gui` `can_resize`, `get_resize_hints`,
  `adjust_size` and `set_size` ask the editor.
- `src/wrapper/vst3/view.rs`: `IPlugView::canResize`, `checkSizeConstraint` and `onSize`
  ask the editor.
- `nih_plug_egui`: `EguiState::from_size_resizable()` takes a minimum size; the editor
  accepts any size from there up and applies it on its next frame.
- Two small fixes so newer compilers build it without warnings.

Keyboard focus on X11, so text fields get the keys in hosts like REAPER:

- `nih_plug_egui/src/x11_focus.rs`: while egui wants the keyboard (a text field is being
  edited), the editor's window takes the X input focus; when it stops, the focus goes back
  to the host's top-level window. baseview never asks for the focus itself (its X11
  `focus()` is unimplemented), so otherwise the host's window keeps the keys.
- `nih_plug_egui/src/editor.rs`: calls it every frame; `x11rb` on Linux.
