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
- After trying it in REAPER: follow the DAW's window size; lanes in the
  Librarian as in openaxe-plugin, recording MIDI instead of audio, with
  the takes kept in the project's folder and a master folder; no MIDI or
  Monitor tabs (the Monitor and the theme in a hamburger menu like
  Dolphin's); all 16 Parts on the Performance page, with + and − and any
  channel.
- Then: the Librarian is for the recorded takes, MIDI and audio, like
  openaxe-plugin's Takes tab; the MODX's Performances go on the
  Performance page, nested as Presets, Libraries, User; System is called
  Utility, as on the MODX.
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
   All 16 channels are listed: + adds a Part (an empty AWM2 Part, a copy
   of one, or a Part of a Performance file) on the next free channel or
   any other, − takes one out, and a Part's channel can be changed (a
   Part already there swaps). Those gather in a draft that's sent as the
   whole Performance, into the edit buffer, after asking.
4. **Librarian.**
   - Performances: the Preset, User and Library banks by name and
     category, with search; choose one on the MODX; save a Performance to
     a `.syx` file and load one back; store to a User slot with a name;
     keep a library of files on disk.
   - MIDI: the project's takes, and a library of `.mid` files in
     `~/OpenMODX/MIDI` (every take is copied there) to use in any project.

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
5. **Utility page** (was System). Every system parameter (the Data List's System
   block: tuning, MIDI, controllers, audio I/O, and so on), read from the
   MODX and changed in place. *Built, not yet tried on the MODX:* the
   System page reads all 33 System and 11 Sequencer settings by parameter
   request, shows them by name in groups, and sends a change at once,
   reading it back to check. Setting MIDI In/Out to MIDI asks first, since
   it cuts the MODX off from USB. Choosing a Performance follows the MIDI
   I/O Mode and Channel. Still to do: Micro Tuning, user Curves and Live
   Sets.
