# The OpenMODX plugin: plan

What the plugin is meant to become, in the owner's words first and then
as pieces of work. It works in the manner of
[openaxe-plugin](https://github.com/HarleyGaniere/openaxe-plugin) and
looks like it.

## What it should do

- **Look like KDE Breeze**, light and dark, following the desktop's day
  and night setting, just like openaxe-plugin.
- **Be a librarian** for both MIDI files and Performances.
- **Have every system parameter** on a page of its own.
- **Have a lane editor.**
- **Edit MIDI files and render them onto the lanes**: play the MIDI into
  the MODX and record what it plays back as audio on a lane.
- **Monitor through JACK/PipeWire**: hear the MODX directly instead of
  through the DAW.

## Pieces of work

Done so far: the MODX's whole Performance is mapped (`modx-sysex`), it can
be read, written back, stored to a User slot and renamed, and the plugin
finds the MODX and shows the Performance being played.

1. **Breeze look.** openaxe-plugin's theme (Breeze colours, Noto Sans) and
   its desktop watcher (the XDG portal's `color-scheme`, so it follows
   Plasma's day and night switch as it happens). A toolbar along the top
   with the pages, and a button to follow the desktop or pick light or
   dark. *Done.*
2. **Follow the MODX.** Read the new Performance by itself when one is
   chosen on the MODX (it sends Bank Select and Program Change), and keep
   up with edits made on its panel if it sends them. *Built, not yet tried
   on the MODX:* a Program Change from the MODX reads the Performance
   again, and System settings it reports are noted. Panel edits to the
   Performance are still to do.
3. **Performance page.** Parts with their names and categories; then the
   Part settings (volume, pan, note range, octave, arpeggio...), Elements
   and FM-X operators, effects, Motion Sequencer and control assignments,
   from the tables in `modx-sysex`. *Built, not yet tried on the MODX:*
   the Performance page shows an overview of the Parts, then Common,
   Effects and each Part's parameters (Part, Insertion Effects, Scenes,
   AWM2 Elements, FM-X) by the editor's pages, element by element. One-byte
   values can be changed: the change goes to the Performance being played
   and is read back; nothing is stored. Two-byte values, effect
   parameters, categories and catalog entries are only shown so far.
4. **Librarian.**
   - Performances: the Preset, User and Library banks by name and
     category, with search; choose one on the MODX; save a Performance to
     a `.syx` file and load one back; store to a User slot with a name;
     keep a library of files on disk.
   - MIDI files: a library of `.mid` files to open, edit and render.

   *Built, not yet tried on the MODX:* the Librarian page lists the User,
   Preset and Library banks (names read slot by slot on request and kept
   in `~/.cache/openmodx/banks.json`), searches them, chooses a
   Performance by Bank Select and Program Change, saves one to
   `~/OpenMODX/Performances`, plays a file (into the edit buffer only),
   stores the one playing or a file in a User slot (with a name, after
   saving what the slot held in `~/OpenMODX/Backups`, and reading it back
   to check), and lists `~/OpenMODX/MIDI`. Playing and storing ask first.
   The Performance page keeps the Performance being played with the DAW
   project on request, and when what's playing differs, offers to send
   the kept one back (asking first).
   - Save the Performance with the DAW project and offer to send it back
     when the project opens.
5. **System page.** Every system parameter (the Data List's System
   block: tuning, MIDI, controllers, audio I/O, and so on), read from the
   MODX and changed in place. *Built, not yet tried on the MODX:* the
   System page reads all 33 System and 11 Sequencer settings by parameter
   request, shows them by name in groups, and sends a change at once,
   reading it back to check. Setting MIDI In/Out to MIDI asks first, since
   it cuts the MODX off from USB. Choosing a Performance follows the MIDI
   I/O Mode and Channel. Still to do: Micro Tuning, user Curves and Live
   Sets.
6. **Lane editor.** Lanes like openaxe-plugin's: audio takes on a
   timeline, laid out against the DAW's tempo, dragged onto the DAW's
   tracks. *Started:* the Lanes page shows each take in
   `~/OpenMODX/Renders` as a waveform on a shared timeline, and opens the
   folder to drag takes from. Dragging straight from the plugin, the
   DAW's tempo and editing are still to do.
7. **MIDI editor.** Open a MIDI file (or record one), edit notes, and
   assign its tracks to the Performance's Parts. *Started:* the MIDI page opens a
   file from `~/OpenMODX/MIDI` as a piano roll with its tracks, shows
   which Part each channel plays in the Performance being played, and
   plays it into the MODX from a marker (on a MIDI connection of its own,
   silencing every channel when it stops). Editing and recording are
   still to do.
8. **Render.** Play the MIDI into the MODX in time and record the MODX's
   USB audio back onto lanes, one take per run, through JACK/PipeWire as
   openaxe-plugin renders through the Axe-Fx. *Built:* "Render to a take"
   on the MIDI page plays the file into the MODX from the start and
   records the MODX's first two USB outputs, plus a two second tail, to a
   32-bit float WAV in `~/OpenMODX/Renders`. Checked against a JACK server
   with a stand-in MODX that sounds while a note is held; not yet with
   the MODX.
9. **Monitor.** Route the MODX's USB audio straight to the speakers
   through JACK/PipeWire, so it's heard directly rather than through the
   DAW, with a switch and a level. *Built:* the Monitor page opens a JACK
   client (PipeWire answers as JACK) that takes the MODX's first two USB
   outputs to the first two system outputs, or to the pair picked, with a
   level, a mute and meters; it is kept with the project. Checked against
   a JACK server with a stand-in MODX (`cargo test -p openmodx-plugin --
   --ignored --test-threads=1` with `jackd -d dummy` running); not yet with the MODX.
10. **Settings.** The MIDI port and device number, and where the
    libraries are kept. *Started:* a Settings menu in the toolbar picks the
    MIDI port (or finds the MODX by itself), kept with the project. The
    device number and the folder are fixed for now.

Not possible over MIDI, so left out: Songs and Patterns, and user
waveforms and arpeggios.
