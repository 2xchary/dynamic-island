# Dynamic Island for Windows

A small frosted bar at the top centre of the screen that opens into a set of cards when the
mouse rests on it: clock, music, volume, CPU/GPU/RAM, battery, and pages for gaming, emulation,
school and coding. Native Rust with no crate dependencies; everything is drawn and read
through Windows' own interfaces.

## Build

You need Windows 11 (64-bit) and [Rust](https://rustup.rs) 1.82 or newer (the installer offers
the Visual Studio C++ build tools it needs).

```powershell
cargo build --release
```

Run `target\release\island.exe`. To rebuild, quit it first (the × on the open island), since
Windows locks a running program.

**Starting with Windows:** a normal run adds itself to your sign-in programs
(`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, "Dynamic Island"). Switch it off in
Settings > Apps > Startup. To try it without that, use `island.exe --seconds 60`.

## Pages

- **Gaming**: CPU graph, GPU and RAM, uptime, and a reminder to restart once Windows has been
  up for 9 hours. "Later" puts it off for 4. The performance mode needs OMEN Gaming Hub.
- **Play**: starts an emulator from an external drive, and shows your controllers.
- **School**: what is due next in Canvas, and a 25-minute focus timer.
- **Balanced**: music, rings, and a shortcut to the Life Bible app.
  Click the battery card to show or hide when battery saver is on.
  Music shows the app that is really playing; click its progress bar to jump in the song.
- **Create**: GitHub (needs the [`gh`](https://cli.github.com) tool, signed in) and Claude
  (reads only session status and plan usage from Claude's files on your PC).

Anything you don't have installed simply shows as empty.

## Your settings

All optional, all plain text, kept in `Documents\Island` and never in this folder:

| File | What it holds |
| --- | --- |
| `restart-hours.txt` | Hours of uptime before the restart reminder (default 9) |
| `theme.txt` | `light` or `dark` |
| `battery-saver.txt` | `show` or `hide`: the lime leaf while battery saver (energy saver) is on |
| `canvas-calendar.txt` | Your Canvas calendar feed link. Keep it private |
| `emulator.txt` | Emulator name on line 1 (its program is that name + `.exe`), then any other files that mark its folder |
| `emulation.txt`, `controller.txt` | Remembered by the island itself |

Restart the island after changing `restart-hours.txt`, `theme.txt`, `battery-saver.txt` or `emulator.txt`.

## Testing

The options are listed at the top of `src/main.rs`. For example, this draws the Gaming page to
a picture, pretending the PC has been on for 10 hours:

```powershell
target\release\island.exe --picture out.bmp --open --preset gaming --uptime-hours 10
```

## License

[zlib](LICENSE): use it, change it and share it freely, but do not claim you made the original.