6. **Lanes.** Lanes like openaxe-plugin's, under the Librarian, with MIDI
   takes instead of audio. *Built, checked with a stand-in MODX, not yet
   with the MODX:* each lane has mute, arm and a channel (as played, or
   1–16 for a Part); Record with Play (the DAW's, or the lanes' own
   transport at its own tempo) records what's played on the MODX onto the
   armed lanes as MIDI files in the project's folder
   (`~/OpenMODX/Projects/<project>/MIDI`, or a folder chosen in the menu,
   such as the DAW project's), with a copy in `~/OpenMODX/MIDI`. The lanes
   play back into the MODX in time with the DAW, on a MIDI connection of
   their own; takes are moved by dragging (to other lanes too), placed
   from the project's takes or the library, and taken off with Delete.
   The arrangement is kept with the DAW project. A take's ends are
   trimmed by dragging its edges, S (or Split) splits the picked take at
   the playhead, and "MODX delay" plays the lanes that many milliseconds
   early, to make up for the MODX being heard later than the DAW's audio.
7. **MIDI editor.** Edit a take's notes. *Built, not yet tried on the
   MODX:* double-clicking a take opens its notes in a piano roll: drag to
   move them, drag a note's end to lengthen it, double-click to add one,
   Delete to take one out, and change the picked note's velocity. Saving
   writes a new take beside the old file, which the block then plays.
8. **Render.** Play the MIDI into the MODX in time and record the MODX's
   USB audio back onto lanes, one take per run, through JACK/PipeWire as
   openaxe-plugin renders through the Axe-Fx. *Built:* "Render to audio"
   on the lanes plays them into the MODX from the start and
   records the MODX's first two USB outputs, plus a two second tail, to a
   32-bit float WAV in `~/OpenMODX/Renders`. Checked against a JACK server
   with a stand-in MODX that sounds while a note is held; not yet with
   the MODX.
9. **Monitor.** Route the MODX's USB audio straight to the speakers
   through JACK/PipeWire, so it's heard directly rather than through the
   DAW, with a switch and a level. *Built:* the Monitor (in the menu) opens a JACK
   client (PipeWire answers as JACK) that takes the MODX's first two USB
   outputs to the first two system outputs, or to the pair picked, with a
   level, a mute and meters; it is kept with the project. Checked against
   a JACK server with a stand-in MODX (`cargo test -p openmodx-plugin --
   --ignored --test-threads=1` with `jackd -d dummy` running); not yet with the MODX.
10. **Settings.** The MIDI port and device number, and where the
    libraries are kept. *Started:* the hamburger menu picks the MIDI port
    (or finds the MODX by itself), kept with the project, and where the
    project's takes go. The device number and the OpenMODX folder are
    fixed for now.

## To check on the MODX

Built and passing their tests, but not yet tried with the MODX. To go
through once building settles:

- Effect parameters, effect Types and Presets, Sub Categories, preset
  Waveforms and Arp Types changed from the Performance page (a new Type
  or Preset reads the Performance again).
- Tempo Sync and "Follow the MODX's panel" kept with the project.
- Editor: "Make a 5.0.1 copy" of a 5.0.0 or 4.0.5 file.
- Utility: reading and changing user Micro Tuning tables and Curves.
- Lanes: recording and playback with the MODX, trimming takes by their
  edges, splitting at the playhead, and the MODX delay setting.
- The MIDI editor: moving, lengthening, adding and taking out notes,
  velocity, and saving as a new take.
- Render to audio and the Monitor with the MODX.
- Edits made on the MODX's own panel showing in the plugin.
- Back up and restore (in the menu): backing up the User and Library
  banks to files, restoring a backup's User banks, and importing .syx
  files into User slots.
- The Sampler (Sampler… in the menu): notes cut cleanly, loops
  that hold, the SFZ in sfizz, and the .X8L loading on the MODX.
- Sampling another synth (the Atelier on its own port, through the A/D
  Input and through another audio input).
- Round robins and release samples in sfizz.
- Controller moves on the lanes: a MIDI block draws the controllers
  its take moves (mod wheel, expression, sustain, pitch bend) as amber
  steps along its bottom, the busiest three; the hover lists them.
  Double-clicking those lines opens the MIDI editor on that controller's
  lane. Check: a real take with expression and sustain draws sensibly,
  and a trimmed or cut block starts at the value it had there.
- Stacked takes on the lanes, as REAPER's: pick a MIDI block, **Render
  to a take** (the MODX plays it; the audio is stacked in the same block
  and plays from the plugin's output, its first MODX-delay ms skipped so
  it lines up). T or **Next take** switches between the notes and the
  audio; cutting cuts both; **Explode** takes them apart; Shift+click
  picks more blocks for **Implode N into takes**. Audio takes can be
  dragged from the Librarian onto lanes too. Check: the audio lines up
  with the notes (adjust MODX delay), no clicks while playing or
  looping, the DAW's own tempo, and Theme → Audio takes in a colour of
  their own.
- The MIDI editor (double-click a take on a lane), now like REAPER's:
  drag on empty space to pick a group, Shift/Ctrl+click to add, click a
  key to pick that key's notes; drag notes (Ctrl+drag copies), drag
  either end; Draw (D) draws by dragging; Alt+click deletes; Shift goes
  off the grid. Keys: Ctrl+Z/Ctrl+Shift+Z, Ctrl+A/C/X/V/D, Delete, Q,
  arrows (Shift: octaves), Esc, Ctrl+S. Grid 1/4 to 1/64, straight or
  triplet; Notes length; colour by velocity, channel or pitch; one
  channel at a time; Follow the play position. The lane under the notes:
  velocity, pitch bend, channel pressure and any CC (drag draws,
  right-drag rubs out). Wheel scrolls keys, Shift+wheel sideways,
  Ctrl+wheel zooms, Alt+wheel row height, middle-drag pans.
- Colours: Menu → Theme → Accent colour (the first swatch follows the
  desktop, e.g. "Accent color from wallpaper"); each lane's colour
  square in its header. The accent is kept in ~/.config/openmodx/colors.json.
- The lanes' transport as REAPER's: Go to start (Home), Go to end (End),
  Play, Pause (goes on from where it is), Stop (back to where Play was
  pressed, again to the start; Space), Record, Loop.
- The sampler's Input level meter (Listen): too low, OK and too hot
  while playing the synth, the clip warning staying until Reset.
- Finding the Effect Switch settings (UTILITY) with `openmodx watch
  --performance`, flipping one switch at a time, so the sampler can
  record dry by itself.
- Check the level: clipping and quiet both caught, with the A/D Input's
  Gain knob; normalizing.
- An updated 4.0.4 Montage Library loading on the MODX (its update
  matches the 2025 backup: 112 of 112 the same).

## The sampler

Sampler… (in the menu) plays a synth note by note (keys from low
to high every few keys, at each velocity layer, held and released for
the times set) and records the MODX's USB audio, as Render does. Each
note is cut out where it starts and ends, the delay before the first one
setting it for all; a loop can be found in each held note (between
rising zero crossings, where the sound after each is most alike). It
writes, in a new folder in `~/OpenMODX/Samples`: the notes as 24-bit
WAVs whose `smpl` chunk gives the root key and loop, an SFZ file mapping
them (keys halfway to the next sample, velocities up to each layer's),
and a MODX Library file (.X8L) with them as one waveform (16-bit, at
most 256 keybanks) and a Performance that plays it. Nothing is written
over. Another synth can be sampled too: the notes go to its own MIDI
port ("Play on") and its audio is recorded from the MODX (into the A/D
Input, the Performance's A/D Part on) or any other audio input ("Record
from"). The noise before the first note sets where a note starts and
ends, so an analog synth's hiss isn't taken for sound. "Check the level"
plays the lowest, middle and highest keys at the loudest velocity and
says to turn the gain down (a sample at full scale, or the wave held
flat at a loud value, as a clipped input does) or up (peaking under
-18 dB); sampling says the same when it's done. The Input level row's Listen
shows the input live while the synth is played: a meter over -60..0 dB
with the good range (-18 to -1 dB) marked, the loudest peak of the last
3 s, and too low, OK or too hot (clipping stays until Reset).
Normalizing raises the
level so the loudest peak is at -1 dB: all notes by one gain (the
layers keep their difference) or each note on its own. Round robins: each note sampled several times, the SFZ playing them in
turn (seq_length/seq_position); the MODX file keeps the first. Release
samples: what sounds from each note off on, faded in over 5 ms, played on
key up (trigger=release) while the note itself stops in 30 ms; not in the
MODX file. Effects are recorded with the sound (reverb and delay tails
cut short when a key goes up early, chorus caught at one point of its
sweep, a loop jumping in it), so it's best to sample dry: the MODX's
Effect Switch page (UTILITY) turns them off for the whole synth. Later:
those switches from OpenMODX once their addresses are learned (by
watching what the MODX sends when they're turned), the MODX's own
Key Off and Cycle elements for releases and round robins in the MODX
file, Decent Sampler.

Not possible over MIDI, so left out: Songs and Patterns, and user
waveforms and arpeggios.

## Later: beyond the MODX

OpenMODX may grow into a tool for more than one instrument ("OpenSynth"):
find out which synth or workstation is attached (by its MIDI identity
reply), and convert presets between instruments and plugins, as far as
their sounds allow. The MODX's file and SysEx formats, MIDI In and the
library files are the first pieces. Arturia controllers are left to
SysEx Controls (codeberg.org/soyer/sysex-controls), which already edits
them on Linux.
