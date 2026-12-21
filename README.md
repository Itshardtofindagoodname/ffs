<picture>
  <source media="(prefers-color-scheme: dark)" srcset="public/ffs-light.svg">
  <img src="public/ffs.svg" width="96" height="96" alt="The ffs logo, a winking face">
</picture>

# ffs

A fast, animated terminal, written in Rust.

![A tour of ffs: history, search, files and websites next to the shell, panes and themes](website/demo.gif)

## Install

Run the command for your system. It downloads the latest release, checks it and installs it.

**Windows**, in PowerShell:

```powershell
irm https://raw.githubusercontent.com/Itshardtofindagoodname/ffs/main/install.ps1 | iex
```

**macOS**, in Terminal:

```sh
curl -fsSL https://raw.githubusercontent.com/Itshardtofindagoodname/ffs/main/install.sh | sh
```

**Linux** (x86_64), in a terminal:

```sh
curl -fsSL https://raw.githubusercontent.com/Itshardtofindagoodname/ffs/main/install.sh | sh
```

With apt this installs the `.deb` and asks for your password. Elsewhere it puts `ffs` in `~/.local/bin` and
adds it to your apps, with its icon.

You can also download the files yourself from the
[latest release](https://github.com/Itshardtofindagoodname/ffs/releases/latest). They are not signed yet, so a browser
download gets a warning. On Windows choose "More info", then "Run anyway". On macOS, allow ffs under System Settings,
Privacy & Security.

When a newer version is out, ffs says so at the bottom of the window. Click that, or run `ffs update`: on Windows it
downloads and checks the new version, closes all ffs windows and opens the new one. On macOS and Linux it opens the
download page. Once a day ffs asks GitHub which version is the newest, `ffs updates off` stops that.

Developed on Windows. On Linux and macOS only the automated tests have run so far.

## Build

```
cargo build --release
```

Windows needs the MSVC toolchain with the C++ Build Tools. Build from PowerShell, Git Bash has its own `link`.

## Use

| command | |
|---|---|
| `ffs` | open a window |
| `ffs <folder>` | open a window in that folder |
| `ffs quit` | close everything |
| `ffs settings` | list all settings |
| `ffs theme nord` | change a setting, open windows follow |
| `ffs theme` | show the choices |
| `ffs font ~/Downloads/Hack.ttf` | add a font file and use it |
| `ffs show <file or address>` | look at it next to the shell, `--tab` for a tab, `--close` |
| `ffs agents on` | tell AI agents about that |
| `ffs default-terminal on` | open programs and scripts in ffs (Windows 11) |
| `ffs shell`, `ffs shell git-bash` | list the shells, choose the one for new tabs |
| `ffs update` | install the newest ffs |
| `ffs why-slow` | find slow lines in your shell profile |
| `ffs add <url or zip>` | install a pack |
| `ffs packs`, `ffs remove <pack>` | list and remove packs |

| keys (Cmd instead of Ctrl+Shift on macOS) | |
|---|---|
| Ctrl+Shift+K | command palette |
| Ctrl+, | settings |
| Ctrl+Space | suggest commands and files |
| Ctrl+Shift+M | start or stop recording |
| Ctrl+Shift+T, Ctrl+Shift+N | new tab, new window |
| Ctrl+Shift+Y, or the arrow next to + | new tab with another shell |
| Ctrl+Tab, Ctrl+Shift+Tab | next tab, previous tab |
| Ctrl+Shift+W | close |
| Ctrl+Shift+F | search the output |
| Ctrl+Shift+L | list the links and files on the screen |
| Ctrl+Shift+P | move the preview to a tab, or back |
| Ctrl+Shift+D, Ctrl+Shift+S | split to the right, down |
| Ctrl+Shift+J, Ctrl+Shift+Z | next pane, show only this pane |
| Ctrl+Shift+C, Ctrl+Shift+V | copy, paste |
| Ctrl+V, right click | paste, on Windows. With text selected, a right click copies it |
| Ctrl+Plus, Ctrl+Minus, Ctrl+0 | text size |
| Shift+PageUp, Shift+PageDown | scroll |

Shift selects text in programs that use the mouse.

ffs stays in the background after the last window closes, so the next one opens at once.
`background = false` turns that off.

It also keeps one shell started for the next tab or window. `prewarm = false` turns that off.

### Links and previews

Ctrl+click (Cmd+click on macOS) a web address or a file name in the output, and it opens next to the shell. Names like
`src/app.rs:120` go to that line. Ctrl+Shift+click opens it outside of ffs: in the browser, or the program for that kind
of document.

| what | how |
|---|---|
| Markdown, text, source code, folders | in the colors and font of the terminal, with working links |
| PNG, JPEG, GIF, WebP, BMP, ICO | Ctrl+wheel zooms |
| PDF, HTML, SVG, audio, video, web pages | in a web view, on Windows and macOS. Linux opens them in your own programs |

A preview follows changes of its file. Drag the line next to it to change its width. Its buttons go back, reload, open
the page outside, move it to a tab of its own and close it. Pages cannot use the camera, the microphone or your
location, cannot download files and cannot start programs. Pictures from the web are not loaded in Markdown files.

`ffs show notes.md` and `ffs show http://localhost:3000` do the same from any shell or script.

### AI agents

`ffs agents on` adds ffs to Claude Code, Codex and Gemini CLI. From their next start they know that this terminal can
show files and web pages, so "open the report" opens it right next to the conversation. `ffs agents off` takes it back.

For any other agent, add the MCP server `ffs mcp`, or write into its instructions: *Run `ffs show <file or address>` to
show the user a document, a picture or a web page.*

### Search

Ctrl+Shift+F searches everything that can be scrolled back to. Enter goes to older matches, Shift+Enter to newer ones.

| keys | |
|---|---|
| Alt+C | match upper and lower case |
| Alt+R | regular expression |
| Ctrl+Enter | copy every line with a match |

### Panes

Split as often as you like, and drag the lines between the panes to resize them. Ctrl+Shift+Z shows only the pane in use
and brings the others back. The X at the top of a pane closes only that one.

Drag things where you want them. A mark shows where they will go, and Esc cancels.

| drag | to | |
|---|---|---|
| a tab | a side of a pane | puts it next to that pane, to the left, right, above or below |
| a tab | the edge of the window | puts it next to all the panes together |
| the top line of a pane | a side of another pane, or the edge | moves the pane |
| the top line of a pane | the tabs | gives it a tab of its own |
| a tab | between other tabs | changes the order |

A tab brings all its panes with it and they stay a group. So put B below A, then drag C to the right edge: A and B
share the left side, C has the right one.

### Shells

The Shell page of the settings lists what is installed: PowerShell, Windows PowerShell, Command Prompt, Git Bash,
Nushell and your WSL systems on Windows, and the shells of `/etc/shells` elsewhere. New tabs start the marked one. The
arrow next to + opens one tab with another, and a split starts the same shell as the pane it came from. Azure Cloud Shell
is in that list too, it opens as a web page.

Command Prompt, Nushell and WSL have no input box and no command blocks. Add more to the list in `ffs.toml`:

```toml
[[shells]]
name = "My server"
program = "ssh"
args = ["me@example.com"]
```

### TERM on Linux

On Linux `TERM` is `xterm-ffs`, and ffs brings the description that programs need for it. Other computers do not have
that. If a program says `unknown terminal type` after `ssh`, copy it there once:

```sh
infocmp -x xterm-ffs | ssh me@example.com -- tic -x -
```

or connect with `TERM=xterm-256color ssh me@example.com`. The same goes for `sudo`, unless ffs came from the `.deb`.

### Default terminal

On Windows 11, `ffs default-terminal on` opens console programs and scripts in ffs, for example a `.bat` file you
double-click. It uses the console host of Windows Terminal, which has to stay installed. The settings of Windows do not
list ffs, and changing the terminal there turns it off again, as does `ffs default-terminal off`.

The installer also adds "Open in ffs" to the menu of folders. On Windows 11 it is under "Show more options".

### Layout

The shell, folder and branch are at the top, commands and their output in the middle, and you type in the box at the
bottom. Full-screen programs like vim get the whole pane. This layout hides your shell's
own prompt, oh-my-posh and the like too. `ffs input inline` brings it back, and you type after it as usual. Shells that
are not listed below always work that way.

### Command blocks

Every command shows its run time and exit code. Needs PowerShell, bash 4.4, zsh or fish, and works with oh-my-posh,
starship and the like.

| keys | |
|---|---|
| Ctrl+Shift+O | copy its output |
| Ctrl+Shift+E, or click the bar next to it | fold its output |
| Ctrl+Shift+R | type it again |

When ffs is in the background, it notifies you when a command that ran for 10 seconds ends, and when a program asks
for attention.

### Suggestions

ffs completes commands you ran before in grey; Right or End accepts. It stays out of the way when the shell does this
itself. Ctrl+Space opens a list of commands and files.

Commands are kept in `history.txt` in the data folder. Those that start with a space or contain words like `password` or
`token` are not. bash hides the leading space from ffs.

### Recording

ffs records itself, no screen recorder needed. Every frame comes straight from the GPU with all effects, and other
windows, notifications and the desktop are never in the picture. Web pages in a preview are not either.

1. Give the window the size the video should have. A recording ends when the size changes.
2. Press Ctrl+Shift+M, or choose "Start or stop recording" in the command palette. A red sign at the bottom shows the
   time. It is not part of the recording.
3. Press Ctrl+Shift+M again. ffs shows where the file is: `ffs-1.gif`, `ffs-2.gif` and so on in your videos folder.

| | |
|---|---|
| `ffs recording mp4` | record MP4, smaller and with all colors. Needs [ffmpeg](https://ffmpeg.org/download.html) on the PATH |
| `ffs recording gif` | back to GIF, which needs nothing |
| `folder = "~/clips"` under `[recording]` in `ffs.toml` | save somewhere else |
| `record = "F9"` under `[keys]` in `ffs.toml` | another shortcut |

For a good recording, use larger text (`ffs size 18`) and a window of about 1000 by 600 pixels. See-through windows are
solid while they are recorded.

### Animations

Text is always on screen at once, effects only change how it is drawn. They work in every shell and in full-screen
programs like vim.

```toml
[animations]
enabled = true          # follows the system setting by default
speed = 1.0             # 0.25 to 4
typing = "glitch"       # `ffs typing` lists them all, the same goes for the next three
backspace = "dissolve"
completion = "scramble"
history = "wipe"
submit = true           # fade the command on Enter
reveal = true           # fade in output
power = true            # sparks and cursor trail
```

### Cursor

```toml
cursor_blink = true

[cursor]
shape = "block"         # rounded, bar, underline, outline
motion = "glide"        # jump, spring, stretch
blink = "blink"         # fade, pulse
glow = false
```

Programs like vim can still ask for another shape.

### Tabs

```toml
[tabs]
place = "top"           # bottom, left
style = "pill"          # line, block, plain
label = "shell"         # folder, both
width = "fit"           # equal
```

### Fonts

The Text page of the settings lists the fonts of ffs and the monospace fonts on your computer. "Add font files..."
takes `.ttf`, `.otf` and `.ttc` files, for example from your downloads. Choose all styles of a font at once to get its
bold and italic too. ffs copies them into the `fonts` folder next to `ffs.toml`, delete them there to remove them.

### Glass

The themes that start with `glass` show what is behind the window, frosted, with light on the edges of the panes. They
look best over a colorful desktop, or with a background of their own: `ffs theme glass-ocean`, `ffs wallpaper aurora`.
Lower `opacity` to see more. The blur needs Windows 11 or macOS, on Linux it depends on the desktop.

### Background and opacity

```toml
opacity = 85            # 10 to 100
blur = true

[wallpaper]
image = "~/Pictures/hills.jpg"   # or "desktop" (Windows), or painted by ffs in the colors of the theme:
                                 # aurora, gradient, haze, waves, stars, grid, dots, rain
style = "image"                  # or "ascii", "ascii-theme"
transparency = 70
fit = "fill"                     # or "whole"
blur = 0                         # to 100
```

## Packs

A pack is a zip with themes and effects. Install it with `ffs add` or drop it on the settings panel.

```
pack.toml            name = "ember"; optional: about, author
themes/ember.toml    bg, fg, dim, selection, accent = "#1a1210"; ansi = eight colors, black to white
effects/burn.wgsl    used with `ffs typing burn`
```

An effect is one WGSL function, without loops or bindings:

```wgsl
fn effect(l: Letter) -> vec4<f32> {
    let wobble = sin(l.at.y * 12.0 + l.seed * 6.0) * 0.3 * (1.0 - l.progress);
    return vec4<f32>(l.color, glyph(l, l.at + vec2<f32>(wobble, 0.0)) * l.progress);
}
```

| | |
|---|---|
| `l.at` | pixel position, 0 to 1 inside the glyph |
| `l.size` | glyph size in pixels |
| `l.progress` | 0 gone, 1 settled |
| `l.seed` | random per letter |
| `glyph(l, p)` | coverage of the glyph at `p` |
| `noise(p)` | random, 0 to 1 |

## Settings

Ctrl+, opens the panel. The same settings work from any shell: `ffs typing blur`, `ffs opacity 85`,
`ffs font "Fira Code" 14`, `ffs wallpaper desktop ascii 60`.

`ffs.toml` is in `%APPDATA%\ffs` on Windows, `~/.config/ffs` on Linux and `~/Library/Application Support/ffs` on macOS.
Changes apply when you save it. The defaults:

```toml
theme = "ffs-light"      # or "ffs-dark", "crimson", "espresso", "mint", "glass" and 82 more
input = "bottom"         # or "inline"
scrollback = 10000
padding = 24
background = true
prewarm = true
notifications = true
updates = true
shell_integration = true
suggestions = "ghost"   # keycap, off

[font]
family = ""             # any installed monospace font, or one of ffs: JetBrains Mono, IBM Plex Mono,
                        # Source Code Pro, Fira Mono, DM Mono, Space Mono, Courier Prime, VT323
size = 13
line_height = 1.7

[recording]
format = "gif"          # mp4
folder = ""

[keys]
new-tab = "Ctrl+Alt+T"

[shell]                 # default: PowerShell, or your login shell
program = "C:/Program Files/Git/bin/bash.exe"
args = ["-l", "-i"]
```

## Development

`FFS_TRACE=1` prints timings, `FFS_INSTANCE=name` runs a second ffs next to yours, `FFS_CONFIG=path` uses another
settings file.

## License

GPL-3.0-or-later, see [LICENSE](LICENSE). Themes come from [aniterm](https://github.com/Itshardtofindagoodname/aniterm) and belong to their
authors. Font licenses are in `assets/fonts`. `vendor/wgpu-hal` is wgpu-hal (MIT or Apache-2.0) with one line changed.
