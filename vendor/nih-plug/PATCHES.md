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
