# OpenMODX

Edit the Yamaha MODX from Linux, natively and in Rust. The goal is a
CLAP/VST3 plugin, in the manner of
[openaxe-plugin](https://github.com/HarleyGaniere/openaxe-plugin), for
editing Performances, Parts and Elements from inside the DAW.

The first step is to learn exactly what the MODX says over MIDI, so this
starts out as a command-line tool for talking to it and for listening in
on another editor.

## Status

- **`modx-sysex`** (crate): encodes and decodes the MODX's SysEx messages
  (parameter change and request, bulk dump and request, identity). It
  also joins SysEx that arrives in pieces and splits `.syx` files. It has
  no dependencies, so the plugin can use it as is.
- **`openmodx`** (command): lists ports, asks the MODX who it is, monitors
  it, reads the current Performance (name and Parts), requests and sets
  parameters, sends raw bytes, decodes `.syx` files and relay logs, and
  relays (see below).
- **`openmodx-plugin`** (CLAP/VST3 and standalone): finds the MODX on its
  USB MIDI port, checks that a MODX answers, and shows the Performance
  being played with its Parts' names and categories. The audio passes
  through untouched, so it can sit on any track.

The message formats come from Yamaha's *MODX Data List* ("MIDI Data
Format") and are confirmed against a MODX. What's known of its addresses
so far, from listening in on another editor, is in
[docs/protocol.md](docs/protocol.md).

## Building

Building needs Rust, a C linker and the ALSA headers (`alsa-lib-devel`).

### Fedora Kinoite (and the other Atomic desktops)

Build inside a toolbox, so nothing is layered onto the system. Create it
once:

```bash
toolbox create openmodx
```

```bash
toolbox enter openmodx
```

```bash
sudo dnf install -y cargo rust gcc alsa-lib-devel
```

Then, inside the toolbox, from the repository:

```bash
cargo build --release
```

The command is `target/release/openmodx`. It runs from the toolbox or
straight from the host: it only needs `libasound.so.2`, which Kinoite
already has, and the toolbox shares `/dev/snd` with the host.

### Fedora Workstation

```bash
sudo dnf install -y cargo rust gcc alsa-lib-devel
```

```bash
cargo build --release
```

### The plugin

The plugin also needs the X11, OpenGL and JACK headers. In the toolbox:

```bash
sudo dnf install -y pipewire-jack-audio-connection-kit-devel libX11-devel libxcb-devel xcb-util-wm-devel libXcursor-devel mesa-libGL-devel
```

```bash
cargo xtask bundle openmodx-plugin --release
```

That makes `target/bundled/OpenMODX.clap` and `OpenMODX.vst3`. Put them
where the DAW looks:

```bash
mkdir -p ~/.clap ~/.vst3
```

```bash
cp -r target/bundled/OpenMODX.clap ~/.clap/
```

```bash
cp -r target/bundled/OpenMODX.vst3 ~/.vst3/
```

To work on the window without a DAW or a MODX, there is a preview with a
made-up Performance (`--empty` shows it with nothing connected, `--light`
or `--dark` picks a theme, `--page Librarian` opens another page):

```bash
cargo run -p openmodx-plugin --example preview
```

## Using it

The MODX shows up as three ports. `MODX MIDI 1` is the instrument itself
and is the default; `--port` picks another by part of its name.

```bash
openmodx ports
```

```bash
openmodx identify
```

```bash
openmodx monitor
```

```bash
openmodx performance --save current.syx
```

```bash
openmodx performance --file current.syx
```

```bash
openmodx request "31 00 49"
```

```bash
openmodx set "31 00 49" 7F
```

```bash
openmodx decode current.syx
```

`performance` reads the Performance the MODX is playing and prints its
name and Parts; `--save` keeps it as a `.syx` file. `request` and `set`
take any address from [docs/protocol.md](docs/protocol.md) or a relay log
(`31 00 49` is a parameter of Part 1). `--device` sets the device number
(0..F) if the MODX isn't left on "All".

```bash
openmodx file "MY LIBRARY.X8L" --check --export wavs
```

`file` looks inside a MODX or Montage library file (`.X8U`, `.X8L`,
`.X8A`, `.X7U`, `.X7L`, `.X7A`) without changing it: its Performances,
Live Sets, Arpeggios and waveforms with their key and velocity zones.
`--check` makes sure writing it again gives the same bytes, `--export`
saves each waveform's zones as WAV files with their root key and loop,
and `--all` lists everything. The layout is in
[docs/files.md](docs/files.md).

```bash
openmodx make "My Bells.X8U" --name "My Bells" "Bell C3.wav" "Bell C4.wav"
```

`make` turns WAV files into a waveform in a new file to load on the MODX
(`.X8U`, `.X8L`) or Montage (`.X7U`, `.X7L`), or with `--add-to` in a copy
of another file. Each WAV becomes a zone. Its root note comes from the
WAV's own sampler data, else from a note in its name (C3 is middle C, as
the MODX names them), else C3. The keys are shared out between the roots,
and WAVs on the same root split the velocities. Rates other than 44.1,
48 or 22.05 kHz are converted to 44.1 kHz. It never overwrites a file.
It also adds a one-Part Performance of the same name that plays the
waveform, so the file shows up in Category Search once it's loaded;
`--no-performance` leaves it out.

