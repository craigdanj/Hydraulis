# Hydraulis

A **tonewheel drawbar organ**, as a desktop app for macOS, Windows and Linux and
a **CLAP, VST3, LV2 and AU plugin**. Audio, MIDI and plugin formats come from
**Ichos**; the front panel is built with **crug**.

## Run

Hydraulis sits next to its two libraries:

```
projects/
├── Ichos/
├── crug/
└── Hydraulis/   ← this folder
```

```bash
cargo run --release                              # the desktop app on the default output
cargo run --release -- --list-devices            # audio outputs and MIDI inputs
cargo run --release -- --output "MacBook Pro Speakers" --buffer 128

cargo ichos bundle hydraulis --release           # .clap, .vst3 (+ .component on macOS, .lv2 on Linux) in target/bundled
cargo ichos install hydraulis --release          # build them and copy them to your plugin folders
cargo test

tools/bundle-macos.sh                            # Hydraulis.app with its icon, in target/bundle (--install copies it to ~/Applications)
```

<img src="docs/logo/hydraulis-icon.svg" width="96" alt="Hydraulis icon"> The icon: a rank of brass organ pipes over amber water, after the ancient
water organ the instrument is named for. It is drawn in code (`src/icon.rs`) for the window and Dock and
kept in step with `docs/logo/hydraulis-icon.svg`, which the app bundle uses.

Play it with a MIDI keyboard, the on-screen manual, or the computer keyboard
(`A W S E D F T G Y H U J K O L P ;`, with `Z` / `X` to change octave).

| MIDI | Does |
|---|---|
| Notes | Every key, no voice limit: an organ never steals notes |
| CC 1 (mod wheel) | Past halfway, switches the rotor to fast |
| CC 11 (expression) | Swell pedal; it also drives the preamp harder |
| CC 120 / 123 | All sound off / all notes off |

Right-click any control for MIDI learn. ⌘Z / ⇧⌘Z (Ctrl+Z / Ctrl+Y) undo and
redo, and the preset bar holds the factory registrations and your own.

## The sound

Each stage is modelled on how the electromechanical instrument works rather
than layered from samples.

| Stage | What it does |
|---|---|
| **Tonewheels** | 91 wheels from C1 to F♯8, all turning all the time with their own phases. Keys only close contacts, so two keys sharing a wheel share its phase, and the drawbars fold back an octave at both ends of the range. The low wheels carry a little third harmonic and the top octaves roll off. |
| **Drawbars** | Nine busbars (16′, 5⅓′, 8′, 4′, 2⅔′, 2′, 1⅗′, 1⅓′, 1′), about 3 dB a step. Heavy registrations make the generator sag slightly. |
| **Key click** | Each key's nine contacts close at slightly different times and bounce, so click comes from the contacts themselves. *Click* sets how fast they close, how widely they scatter and how much they bounce. |
| **Leakage** | Crosstalk into the wheels an octave either side, plus a faint floor of every wheel while you play. |
| **Percussion** | 2nd or 3rd harmonic, soft or normal, fast or slow. It's single-triggered, so it strikes only on detached notes. While it's on it takes the 1′ busbar, and at normal volume it drops the drawbars 3 dB. |
| **Vibrato / chorus** | A scanned delay line swept at 6.86 Hz (V1–V3), or the scanned signal mixed with the dry one (C1–C3). |
| **Preamp** | Treble roll-off, then a 4× oversampled asymmetric valve stage that adds even harmonics at any drive. |
| **Rotary speaker** | An 800 Hz Linkwitz-Riley crossover feeds a horn and a drum with their own inertia: the horn spins up in about a second, the drum in several. Two microphones each hear Doppler, beaming and a back-wall reflection. Stop, slow and fast, width, and horn/drum balance. |
| **Room** | A small, warm reverb. |

## Layout

| Path | |
|---|---|
| `src/dsp/tonewheels.rs` | The generator |
| `src/dsp/manual.rs` | Keys, contacts, drawbars, percussion, leakage |
| `src/dsp/scanner.rs` | Vibrato and chorus |
| `src/dsp/drive.rs` | Preamp and overdrive |
| `src/dsp/rotary.rs` | Rotary speaker |
| `src/lib.rs` | The Ichos plugin: events, parameters, presets, editor |
| `src/ui/` | The crug front panel: drawbars, rotor view, controls |
| `presets/` | Factory registrations |

## Licence

MIT.
