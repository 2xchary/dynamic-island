# Dynamic Island for Windows

A small frosted bar at the top centre of the screen that opens into one sheet when the
mouse rests on it. Text sits on the sheet; only levels, lists and buttons are carved in as
hollows that stretch under the mouse and fill as things grow: clock, music, volume,
CPU/GPU/RAM, battery, and pages for gaming, school and coding. While Claude works, the
footer shows one of its funny words. Native Rust with no crate dependencies; everything is
drawn and read through Windows' own interfaces.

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
- **Gaming**: three tall levels (processor, graphics, memory) and, once Windows has been up for 9 hours, a restart reminder with a cell for every hour. "Later" puts it off for 4. The performance mode needs OMEN Gaming Hub.
- **School**: what is due next in Canvas (each row fills as its deadline nears), and a 25-minute focus timer.
- **Balanced**: music, record, three levels and a shortcut to the Life Bible app.
  Click the battery level to show or hide when battery saver is on.
  Music shows the app that is really playing; click its progress bar to jump in the song.
- **Create**: GitHub (needs the [`gh`](https://cli.github.com) tool, signed in) and Claude
  (reads only session status and plan usage from Claude's files on your PC, unless you switch
  on its hooks, below).

Anything you don't have installed simply shows as empty.

For a few seconds the small bar also says when the charger goes in or out, the battery falls to
20, 10 or 5%, Claude finishes or needs you, and which app is slowing the laptop down (processor
or memory at 90% or more for 30 seconds).

## AI tools

The island shows what your AI tools are doing: Claude as its mascot, any other as its first letter.
The gear at the top opens a page of switches for which to detect, and **Add another tool** takes
any program at all. What it can tell depends on the tool:

- its program runs: *Open*;
- its window shows a stop button while it writes (named in `ai-tools.txt`, or a common name): *Working*;
- it says so itself: any tool with hooks can run `island.exe --ai-report "NAME" working`
  (or `needs`, `done`, `closed`). Claude Code's session files count as this already.

Reports lapse after half an hour. Only program names, button names and these words are
read, never conversations. Built-in names are guesses at each tool's usual program: correct one by
adding a line with the same name.

### Claude Code: what it is doing, and Allow or Deny

Off until you switch it on:

```powershell
& "target\release\island.exe" --claude-hooks on | Out-Host
```

This adds six hooks to Claude Code's `settings.json` (a copy is kept beside it) that start this very
`island.exe`; run it again if you move the program. `--claude-hooks off` takes them out. Then:

- the bar says in a few words what Claude is doing;
- when Claude asks for permission, opening the island shows the whole request. **Hold** Allow (1.2
  seconds) or Deny (0.7). Claude's own question stays open too, and whichever is answered first counts.

It is made so that nothing is answered by accident: the buttons work only once the request has been
fully in view for a second; the press must begin on the button, come from a real mouse or touchpad
(not from a program), and stay there; letting go, sliding off or a new request cancels it; there is
no keyboard shortcut and no "always allow". A request that cannot be shown completely, a question
or a plan has to be answered in Claude. Without an answer Claude asks as usual.

With the hooks on, Claude Code hands the island the tools and commands it uses. They stay in memory,
are never written down or sent anywhere, and conversations are still never read.

## Your settings

All optional, all plain text, kept in `Documents\Island` and never in this folder:

| File | What it holds |
| --- | --- |
| `restart-hours.txt` | Hours of uptime before the restart reminder (default 9) |
| `theme.txt` | `light` or `dark` |
| `battery-saver.txt` | `show` or `hide`: the lime leaf while battery saver (energy saver) is on |
| `canvas-calendar.txt` | Your Canvas calendar feed link. Keep it private |
| `ai-tools.txt` | AI tools of your own to detect: a line is the name, its program and (optionally) its stop button, with upright bars between. Read live |
| `ai-off.txt` | AI tools switched off, one a line (the settings page writes it) |

Restart the island after changing `restart-hours.txt`, `theme.txt` or `battery-saver.txt`.

## Testing

The options are listed at the top of `src/main.rs`. For example, this draws the Gaming page to
a picture, pretending the PC has been on for 10 hours:

```powershell
target\release\island.exe --picture out.bmp --open --preset gaming --uptime-hours 10
```

## License

[zlib](LICENSE): use it, change it and share it freely, but do not claim you made the original.