```bash
openmodx update "OLD LIBRARY.X8L" "OLD LIBRARY 501.X8L"
```

`update` makes a copy of an older MODX file (format 5.0.0) or a Montage
file (format 4.0.5, whatever its extension) in format 5.0.1, the one the
MODX loads and the Editor plays and copies from. Performances, Arpeggios
and waveforms come across. From a 5.0.0 file, Live Sets, Patterns and
Songs are left out for now; from a Montage file, its system settings
(the MODX keeps its own). It says what it left out, and never overwrites
a file.

### Listening in on another editor

`openmodx relay` opens a virtual port called **OpenMODX Relay** and passes
everything between it and the MODX, both ways, unchanged. Each message is
printed with its time, its direction and what it decodes to.

1. Run the relay, before the editor starts (Wine lists MIDI ports only
   when it starts):

   ```bash
   openmodx relay --log session.log
   ```

2. Start the editor, and in its MIDI settings choose **OpenMODX Relay**
   for both input and output instead of the MODX.
3. Do one thing at a time in the editor (receive the current
   Performance, move one knob, change one Part's setting) and note the
   time. Each action's messages are together in the log.

To read a log again later:

```bash
openmodx decode --hex session.log
```

### Working another editor from a script

`tools/xdrive` takes screenshots and sends clicks, drags and keys to an X11
display, in pure Rust with no X tools installed. With the other editor
running in its own Xephyr display and talking to the MODX through
`openmodx relay`, a script can move one control at a time and read from
the relay log which address it changed. On Wayland, made-up input doesn't
reach XWayland windows, so the editor runs in Xephyr. In the Fedora
toolbox:

```bash
sudo dnf install -y xorg-x11-server-Xephyr
```

```bash
Xephyr :5 -screen 1920x1200 &
```

Start `openmodx relay`, then the editor with `DISPLAY=:5`, and choose
**OpenMODX Relay** in its MIDI settings. Then, for example:

```bash
DISPLAY=:5 target/release/xdrive windows
```

```bash
DISPLAY=:5 target/release/xdrive --window "MODX" shot before.png
```

```bash
DISPLAY=:5 target/release/xdrive --window "MODX" drag 400 300 400 250
```

```bash
target/release/xdrive diff before.png after.png
```

## Plan

1. ~~Confirm the message formats against the MODX.~~ Done.
2. ~~Map the Performance's address space from the Data List and from relay
   logs, into tables in `modx-sysex`.~~ Done.
3. ~~A Performance model: read the whole edit buffer, write it back, store
   it in a User slot.~~ Done.
4. The plugin: `nih-plug` and `egui` like openaxe-plugin, a CLAP/VST3
   bundled with `cargo xtask`, and a standalone build. Started: it finds
   the MODX and shows the Performance, in KDE's Breeze look, light and
   dark, following the desktop, and follows the DAW's window size. Its
   pages: Performance (the MODX's Presets, Libraries and User banks as a
   tree to choose from, searched by name and by the MODX's Main Category
   (Piano, Organ, Pad/Choir…) once their names are read, with a button
   that reads every bank not read yet; then all 16 Parts of the one playing: add, move
   and remove them, and every mapped parameter, editable), Live Sets (the
   Preset, User and Library Live Set banks, their pages and slots; the User
   banks can be changed, with a backup first), Editor (opens MODX and
   Montage library files and shows what they hold: Performances, Live
   Sets and each waveform's zones drawn over the keys, with their sound;
   plays a file's Performance on the MODX without storing it, or copies
   it as a .syx file to the Performances folder, to play or store in a
   User slot from the Performance page (AWM2, FM-X and drum Parts; the
   file's own waveforms are numbered as the MODX numbers them once it
   loads the file); makes new files, and waveforms in them from WAV files, with a
   Performance that plays each; sets each
   zone's keys, velocities, root, level, pan, tuning and loop, with the
   start, loop and end dragged on the sound's picture, snapped to zero
   crossings and checked in a close-up of the loop's join, the picture
   zoomed with the wheel; trims, normalises and fades a zone's sound,
   with undo; plays
   zones through the plugin's output (Play, or hold a key on the keymap
   to hear any key); saves
   zones as WAV and the whole as a new file), Librarian (the
   MIDI and audio takes, of this project or every project, above lanes
   that record from the MODX and play back into it in time with the DAW)
   and Utility (the MODX's UTILITY settings). A hamburger menu holds the
   Monitor (the MODX heard straight through JACK or PipeWire), MIDI In,
   the project's folder, the MIDI port and the theme.

   MIDI In plays the MODX from MIDI devices plugged into the computer (a
   KeyStep, an organ) and from the MIDI the DAW sends the plugin's track
   (arm it and turn its input monitoring on). Each source's channels go
   as played, to one channel, to any set of Parts (all 16 at once, say:
   one key plays every Part) or nowhere, and sources may overlap. The
   routing is kept with the project, and as named presets in the
   OpenMODX folder's `MIDI In` folder. Each Part listens on its own
   channel when the MODX's MIDI I/O Mode is Multi. What it's to become is
   in [docs/plan.md](docs/plan.md).

## License

GPL-3.0-or-later.
