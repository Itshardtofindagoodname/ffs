<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="public/ffs-light.svg">
  <img src="public/ffs.svg" width="96" height="96" alt="The ffs logo, a winking face">
</picture>

# ffs

<sub>An animated terminal for every shell, full-screen programs and agentic environments.</sub>

[Website](https://ffs.devtag.fun) ·
[Download](https://github.com/Itshardtofindagoodname/ffs/releases/latest) ·
[Install](#2-installation-and-build) ·
[Keys](#4-commands-and-default-keys) ·
[Features](#5-features-and-how-they-work) ·
[Settings](#6-settings) ·
[Comparison](#7-comparison-with-other-terminals)

</div>

![A quick look at ffs 5.5.0: commands with their run times, a chart and a photo in the output, a PDF and a source file next to the shell, scrollbars being dragged, one command typed in two panes, a tab that is detached and attached again, and four themes](website/demo.gif)

<sub>Recorded on Windows 11 with ffs 5.5.0, faster than real time.</sub>

## Contents

1. [About](#1-about)
2. [Installation and build](#2-installation-and-build)
3. [What it installs](#3-what-it-installs)
4. [Commands and default keys](#4-commands-and-default-keys)
5. [Features, and how they work](#5-features-and-how-they-work)
6. [Settings](#6-settings)
7. [Comparison with other terminals](#7-comparison-with-other-terminals)

## 1. About

ffs is a terminal emulator for Windows, macOS and Linux, written in Rust and drawn on the GPU. The name stands for
"for fun's sake": a terminal is where many of us spend the day, and it can be pleasant to look at without getting slower
or getting in the way.

What it does differently:

- **Text that moves, but is never late.** Letters glitch, blur or spring in as you type, dissolve as you delete them,
  scramble when Tab completes them. The text itself is on screen at once, the effect only changes how it is drawn. It
  works in every shell and inside vim, htop and the like.
- **Agents can show you things.** `ffs agents on` tells Claude Code, Codex, Gemini CLI and opencode that this
  terminal can show files and web pages. Ask "open the report" and the PDF opens next to the conversation, not in
  another window.
- **Agents can use the web in front of you.** Say "scan these docs" with an address, and the page opens next to the
  conversation. Claude Code, Codex, opencode and every other agent that speaks MCP reads it, clicks and types there, after
  you said yes to the site. See [A browser pane for agents](#a-browser-pane-for-agents).
- **Agents and scripts can use terminals too.** They open a split, run a command there and read what came out, once you
  have agreed. See [Terminals for scripts and agents](#terminals-for-scripts-and-agents).
- **It works with models on your computer.** `ffs local claude` starts Claude Code with a model of Ollama, LM Studio or
  llama.cpp, and nothing leaves the computer. See [Local models](#local-models).
- **Commands are blocks.** Every command has its run time and exit code, can be folded, copied or typed again. You type
  in a box at the bottom, with suggestions from what you ran before.
- **Git without typing it.** The branch is at the top right of the shell. Click it to commit, push, pull, change or
  merge branches and open a pull request. See [Git](#git).
- **Previews next to the shell.** Ctrl+click a file or a web address in the output and it opens beside the shell:
  Markdown, source code, pictures, PDFs, web pages, folders.
- **One shell, several devices.** With [ffs remote](#ffs-remote-your-sessions-on-a-phone-or-another-computer), another
  ffs or an Android phone in the same network works in your live sessions with you. You choose for each device whether
  it may open your files too. No account, no server in between.
- **It records itself.** Ctrl+Shift+M makes a GIF or MP4 straight from the GPU, without a screen recorder, other
  windows or notifications.
- **Sessions go on without a window.** `ffs detach` puts a tab away while its programs keep running, `ffs attach`
  brings it back, as in tmux. See [Sessions](#sessions-that-go-on-without-a-window).
- **Your tabs come back.** After a restart of ffs or the computer, tabs and splits are where they were, and your agents go
  on with their sessions. See [After a restart](#your-tabs-after-a-restart).
- **The same on a server.** `ffs ssh` is your ssh with command blocks, and nothing is installed there. See
  [Servers](#servers-with-ffs-ssh).
- **Pictures and ligatures.** Programs can draw pictures with sixel, kitty or iTerm2, also on Windows, and `->` or `!=`
  become one sign in fonts that have it.
- **For every keyboard, language and reader.** Programs get every key with the kitty keyboard protocol, Hebrew and Arabic
  run from right to left, and screen readers read the output. See [Keys for programs](#keys-for-programs) and
  [Screen readers](#screen-readers-and-right-to-left-text).
- **Printed text stays text.** A file you print cannot pass for a command, send your sign-in to another computer or copy
  behind your back, and an agent asks before it opens a page from the internet. See [Safety](#safety).
- **One key, one window.** `ffs drop-down-key F12` brings a window down from the top of the screen in any program, and
  Ctrl+Shift+X types in all panes of a tab at once. See [Panes and tabs](#panes-and-tabs).
- **Only the terminal, if you like.** `ffs zen on` takes away the title bar, the tabs, the buttons and the space around
  the text. A small notch keeps your pinned folders at hand. See [Zen mode](#zen-mode).
- **Prompts are built in.** 14 themes of Oh My Posh work without installing anything, and you can add more of them. See
  [Prompts](#prompts).
- **It starts fast.** On the computer it was built on, a cold start shows a window in about 160 ms and a new window
  from the background in about 55 ms. See [the comparison](#7-comparison-with-other-terminals).

Why you might like it: you want a terminal that feels alive without plugins or a JavaScript runtime, you work with AI
agents and want their documents and pages where the conversation is, or you record terminals for docs and talks.
It was developed on Windows; on macOS and Linux the automated tests pass and the window opens in CI, but it has seen
less use there. [When another terminal suits you better](#when-another-terminal-suits-you-better) says what else to know.

### New in 7

ffs 7 lets agents and scripts use web pages and terminals in front of you, works with models on your own computer, and starts
faster. It asks before anything of yours is used.

#### Faster than 6

| on the same laptop | 6.3.0 | 7.0.0 | |
|---|---:|---:|---|
| a cold start, until the window shows | 255 ms | **159 ms** | 38 % less |
| 50 MB of output | 0.95 s | **0.60 s** | 37 % less |
| work for the processor during that | 1.19 s | **0.70 s** | 41 % less |
| the program | 41 MB | **32 MB** | 20 % less |
| a new window from the background | 53 ms | 54 ms | the same |
| memory with one shell | 183 MB | 181 MB | the same |

Windows 11, Core i5-11400H, 2 January 2027. The cold starts are the median of 9 that took turns, the output of 3. The
[comparison](#speed) has other terminals, and Alacritty still opens a little sooner.

#### New features, and how to try them

| what | try it |
|---|---|
| [A browser pane for agents](#a-browser-pane-for-agents): they read, click and type in a page next to you | run `ffs agents on`, start your agent again, and say "scan these docs: https://docs.python.org". Or without an agent: `ffs browser open docs.python.org` |
| [Terminals for scripts and agents](#terminals-for-scripts-and-agents) | `ffs new right -- ping localhost`, then `ffs panes` |
| [Local models](#local-models) from Ollama, LM Studio or llama.cpp | with Ollama running: `ffs local`, then `ffs local claude` |
| [A worktree for each agent](#a-worktree-for-each-agent), so they do not write over each other | in a git folder, right-click a tab, "Open with agent", "In a worktree of its own..." |
| [Your tabs after a restart](#your-tabs-after-a-restart), and the agents in them | open some tabs and splits, run `ffs quit`, start ffs |
| [More in the sidebar](#panes-and-tabs): pull request, open ports, the last words of agents | start a server, for example `python -m http.server 8000`, and look below the tab |
| [Command blocks on servers](#servers-with-ffs-ssh) | `ffs ssh` instead of `ssh` |
| [Select with the keyboard](#select-with-the-keyboard) | Ctrl+F10, `V`, `k`, `y` copies two lines |
| [Saved commands](#saved-commands) with blanks to fill in | Ctrl+F9, write `ping {{host}}`, then choose it in Ctrl+Shift+K |
| [Your own words to click](#your-own-words-to-click), like ticket numbers | add `[[links]]` to `ffs.toml` |
| [Pin to top](#pin-to-top) | Ctrl+F11, and again to take it back |

## 2. Installation and build

### Install

Each command downloads the newest release that has files for your system, checks it against the `SHA256SUMS` of the release and installs it.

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

With apt this installs the `.deb` and asks for your password. Elsewhere it puts `ffs` in `~/.local/bin` and adds it to
your apps, with its icon.

You can also download the files yourself from the
[latest release](https://github.com/Itshardtofindagoodname/ffs/releases/latest):

| file | for |
|---|---|
| `ffs-<version>-windows-x64-setup.exe` | Windows 10 and 11, installs for you alone, without admin rights |
| `ffs-<version>-windows-x64.zip` | Windows, nothing installed: `ffs.exe`, `ffs.com`, license and readme |
| `ffs-<version>-macos.dmg` | macOS, one app for Apple silicon and Intel |
| `ffs-<version>-linux-x86_64.deb` | Debian, Ubuntu and others with apt |
| `ffs-<version>-linux-x86_64.AppImage` | any Linux, run it as it is |
| `ffs-<version>-linux-x86_64.tar.gz` | any Linux: the program, its `.desktop` file and icon |
| `ffs-remote-<version>.apk` | an Android phone, 10 or newer, see [ffs remote](#ffs-remote-your-sessions-on-a-phone-or-another-computer) |
| `SHA256SUMS` | the checksums of all of the above |

They are not signed yet, so a browser download gets a warning. On Windows choose "More info", then "Run anyway". On
macOS, allow ffs under System Settings, Privacy & Security.

### Updates

When a newer version is out, ffs says so at the top of the window. Click that, or run `ffs update`. On Windows it
downloads and checks the new version, closes all ffs windows and opens the new one. On macOS and Linux it opens the
download page. Once a day ffs asks GitHub which version is the newest; `ffs updates off` stops that.

### Build from source

```
cargo build --release
```

You need a stable Rust that knows edition 2024 (1.85 or newer). On Windows you also need the MSVC toolchain with the
C++ Build Tools; build from PowerShell, because Git Bash has its own `link`. The build makes two programs:

| program | what it is |
|---|---|
| `ffs` | the terminal, and every `ffs <command>` |
| `ffs-cli` | Windows only, shipped as `ffs.com`. Shells prefer it over `ffs.exe` and wait for it, so the answer of `ffs theme` comes before the next prompt |

Tests and checks, the same as in CI:

```
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
test/smoke.sh target/release/ffs     # opens a real window, drags, splits and detaches tabs, changes a setting, quits
```

The Android app is in `android/` and needs JDK 17 and the Android SDK. Its web pages are in `assets/remote`, inside
of ffs itself:

```
cd android
./gradlew assembleDebug              # app/build/outputs/apk/debug/app-debug.apk
```

The packages come from `packaging/windows/ffs.iss` (Inno Setup), `packaging/macos/package.sh` and
`packaging/linux/package.sh`. A tag `v*` tests, builds and releases Windows, Linux, macOS and Android on GitHub
Actions, each on its own: when Windows passes, Windows is out, whatever the others do. A push to `main` with a new
version in `Cargo.toml` makes that tag by itself, in `.github/workflows/version.yml`. `website/` is a plain folder of files to put at the root of any host, and its
downloads always follow the newest release. Its pages are written by `website-src`: the docs come from this readme and the
themes from `src/theme.rs`, so after a change to either, run `npm ci` once and then `npm run build` in there.
The app of a release is signed with the key in the secrets `ANDROID_KEYSTORE_BASE64`, `ANDROID_KEYSTORE_PASSWORD`,
`ANDROID_KEY_ALIAS` and `ANDROID_KEY_PASSWORD`. Keep that key: phones only take updates that are signed with it.

`FFS_TRACE=1` prints timings, `FFS_INSTANCE=name` runs a second ffs next to yours, `FFS_CONFIG=path` uses another
settings file.

## 3. What it installs

Nothing runs at login unless you turn on `ffs sign-in`, and nothing is installed for other users.

**Windows** (setup.exe)

| what | where |
|---|---|
| `ffs.exe`, `ffs.com`, `ffs.png`, and the console of Windows Terminal, `conpty.dll` and `OpenConsole.exe` | `%LOCALAPPDATA%\Programs\ffs` |
| a Start menu entry | your Start menu |
| that folder on your `PATH` | your user environment, so new terminals know `ffs` |
| "Open in ffs" on folders, the background of folders and drives | your file associations, `HKCU\Software\Classes`. On Windows 11 under "Show more options" |
| the name and icon of its notifications | `HKCU\Software\Classes\AppUserModelId` |

The uninstaller in Settings, Apps closes ffs, turns `ffs default-terminal` off and removes all of the above.

**macOS**: `ffs.app` in `/Applications`, or in `~/Applications` if that is not writable. One binary for both kinds of
Mac, signed ad hoc.

**Linux**: the `.deb` installs `/usr/bin/ffs`, its `.desktop` file, its icon, the `xterm-ffs` terminfo entry and this
readme, and depends on libxkbcommon, libxcursor, libxi and Vulkan or OpenGL. The install script without apt puts
`ffs` in `~/.local/bin`, the `.desktop` file in `~/.local/share/applications` and the icon in
`~/.local/share/icons`.

**What ffs writes while it runs**

| file or folder | in | what |
|---|---|---|
| `ffs.toml` | `%APPDATA%\ffs`, `~/.config/ffs`, `~/Library/Application Support/ffs` | your settings, only once you change one |
| `fonts/`, `packs/`, `prompts/` | next to `ffs.toml` | fonts you added, packs you installed, themes for the prompt you added |
| `claude/` | next to `ffs.toml` | the add-on for Claude Code, once you connect it, see [AI agents](#ai-agents) |
| `history.txt` | `%LOCALAPPDATA%\ffs`, `~/.local/share/ffs`, `~/Library/Application Support/ffs` | the commands you ran, for suggestions |
| `windows.json` | the same folder | which tabs and splits are open, with their folders, shells and agent sessions, to open them again. Not what is in them |
| `ffs.log`, `ffs.old.log`, `crash.txt` | the same folder | what went wrong, up to 1 MB. `ffs log` shows it. Nothing is sent anywhere |
| `shell/` | the same folder | the scripts that mark prompts and commands, see [Command blocks](#command-blocks) |
| `prompt` | the same folder | the name of the prompt that the shells show, only if you chose one |
| `shaders/` | the same folder | compiled programs for the graphics card, for a faster start, Windows only |
| `web/` | the same folder | the cache and cookies of web previews and the browser pane, Windows only |

Recordings go to your videos folder. Your own shell profile is never changed: ffs starts the shell with its script,
and the script loads your profile.

## 4. Commands and default keys

### Commands

These work in any shell, also while ffs is closed, and open windows follow at once.

| command | |
|---|---|
| `ffs` | open a window |
| `ffs <folder>` | open a window in that folder |
| `ffs drop-down` | a window at the top of the screen, or hide it, see [Drop-down window](#a-drop-down-window) |
| `ffs quit` | close everything, also the part in the background |
| `ffs show <file or address>` | look at it next to the shell. `--tab` for a tab of its own, `--close` to close it |
| `ffs detach`, `ffs detach <name>` | this tab goes on without a window, see [Sessions](#sessions-that-go-on-without-a-window) |
| `ffs sessions` | the ones that do |
| `ffs attach`, `ffs attach <name>` | bring one back, by its name or number |
| `ffs end <name>` | stop one |
| `ffs panes` | the terminals that are open, with their numbers, see [Terminals for scripts](#terminals-for-scripts-and-agents) |
| `ffs new [right or down] [folder] [-- command]` | a tab or a split, and what to run in it. `--worktree <branch>` checks out a branch for it |
| `ffs type <pane> <text>`, `ffs press <pane> <key>` | type in one. `--no-enter` leaves the text there |
| `ffs read <pane> [lines]`, `ffs wait <pane>` | what it shows, or wait until its command has ended |
| `ffs close <pane>` | close one |
| `ffs browser open <address>` | a web page next to the shell that scripts and agents can use, then `read`, `click`, `type`, `press`, `scroll`, `wait`, `back` and `close`, see [A browser pane](#a-browser-pane-for-agents) |
| `ffs ssh <server>` | ssh with command blocks, see [Servers](#servers-with-ffs-ssh) |
| `ffs local` | the models on this computer, see [Local models](#local-models) |
| `ffs local claude` | an agent with one of them, also codex, opencode, aider and goose |
| `ffs local ask <words>` | ask one for a command |
| `ffs agents on`, `ffs agents off` | tell Claude Code, Codex, Gemini CLI, opencode and others what ffs can do, or take it back |
| `ffs agent-control ask` | whether scripts and agents may use your terminals: `ask`, `on` or `off` |
| `ffs mcp` | the MCP server that agents start, see [AI agents](#ai-agents) |
| `ffs settings` | list all settings with their values |
| `ffs <setting> <value>` | change one, for example `ffs theme ffs-dark`, `ffs typing particles`, `ffs opacity 85` |
| `ffs <setting>` | show the choices, for example `ffs theme` |
| `ffs font "Fira Code" 14`, `ffs font ~/Downloads/Hack.ttf` | choose a font, or add a font file and use it |
| `ffs wallpaper desktop ascii 60` | a picture behind the text, how to show it, how much shows through |
| `ffs wallpaper night-city`, `ffs wallpaper clip.mp4` | a video or a GIF behind the text |
| `ffs cursor-animation fire` | what plays around the cursor while you type |
| `ffs zen on`, `ffs zen off` | only the terminal, see [Zen mode](#zen-mode) |
| `ffs pin-to-top on`, `ffs pin-to-top off` | ffs stays in front of the windows of other programs. On Linux not with Wayland, which leaves that to the desktop |
| `ffs notch bottom-middle`, `ffs notch off` | where the pinned folders are in zen mode |
| `ffs notch-size 80` | how large the notch and its icons are, in percent from 60 to 200 |
| `ffs restore all` | what opens again after a restart: `all`, only the `tabs`, or `off` |
| `ffs sidebar-info off` | no pull requests, ports and last words in the sidebar |
| `ffs window here`, `ffs window auto` | new windows always open with the size and place this one has now, or where the system puts them |
| `ffs prompt`, `ffs prompt agnoster` | list the prompts, choose one, see [Prompts](#prompts) |
| `ffs prompt add <file or address> [name]` | add a theme of Oh My Posh. `ffs prompt remove <name>` removes it |
| `ffs input-look line` | the input box as a line across the whole pane |
| `ffs welcome off` | no logo and keys in an empty terminal |
| `ffs start-folder ~/code`, `ffs start-folder home` | the folder new terminals open in |
| `ffs input-width 60`, `ffs letter-spacing -1` | the width of the input box in percent, the space between letters in pixels |
| `ffs shell`, `ffs shell git-bash` | list the shells, choose the one for new tabs |
| `ffs default-terminal on` | open console programs and scripts in ffs, Windows 11 |
| `ffs add <url or zip>` | install a pack of themes and effects |
| `ffs packs`, `ffs remove <pack>` | list and remove packs |
| `ffs remote on`, `ffs remote off` | let phones and other computers connect, or stop it and disconnect them, see [ffs remote](#ffs-remote-your-sessions-on-a-phone-or-another-computer) |
| `ffs remote` | whether it is on, and the paired devices with what they may do |
| `ffs remote pair` | a new code to pair a phone or computer with |
| `ffs remote files on <device>`, `ffs remote files off <device>` | let a paired device open your files, or stop it |
| `ffs remote remove <device>` | a device that may no longer connect |
| `ffs remote join <code>`, `ffs remote join <computer>` | open a session of another computer in a tab |
| `ffs remote get <computer> <file>` | copy a file from there, if it allows that |
| `ffs remote port <computer> <port>` | open its `localhost` port here |
| `ffs remote leave <computer>` | forget that computer |
| `ffs update` | install the newest ffs |
| `ffs log` | what went wrong lately, and where the files for a bug report are |
| `ffs why-slow` | find the slow lines in your shell profile |

### Keys

On macOS, Cmd takes the place of Ctrl+Shift.

| keys | |
|---|---|
| Ctrl+Shift+K | command palette, with every command below |
| Ctrl+, | settings |
| Ctrl+Shift+B | open or close the sidebar with the tabs |
| Ctrl+Space | the dropdown of recent commands and files |
| Right or End | take the grey suggestion |
| Ctrl+Shift+M | start or stop recording |
| Ctrl+T | new tab in the default terminal location, on macOS Cmd+T |
| Alt+T | new tab with the same shell and folder as this one, on macOS Shift+Cmd+T |
| Ctrl+Shift+N | new window |
| Ctrl+Shift+G | the git menu |
| Ctrl+Shift+Y, or the arrow next to + | new tab with another shell |
| Ctrl+Tab, Ctrl+Shift+Tab | next tab, previous tab |
| Ctrl+\` | all tabs at once, small. The arrows, Tab and Enter choose one, or a click, and Esc goes back |
| Ctrl+Alt+1 to Ctrl+Alt+6 | open the first to the sixth pinned folder, also on macOS |
| Ctrl+Shift+Q | zen mode, and back. On macOS Shift+Cmd+Z |
| Ctrl+F11 | pin to top: ffs stays in front of other windows, and back |
| Ctrl+Shift+I | pin this tab or the agent in it, or unpin it |
| Ctrl+Shift+W | close the pane, preview or tab |
| Ctrl+Shift+D, Ctrl+Shift+S | split to the right, split down |
| Ctrl+Shift+X | type in all panes of this tab, or only one |
| Ctrl+Shift+J, Ctrl+Shift+Z | next pane, show only this pane (and all again) |
| Ctrl+Shift+H, Ctrl+Shift+U | detach this tab, attach a detached session |
| Ctrl+Shift+F | search the output |
| Ctrl+F10 | select with the keys, see [Select with the keyboard](#select-with-the-keyboard) |
| Ctrl+F9 | save a command, see [Saved commands](#saved-commands) |
| Ctrl+F8 | ask a local model for a command |
| Ctrl+Shift+L | list the links and files on the screen |
| Ctrl+Shift+P | move the preview to a tab, or back |
| Ctrl+Shift+A | what the AI agent in this pane changed |
| Ctrl+Shift+O | copy the output of the command |
| Ctrl+Shift+E | fold the output of the command |
| Ctrl+Shift+R | type the command again |
| Ctrl+Shift+C, Ctrl+Shift+V | copy, paste |
| Ctrl+C | copy when text is selected, otherwise it stops the program as usual. On macOS it always stops |
| Ctrl+V | paste, on Windows |
| right click | a menu for the tab, the pin or the pane, with copy, paste, close, git and your agents |
| Ctrl+Plus, Ctrl+Minus, Ctrl+0 | text size |
| Shift+PageUp, Shift+PageDown | scroll |
| Shift+wheel, Left, Right | scroll a preview sideways |
| Ctrl+click, Ctrl+Shift+click | open a link or file next to the shell, or outside of ffs |

Shift selects text in programs that use the mouse, and Shift+right click opens the menu there. Ctrl+T does not reach
the shell; to give it back, for example to fzf, write `new-default-tab = "Ctrl+Alt+T"` under `[keys]`. The same goes for
Alt+T, which Claude Code uses to turn thinking on and off: `new-tab = "Ctrl+Shift+T"`. Any of these can be changed under `[keys]` in `ffs.toml`, by the
names of the command palette: `new-tab = "Ctrl+Alt+N"`, `record = "F9"`.

### Select with the keyboard

Ctrl+F10 puts a cursor into the output that moves as in vi, without a mouse. What is typed then does not reach the shell.

| keys | |
|---|---|
| `h` `j` `k` `l`, arrows | one letter or line |
| `w` `b` `e`, `W` `B` `E` | words |
| `0` `^` `$` | start and end of the line |
| `g` `G`, `H` `M` `L` | everything, and the screen |
| `{` `}`, `%` | paragraphs, the other bracket |
| Ctrl+`u` Ctrl+`d`, Ctrl+`b` Ctrl+`f` | half a page, a page |
| `v`, `V`, Ctrl+`v` | select letters, lines, a block |
| `y`, Enter | copy and leave. Without a selection it is the whole line |
| `/`, `n`, `N` | search, older and newer matches |
| Esc, `q` | take the selection away, leave |

### Keys for programs

ffs speaks the [kitty keyboard protocol](https://sw.kovidgoyal.net/kitty/keyboard-protocol/). A program that asks for it can
tell Shift+Enter from Enter, Ctrl+I from Tab and Esc from the start of another key, and hears when a key is let go.
Neovim, Helix and fish 4 ask by themselves. Programs that do not ask get the keys as before.

### Pasting

Shells that know bracketed paste, like PowerShell 7, bash, zsh and fish, get pasted text as one piece and wait for Enter.
Others, like the Command Prompt, run each line as it arrives. There ffs asks first and shows the first line.
`ffs paste-warning off` stops the question.

A program can copy to the clipboard too, as Neovim and tmux do over ssh. Only the one you are in can, and ffs says how
many characters it copied. `ffs program-copy off` keeps programs out of the clipboard.

## 5. Features, and how they work

### Animations

![Commands typed into ffs with a grey suggestion from the history](docs/images/ghost.png)

Every key you type, delete, complete or bring back from the history can have an effect, and there are 23 to choose
from: glitch, blink, particles, blur, spring, tracking, dissolve, erase, accelerate, scramble, typeout, snap, wipe,
fade, drop, rise, slide, zoom, wave, bounce, neon, matrix, or none. `ffs typing` lists the ones for typing, and the
same goes for `backspace`, `completion` and `history`.

```toml
[animations]
enabled = true          # follows the system setting by default
speed = 1.0             # 0.25 to 4
typing = "glitch"
backspace = "dissolve"
completion = "scramble"
history = "wipe"
submit = true           # fade the command on Enter
reveal = true           # fade in output
power = true            # sparks and cursor trail
```

**How it works.** ffs runs the terminal emulation of [alacritty_terminal](https://crates.io/crates/alacritty_terminal)
and draws everything itself with [wgpu](https://wgpu.rs): DirectX 12 on Windows, Metal on macOS, Vulkan or OpenGL on
Linux. Glyphs are rasterized once with [swash](https://crates.io/crates/swash) into an atlas on the GPU. Each frame,
every letter is one quad, and the shader gets its place, its color, a random seed and its progress from 0 (just
typed) to 1 (settled). An effect is a function of those, so a letter can be blurred, shifted, cut into slices or
turned into dust without the grid ever being wrong: what is in the cell is the real text, only its drawing changes.
That is why effects work in vim too, and why copying and searching always see the plain text. ffs draws a frame only
when something changed or moves. Animations follow the system setting for reduced motion unless you turn them on.

### Command blocks

![Two commands in ffs, each with its run time](docs/images/blocks.png)

Every command shows its run time and its exit code, and has a bar next to it.

| keys | |
|---|---|
| Ctrl+Shift+O | copy its output |
| Ctrl+Shift+E, or click the bar next to it | fold its output |
| Ctrl+Shift+R | type it again |

When ffs is in the background, it notifies you when a command that ran for 10 seconds ends, and when a program asks
for attention.

**How it works.** ffs starts PowerShell, bash 4.4 or newer, zsh and fish with a small script of its own, which loads
your profile and then marks where each prompt, command and output starts. The marks travel inside the terminal output
as hyperlinks that only ffs reads, so they survive scrolling, resizing and full-screen programs. This works with
oh-my-posh, starship and the like.

The shell, folder and branch are at the top, commands and their output in the middle, and you type in the box at the
bottom. Full-screen programs like vim get the whole pane. This layout hides your shell's own prompt too.
`ffs input inline` brings it back, and you type after it as usual. Command Prompt, Nushell, WSL and shells not listed
above always work that way, without blocks.

The box is as wide as the pane, or a part of it: `ffs input-width 60` makes it 60 percent, in the middle. It grows with
the command up to 12 lines, `ffs input-lines 4` changes that. Longer ones scroll with the mouse wheel over the box.
`ffs input-look line` leaves only a line above it, from one edge of the pane to the other. What stands before the command
can be changed too, see [Prompts](#prompts).

### Prompts

`ffs prompt` chooses what stands before a command, in the box at the bottom and also with `ffs input inline`. `arrow` is
the default, `nothing` shows nothing and `folder` the current folder. If the prompt says where you are, the line at the
top of the pane does not repeat it.

These themes come from [Oh My Posh](https://ohmyposh.dev) and are part of ffs, there is nothing to install for them:
agnoster, atomic, catppuccin-mocha, dracula, gruvbox, half-life, night-owl, paradox, powerlevel10k-rainbow, pure,
robbyrussell, spaceship, star and tokyonight-storm. Some of them began in [Oh My Zsh](https://ohmyz.sh) and other
projects for zsh.

You can add more from [their repository](https://github.com/JanDeDobbeleer/oh-my-posh/tree/main/themes): "Add a theme" on
the Text page of the settings takes a `.json` file or its address and a name of your own. In the shell:

```sh
ffs prompt add https://github.com/JanDeDobbeleer/oh-my-posh/blob/main/themes/amro.omp.json mine
ffs prompt mine
```

ffs draws the themes itself and does not run Oh My Posh. It knows the user, the computer, the shell, the folder, the
branch, the run time, the exit code, the date and the time. Parts that ask other programs, like the version of Node or the
number of changed files, are left out, and themes in YAML or TOML do not work. With `ffs input inline` the themes work in
PowerShell, bash, zsh and fish. To use the real Oh My Posh or Starship, set up in your profile as usual, keep `arrow` and
choose `ffs input inline`.

### Git

![The git menu of a branch, and the dialog for a commit](docs/images/git.png)

The branch is at the top right of each pane whose folder is a git repository. A click on it, a right click in the pane
or Ctrl+Shift+G opens the menu:

| | |
|---|---|
| Commit changes | a dialog with the message, a description and the files to include. It can also add to the last commit |
| Push, pull, look for new changes | with changes that are not committed, Push opens the dialog first |
| Change branch, see active branches | a list to search, the newest first. From there a branch can be merged, renamed or deleted |
| New branch | from the branch in use, or another one from the list |
| Merge a branch into this one | a merge with conflicts says how many files have one, and can be stopped |
| Make a pull request | into a branch from the list, with the [GitHub CLI](https://cli.github.com) if you have it, otherwise the page for it opens in the browser |
| Show the changes, show the history | next to the shell |
| Stash, undo the last commit, discard | discarding asks first |

Every list of branches has a button that asks the server for new ones, also F5, so a branch that you made in the
browser or that somebody else pushed is there without a `git fetch`.

In a folder without git, the menu offers to start a repository. None of this goes through an agent, so a commit or a
push costs no tokens.

**How it works.** ffs runs the `git` on your computer, with your name, your keys and your hooks. It cannot answer a
question for a password: if a remote needs one, sign in to it once in the shell.

### Suggestions and the dropdown of recent commands

![The dropdown of recent commands: git commands from the history of this folder](docs/images/dropdown.png)

While you type, ffs completes the command in grey from what you ran before; Right or End takes it. Ctrl+Space opens a
dropdown of recent commands that contain what you typed, and of files once you type a path. Up and Down choose,
Enter puts it in the box, Esc closes it. Commands that start with what you typed come first, then those that contain
it, and those you ran in this folder come before those from elsewhere. A slow folder, for example on a network drive,
does not hold up your typing: its files are added to the list when they are there.

**How it works.** The history is `history.txt` in the data folder, with the folder of each command, plus the
histories of PowerShell, bash, zsh and fish, which ffs reads but never writes. Commands that start with a space or
contain words like `password`, `token` or `secret` are not kept. bash hides the leading space from ffs. ffs stays
out of the way when the shell suggests commands on its own.

#### Saved commands

Commands you need again, but not often enough to remember, can be kept with blanks to fill in. Ctrl+F9 saves one and starts
with the last command you ran. They are in the command palette, Ctrl+Shift+K. Choose one, fill in the blanks, and it is
typed for you. It does not run until you press Enter.

```toml
[[commands]]
name = "Follow the log of a service"
command = "journalctl -u {{service}} -n {{lines=100}} -f"
```

`{{lines=100}}` is a blank that says 100 until you write something else.

### AI agents

A right click on a tab, a pin or a pane has "Open with agent", which lists the agents that are installed: Claude Code,
Codex, Gemini CLI, opencode, GitHub Copilot, Cursor, Aider, Amp, Goose, Qwen Code and more. A click starts one in that
folder, in a tab of its own. "Go on with an old session" lists what Claude Code, Codex, Gemini CLI, opencode and
Copilot have saved for the folder, and "Pin an agent or a session" keeps one [above the tabs](#pins).

![Claude Code changed two files, one line for each in the conversation and the diff next to it](docs/images/agent-diff.png)

![Claude Code in ffs has opened report.pdf next to the conversation](docs/images/agent-pdf.png)

**What an agent changes opens next to it**, as a diff that grows while it works: each file, with the lines that are new
in green and the ones that are gone in red. This works with every agent of the list above and needs no setup. Close it
and it stays closed for that run; Ctrl+Shift+A brings it back. The page Agents in the settings turns all of this
on or off, and it is on by default.

**How it works.** ffs sees that an agent starts in a pane, remembers the state of the folder, with git if it is a
repository, and watches the files. So it shows what changes in the folder while the agent runs, also when you change it
yourself. Files that git ignores are left out. It needs the shell integration, and does not follow an agent that runs
in your home folder or at the root of a drive. The agent still prints in the conversation what it prints elsewhere.

The page Agents lists the agents on this computer. Connect adds ffs to one of them, Connect all to every one, and a click
on Connected takes it back. `ffs agents on` does the same as Connect all. This works with Claude Code, Codex, Gemini CLI,
opencode, GitHub Copilot, Cursor, Antigravity, Amp, Auggie, Droid, Kimi, Kiro and Qwen Code. From their next start they
know that this terminal can show files and web pages, so "open the report", "show me the page you just made" or "open
localhost:3000" opens it right next to the conversation. The preview follows changes of the file, so a page an agent is
writing updates as it writes. `ffs agents off` takes it back.

Before an agent opens a page that is not on this computer, ffs shows the address and asks. An address can carry text out,
and an agent can be talked into that by something it reads. Say yes once and it may open pages of that host until ffs ends.

**The conversation stays text.** ffs also asks connected agents not to print code. Instead they say something like
"Updating src/app.js, check the ffs sidebar", and the change is in the diff next to them. Ctrl+click (Cmd+click on macOS)
the name to open the whole file there, or ask for the code and the agent prints it. It is a request, so how strictly an
agent follows it is up to the agent.

Claude Code also prints a diff after each edit by itself. When you connect it, ffs installs a small add-on for it that
draws one line instead, like "Edit src/app.js +3 −1", and does the same for commands that worked. Only what is drawn
changes: the model reads the same as before, so it costs no tokens. Questions for permission still show everything, so do errors, and
Ctrl+O in Claude Code shows it all. It needs Claude Code 2.1.287, does nothing in other terminals, and goes away with
`ffs agents off`. Connected already with an older ffs? Run `ffs agents on` once more.

For any other agent, add the MCP server `ffs mcp`, or write into its instructions: *Run `ffs show <file or address>`
to show the user a document, a picture or a web page. Do not print code, name the file you change instead.*

**How it works.** Claude Code, Codex, Gemini CLI and opencode have a command `mcp add`, which ffs runs to register
`ffs mcp` for your user. For the others it adds the server to their settings file and leaves everything else in there.
`ffs mcp` speaks the Model Context Protocol on stdin and stdout and offers `show_preview` and `close_preview`, and the
tools for [web pages](#a-browser-pane-for-agents) and [terminals](#terminals-for-scripts-and-agents). Each shell ffs starts gets the variable `FFS_SESSION`, the agent passes it on to the server it
starts, and the server hands the request to the running ffs, which opens the preview next to exactly that pane. With
`show_preview` the agent only learns that you see the file, never its content. Outside ffs the server offers no tools, so the agent
is not told about something it cannot use.

opencode 2 is different: one server in the background starts `ffs mcp` for all terminals, so it cannot tell which pane
asked. Its previews open next to the opencode that runs in ffs, the one in use if there are more, and it is offered the
tools outside ffs too.

#### A worktree for each agent

Two agents in one folder write over each other. "In a worktree of its own..." in the menu of the agents asks for a branch,
checks it out in a folder next to the repository and starts the agent there. The git menu has "New worktree..." for a
plain shell, and `ffs new --worktree fix-login -- claude` does it from a script.

The folder is `<repository>-worktrees/<branch>`. "Remove this worktree..." in the git menu takes it away again when nothing
in it is uncommitted, and the branch stays.

### A browser pane for agents

Tell your agent "scan these docs: https://docs.example.com", and the page opens next to the conversation. The agent
reads it, follows links, clicks buttons, types into fields and chooses from lists, and you watch it do so. It is a real
browser, so pages that are made by JavaScript work, and you can take over with the mouse at any time.

This works with every agent that speaks MCP: run `ffs agents on` once, and start the agent again. An agent without MCP,
or a script, uses the same as commands:

```sh
ffs browser open https://docs.example.com
ffs browser click 12               # the numbers stand in what it read, or use the name: click "Next"
ffs browser type 3 "rate limits"
ffs browser press Enter
ffs browser wait "results"
ffs browser read
```

- **You are asked once for each site**, before the agent sees anything of it. The answer counts until ffs ends. Pages on
  this computer, like `localhost:3000`, need no question. A link to another site asks again.
- **It uses the browser pane of ffs, not your browser.** What you are signed in to in Chrome or Edge is not there. If you
  sign in to a site in the pane, an agent that you allow on that site acts as you.
- **Passwords are not read.** The agent sees that a field for one is filled in, not what is in it.
- **A page is marked as the words of somebody else**, so that an agent does not take what it reads there for your orders. That
  helps, but it is no guarantee. Allow sites that you trust.

`ffs agent-control off` turns this off, together with the use of terminals. On Linux there is no browser pane, because
there is no web view that every system has. Agents get the page as text, not as a picture.

**How it works.** The server `ffs mcp` has the tools `browser_open`, `browser_read`, `browser_click`, `browser_type`,
`browser_press`, `browser_scroll`, `browser_wait` and `browser_back`. ffs reads the page inside its web view, writes it
down as text and gives a number to everything that can be used. There is no port and no debugging protocol that another
program could connect to.

### Terminals for scripts and agents

A script, or an agent, can open terminals in ffs, type in them and read them. So an agent starts the server in a split
where you see it, and looks at its output when something fails.

```sh
ffs new right -- npm run dev       # says the number of the new pane
ffs panes                          # all of them, with their folders and what runs
ffs type 4 "git status"
ffs press 4 Ctrl+C
ffs wait 4                         # until its command has ended
ffs read 4 40                      # its last 40 lines
ffs close 4
```

Agents have the same as tools: `terminal_list`, `terminal_open`, `terminal_type`, `terminal_read` and `terminal_close`.

What is typed runs as you, so **ffs asks the first time a pane wants this**, and the answer counts for that pane until ffs
ends. `ffs agent-control on` never asks, and `off` never allows it. With `on`, every program you start can type in your other terminals.

### Local models

ffs works with models on your own computer, from [Ollama](https://ollama.com), LM Studio, llama.cpp or any other server that
speaks the language of OpenAI.

```sh
ffs local                          # which models there are
ffs local use qwen3                # the one to take from now on
ffs local claude                   # also codex, opencode, aider, goose
ffs local opencode --model gemma3
ffs local ask find files over 1 GB here
ffs local at http://127.0.0.1:1234 # LM Studio. Ollama is found by itself
```

"With a local model..." is in the menu of the agents too. Ctrl+F8 asks the model for a command: say what you want to do, and
the answer is typed for you, but it does not run. Read it first, small models are often wrong.

**How it works.** ffs starts the agent with the address and the name of the model in its environment, and changes none
of its settings, so `claude` without `ffs local` is the same as ever. Claude Code needs Ollama 0.14 or newer, which speaks
its language. Agents need a model that can use tools and has a large context, and very small ones do not get far. ffs
downloads no models.

### Servers with ffs ssh

`ffs ssh me@example.com` is your own ssh, with your keys and your `~/.ssh/config`. The difference is that bash, zsh or fish on the
other side has command blocks: run times, exit codes, folding, and the box at the bottom. Any other shell starts as it
always does.

**How it works.** The script for the shell travels with the command that ssh runs, and stays in the memory of the server.
No file is written there, and its settings are not touched. The server gets a key of its own for its marks, which is worth
nothing after you leave. Its commands do not go into your history, and the files it names are not opened here.
`ffs ssh me@example.com uptime`, port forwarding with `-N` and the like are plain ssh.

### Previews of files and web pages

Ctrl+click (Cmd+click on macOS) a web address or a file name in the output, and it opens next to the shell. Names like
`src/app.rs:120` go to that line. Ctrl+Shift+click opens it outside of ffs: in the browser, or the program for that
kind of document. `ffs show notes.md` and `ffs show http://localhost:3000` do the same from any shell or script, and
Ctrl+Shift+L lists everything on the screen that can be opened.

| what | how |
|---|---|
| Markdown, text, source code, folders | in the colors and font of the terminal, with working links |
| PNG, JPEG, GIF, WebP, BMP, ICO | Ctrl+wheel zooms |
| PDF, HTML, SVG, audio, video, web pages | in a web view, on Windows and macOS. Linux opens them in your own programs |

![A long source file next to the shell, with a scrollbar at the right and one at the bottom](docs/images/scrollbars.png)

Code is not wrapped. Files, pictures you zoomed into, web pages and PDFs have a scrollbar at the right and one at the
bottom, which you can drag to get anywhere fast. A click next to the handle jumps there.

A preview follows changes of its file. Drag the line next to it to change its width. Its buttons go back, reload,
open the page outside, move it to a tab of its own and close it. On Windows, web pages and the PDF viewer follow the
theme of ffs, light or dark.

**How it works.** Markdown, text and folders are laid out by ffs itself in the terminal's font. Web pages use the
system's web view: WebView2 on Windows, WKWebView on macOS. Pages cannot use the camera, the microphone or your
location, cannot download files and cannot start programs. Pictures from the web are not loaded in Markdown files, so
a document cannot tell anyone that you read it.

#### Your own words to click

Ticket numbers, commits or anything else that has a page can be made a link, with a regular expression in `ffs.toml`:

```toml
[[links]]
pattern = "PROJ-[0-9]+"
address = "https://example.com/browse/$0"
```

`$0` is what was found, and `$1` to `$9` are its groups. The site itself has to be written out, so that printed text cannot
choose where a click leads.

### Panes and tabs

The tabs are in the sidebar, each with its folder and branch. Ctrl+Shift+B, or the button above them, closes it and
opens it again; while it is closed, the tabs are in a row. `ffs tabs bottom/right` puts that row at the bottom and the
sidebar at the right, and there are `top/left`, `top/right` and `bottom/left`. A narrow window shows only the row.

Below its folder, a tab says more when there is more: the pull request of its branch and whether its checks passed, the
ports that are open, like `:3000`, and the last words of its agent. So you see which of five agents waits for you. Pull
requests come from the [GitHub CLI](https://cli.github.com), if you are signed in there. `ffs sidebar-info off` leaves it out.

![Two panes side by side, a server log on the right](docs/images/panes.png)

Split as often as you like, and drag the lines between the panes to resize them. Ctrl+Shift+Z shows only the pane in
use and brings the others back. The X at the top of a pane closes only that one. Drag things where you want them; a
mark shows where they will go, and Esc cancels.

| drag | to | |
|---|---|---|
| a tab | a side of a pane | puts it next to that pane, to the left, right, above or below |
| a tab | the edge of the window | puts it next to all the panes together |
| the top line of a pane | a side of another pane, or the edge | moves the pane |
| the top line of a pane | the tabs | gives it a tab of its own |
| a tab | between other tabs | changes the order |

![The same command typed in two panes at once, both say so at their top](docs/images/together.png)

Ctrl+Shift+X types in all panes of the tab at once, for example on three servers. Each pane says so at its top until you
turn it off with the same keys. Pasting goes to all of them too.

A tab brings all its panes with it and they stay a group. So put B below A, then drag C to the right edge: A and B
share the left side, C has the right one.

A right click on a tab opens a menu to copy it, pin it, close it or close the others.

Ctrl+\` shows all tabs at once, small, to choose one with the arrows and Enter or with a click.

#### Windows that always open in the same place

Put a window where you want it, give it the size you like, and run `ffs window here` in it, or choose Here under General
in the settings. Every new window opens exactly like that, also after a restart. `ffs window 1240x780+100+50` sets the
size and place in pixels, and `ffs window auto` leaves it to the system again. If the screen it was on is gone, only the
size stays. On Wayland, programs cannot choose their place, so there too it is only the size.

#### Pin to top

`ffs pin-to-top on`, or Ctrl+F11, keeps ffs in front of the windows of all other programs, for example next to a video or a
browser. The same key takes it back. On Wayland the desktop decides that, so it has no effect there.

#### A drop-down window

`ffs drop-down-key F12` opens a window at the top of the screen from any program, and hides it again. Ctrl+\`, Alt+\` and
Alt+Space are in the settings, and other combinations work too. Its tabs go on while it is hidden, and
`ffs drop-down-height 40` makes it lower. On Wayland, programs cannot take a key for themselves: there, let your desktop
run `ffs drop-down` with the key you like.

#### Pins

Folders you go to often can stay above the tabs, up to six of them, three in a row. A click goes to the tab of that
folder, or opens one. Pin the folder of a tab with the pin that appears when the mouse is over it, with Ctrl+Shift+I
or from the command palette. The Tabs page of the settings shows all six places: click an empty one to choose a
folder, the x takes a pin away. Click a pin there to show an icon instead of its first letter, or to change its
folder. Ctrl+Alt+1 opens the first pin, Ctrl+Alt+2 the second. A right click on a pin closes its terminal, removes the pin, or both. In `ffs.toml` they are `pins`.

An agent can be pinned too, as a new session or an old one. While it runs, pin its tab like any other: the pin goes on
with that session, also after a restart. Or right-click, choose "Open with agent" and then "Pin an agent or a session".

### Zen mode

`ffs zen on` or Ctrl+Shift+Q shows only the terminal: no title bar, no tabs, no buttons and no space around it. The input
is a line at the very bottom. The same keys bring everything back.

![Zen mode with a wallpaper, four pinned folders in the notch and dots for the tabs](docs/images/zen.png)

The notch at the edge has your pinned folders. `ffs notch` puts it at `top-left`, `top-middle`, `top-right`,
`bottom-left`, `bottom-middle` or `bottom-right`, and `ffs notch off` hides it. `ffs notch-size 80` makes it and its
icons smaller, `ffs notch-size 150` larger. With more than one tab open, dots at the
right edge show which one you are in, and a click on a dot goes to that tab. The space beside the text is `padding`, which can be 0.

To move the window, use the keys of your desktop, like Super and the mouse on Linux or the Windows key and an arrow.
`ffs welcome off` hides the logo and the keys in an empty terminal, in zen mode and without it.

### Sessions that go on without a window

![Choosing a detached session with two panes to attach it again](docs/images/sessions.png)

ffs has the part of tmux that people miss most, built in. Ctrl+Shift+H, or `ffs detach build` in the shell, takes the
tab out of its window. All its panes keep running in the background, also when no window is open. `ffs sessions` lists
them with what they do, and `ffs attach build` or Ctrl+Shift+U brings one back with its output, its splits and its
running programs. `ffs end build` stops one.

`ffs keep-sessions on` does it for every tab when you close a window. Paired phones and computers see detached sessions
too, so a build you detached at the desk can be watched from the sofa. A command that ends after a while tells you with
a notification.

Used to tmux? `ffs tmux-keys on` gives you Ctrl+B and then:

| key | | key | |
|---|---|---|---|
| `d` | detach | `s` | choose a session |
| `%` | split to the right | `"` | split down |
| `o`, arrows | another pane | `z` | only this pane, and all again |
| `c` | new tab | `n`, `p`, `1` to `9` | another tab |
| `x` | close | `[`, `]` | select with the keys, paste |

Ctrl+B twice sends it to the program.

**How it works.** All windows of ffs belong to one process in the background, which holds the shells. A detached tab is
one that no window shows. So sessions end with `ffs quit`, or when the computer restarts.

#### Your tabs after a restart

When ffs or the computer starts again, your windows open with the same tabs, splits, folders and previews. Claude Code, Codex,
opencode and the other agents whose [old sessions](#ai-agents) ffs can list go on with the session they were in.

Other programs are not started again, because ffs cannot know whether that is safe: a tab where a deployment ran opens with a
shell in its folder. The old output is gone, detached sessions too, and agents with a [local model](#local-models) start as a
shell. `ffs restore tabs` leaves the agents out, and `ffs restore off` starts with an empty window.

### Pictures from programs

![A bar chart and a photo in the output of two commands, drawn with sixel and the kitty protocol](docs/images/pictures.png)

Programs such as `chafa`, `timg`, `yazi` or matplotlib can draw pictures into the terminal. ffs understands the three ways they
do it, sixel, the kitty graphics protocol and the inline images of iTerm2, so most programs find one by themselves. Pictures
scroll with the text, survive a change of the window size and are cut where text covers them.

**How it works.** ffs decodes the picture, reserves the cells it covers and draws it there on the GPU. It keeps up to
128 MB of them for each shell and forgets the oldest first. The console that comes with Windows swallows sixel and kitty pictures, so
ffs brings the newer one from Windows Terminal. Of the kitty protocol, animations, pictures by file name and Unicode
placeholders are missing.

### ffs remote, your sessions on a phone or another computer

The app shows the live sessions of your computer on your phone, in the same Wi-Fi: watch an agent, answer it, start
another one, browse folders, open photos, PDFs, videos and documents, and look at pages on `localhost`. There is no
account and no server, the phone talks to your computer directly, also while the internet is down.

1. Install `ffs-remote-<version>.apk` from the
   [latest release](https://github.com/Itshardtofindagoodname/ffs/releases/latest) on the phone. Android asks whether
   your browser may install apps.
2. On the computer, run `ffs remote on`, or turn on "Let devices connect" in the settings, under Devices. If Windows
   asks whether ffs may use the network, allow it.
3. In the app, tap "Pair a computer" and scan the code. It works once and for five minutes.
4. ffs asks whether the phone may connect. Compare the number with the one on the phone and choose Allow.

After that the phone finds the computer by itself, also when its address changes.

#### Work together from another ffs

Another ffs, 3.1 or newer, in the same network can open your session as a tab, and you both type in it.

1. On your computer, turn on "Let devices connect" in the settings, under Devices. Choose "Show a code", then "Copy
   code", and send it to the other person.
2. There, copy the code and choose "Paste its code" on the same page, or run `ffs remote join <code>`.
3. Both computers show a number. If it is the same, choose Allow.

Later, `ffs remote join <computer>` or Join on that page opens a session again, without a code. If there are several,
ffs asks which. The session takes the size that fits both windows, and the head of the pane says who is with you.
Closing the tab there does not end your shell.

#### What a device may do

The Devices page lists every paired phone and computer with its access: terminal and servers, or files as well. The
file icon next to a device turns its access to files on and off, and off works at once. A new device starts without
it; phones that you paired before 3.1 keep it.

> **A paired device can do anything on the computer that you can.** It types in your shells and starts programs as you.
> The file switch closes the file browser, previews and downloads, but a command typed in the shell can still read a
> file. Only pair devices of people you trust, and run `ffs remote remove <device>` when one is lost.

#### On the phone

| | |
|---|---|
| Sessions | every tab and pane, with its folder and whether something runs. A pinned folder is one tap away in "New session" |
| Terminal | Esc, Tab, Ctrl, arrows, Enter and paste above the keyboard. Drag to scroll, hold to select and copy, two fingers for the size of the text |
| Files, once allowed | photos, Markdown, text, source code, PDF, video and HTML. Word files and others go to an app on the phone |
| Localhost | a port of the computer, opened on the phone at the same number, with live reload. Only the ports you open, until you close them. While one is open, other apps on the phone can reach it too |
| Documents of agents | a document, picture or page that any agent writes, or shows with `ffs show`, is offered on the phone if that session is open there. Opening it needs access to files |

A session that is open in a window keeps the size of that window, and the phone shows a part of it: drag to see the rest,
or pinch to make the text smaller or larger. "Fit to phone" wraps it for the phone instead, on both screens, until you
choose "Full size", leave the session or type at the computer. A detached session takes the size of the phone. Leaving
the app or losing the Wi-Fi never ends a session.

**The computer has to be awake.** While remote access is on, ffs keeps it from falling asleep on its own and stays in
the background when you close its windows. Closing the lid, choosing Sleep or shutting down still ends the
connection. `ffs sign-in on` starts ffs in the background when you sign in, so the phone finds it after a restart.

**If the phone does not find it:**

- Both have to be in the same network. Guest networks and those of offices and hotels often keep devices apart; then
  only another network helps, for example the hotspot of the phone.
- Windows asks once whether ffs may use the network. If you said no, allow ffs in Windows Security, Firewall &
  network protection, Allow an app through firewall.
- Some networks block only the search. Tap the three dots next to the computer in the app and type its address, which
  `ffs remote` shows.

**How it works.** It is off by default, and then no port is open. When it is on, ffs listens on port 47333, or the
next free one, and announces itself with mDNS. Every connection is TLS 1.3 with a certificate on both sides: the code
you scan holds the fingerprint of the computer's certificate, and the phone keeps its own key in the Android Keystore.
Neither side accepts any other, so an address or a name proves nothing. A phone that is not paired can only ask to be,
with a code, and five wrong ones make the code useless. The key of the computer is in the `remote` folder next to
`history.txt`, readable only by you. The app shows pages that ffs serves; the names, files and output in them are
handled as text, and an HTML file runs in a sandbox of its own.

### Safety

Text in a terminal can come from anywhere: a log, a web server, a file you only wanted to read. ffs treats it as text.

- **Only your shell can say what it runs.** Command blocks, the folder of a tab and the suggestions come from marks that
  the shell prints. The scripts of ffs sign theirs with a key that is new for each shell, so a printed file cannot pass
  for a command. Shells that ffs has no script for, like Nushell, still get blocks, but add nothing to the suggestions.
- **No visit to other computers by itself.** On Windows, looking at a folder like `\\server\share` can send your sign-in to
  that server. ffs does not follow such a path from the output, in a link or in the settings of a git folder.
- **Folders start nothing.** To show what an agent changes, ffs asks git about the folder. It turns off the programs that the
  settings of a folder can name for that. A folder with filters of its own, as git-crypt sets up, is followed without git.
- **Scripts and agents ask before they use something of yours.** Once for each pane that wants to
  [type in your terminals](#terminals-for-scripts-and-agents), and once for each [site](#a-browser-pane-for-agents).
- **A server cannot pass for your computer.** What comes through [`ffs ssh`](#servers-with-ffs-ssh) has a key of its own, so
  it cannot add to your history or open your files.
- **You see what is copied and opened.** ffs tells you when a program [copies](#pasting), and asks before an agent
  [opens an address](#ai-agents) that is not on this computer.

What you start yourself, a command, a git action in the menu or an agent, can do what you can do. Have a look at a folder from
someone else before you work in it.

### Search

![A search for "iss" in the output of a server, three matches](docs/images/search.png)

Ctrl+Shift+F searches everything that can be scrolled back to. Enter goes to older matches, Shift+Enter to newer ones.

| keys | |
|---|---|
| Alt+C | match upper and lower case |
| Alt+R | regular expression |
| Ctrl+Enter | copy every line with a match |

### Recording

ffs records itself, no screen recorder needed. Every frame comes straight from the GPU with all effects, and other
windows, notifications and the desktop are never in the picture. Web pages in a preview are not either, because the
system draws those.

1. Give the window the size the video should have. A recording ends when the size changes.
2. Press Ctrl+Shift+M, or choose "Start or stop recording" in the command palette. A red sign at the top shows the
   time. It is not part of the recording.
3. Press Ctrl+Shift+M again. ffs shows where the file is: `ffs-1.gif`, `ffs-2.gif` and so on in your videos folder.

| | |
|---|---|
| `ffs recording mp4` | record MP4, smaller and with all colors. Needs [ffmpeg](https://ffmpeg.org/download.html) on the PATH |
| `ffs recording gif` | back to GIF, which needs nothing |
| `folder = "~/clips"` under `[recording]` in `ffs.toml` | save somewhere else |
| `record = "F9"` under `[keys]` in `ffs.toml` | another shortcut |

For a good recording, use larger text (`ffs size 18`) and a window of about 1000 by 600 pixels. See-through windows
are solid while they are recorded.

**How it works.** After each frame is drawn, ffs copies it from the GPU into memory on another thread, so drawing
never waits. A GIF frame keeps only the part of the screen that changed, and the time until the next change becomes its
delay, so a pause costs nothing. GIFs are encoded by ffs itself; MP4 frames go to ffmpeg through a pipe.

### Starts fast, stays out of the way

ffs stays in the background after the last window closes, so the next one opens at once; `background = false` turns
that off. A cold start is quick too: the fonts are read while the window is being made, and on Windows the programs for the
graphics card are compiled once and kept. Output alone is drawn at most 125 times a second, so a build that prints a lot
leaves the processor to the build. What you type is always drawn at once.

ffs also keeps one shell started for the next tab or window; `prewarm = false` turns that off. Only the first
GPU is asked for its abilities at startup, which saves about half a second on laptops with two. `ffs why-slow` measures
how much of your shell's start is its profile, for PowerShell, bash, zsh and fish, and points at the slow lines where it
can, because a slow prompt is usually the profile and not the terminal.

### Shells

The Shell page of the settings lists what is installed: PowerShell, Windows PowerShell, Command Prompt, Git Bash,
Nushell and your WSL systems on Windows, and the shells of `/etc/shells` elsewhere. New tabs start the marked one. The
arrow next to + opens one tab with another, and a split starts the same shell as the pane it came from. Azure Cloud
Shell is in that list too, it opens as a web page. Add your own to the list in `ffs.toml`:

```toml
[[shells]]
name = "My server"
program = "ssh"
args = ["me@example.com"]
```

### Default terminal on Windows

On Windows 11, `ffs default-terminal on` opens console programs and scripts in ffs, for example a `.bat` file you
double-click. It uses the console host of Windows Terminal, which has to stay installed: Windows asks that console host
for a window, and it hands the program to ffs. The settings of Windows do not list ffs, and changing the terminal
there turns it off again, as does `ffs default-terminal off`.

### TERM on Linux

With the `.deb`, `TERM` is `xterm-ffs`, because the description that programs need for it is installed for everyone, also
for `sudo`. Without it `TERM` is `xterm-256color`, which every computer knows. Other computers do not know `xterm-ffs`. If a
program says `unknown terminal type` after `ssh`, copy it there once:

```sh
infocmp -x xterm-ffs | ssh me@example.com -- tic -x -
```

or connect with `TERM=xterm-256color ssh me@example.com`.

### Packs

A pack is a zip with themes and effects. Install it with `ffs add` or drop it on the settings panel. Packs hold colors
and shaders, never scripts.

```
pack.toml            name = "ember"; optional: about, author
themes/ember.toml    bg, fg, dim, selection, accent = "#1a1210"; ansi = eight colors, black to white
effects/burn.wgsl    used with `ffs typing burn`
```

An effect is one WGSL function, without loops or bindings, and it gets the same inputs as the effects of ffs:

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

### Screen readers and right-to-left text

Screen readers get the text on the screen, the line of the cursor and the tabs, and read new output when it is complete.
Menus, questions and suggestions are read as you move through them. So far this was only tested on Windows. If something
is read wrong, or not at all, please open an issue.

Hebrew, Arabic and other languages from right to left are shown in the right order, also in the middle of an English
line, with Arabic letters joined. Selecting and clicking follow what you see, and what you copy keeps the order it was
written in.

**How it works.** Screen readers are reached with [AccessKit](https://accesskit.dev), and only get something while one is
running. The order of a line follows the Unicode bidirectional algorithm, for each line on its own.

## 6. Settings

![The settings panel, with the two themes of ffs first](docs/images/settings.png)

Ctrl+, opens the panel. The same settings work from any shell, `ffs settings` lists them, and `ffs.toml` holds them:
`%APPDATA%\ffs` on Windows, `~/.config/ffs` on Linux and `~/Library/Application Support/ffs` on macOS. Changes apply
when you save the file, and your comments in it stay when ffs changes a setting.

### Themes

ffs comes with 88 themes. The default is `ffs-light`, off-white with layered panels; `ffs-dark` is the same in carbon.
Until 1.4 the dark one was called `ffs`, and that name still works. The rest are in every color, and the ones that
start with `glass` show what is behind the window, frosted, with light on the edges of the panes. They look best over
a colorful desktop, or with a background of their own: `ffs theme glass-ocean`, `ffs wallpaper aurora`. The blur
needs Windows 11 or macOS, on Linux it depends on the desktop.

On Windows, `ffs wallpaper desktop` uses the wallpaper of the desktop. If Wallpaper Engine or Lively plays a live one, it
moves in ffs too, whether it is a video, a scene or a web page.

**How it works.** ffs copies what these programs draw behind the icons, up to 25 times a second, from the main screen.
When they pause, the picture in ffs stands still as well. Both can pause while a window is maximized, so to see it move
in a maximized ffs, let them keep running: in Wallpaper Engine under Settings, Performance, "Other application
maximized", in Lively under Settings, Performance.

### All settings and their defaults

```toml
theme = "ffs-light"      # or "ffs-dark", "crimson", "espresso", "mint", "glass" and 82 more
input = "bottom"         # or "inline"
input_width = 100        # percent of the pane, from 30
input_lines = 12         # how tall the box gets before it scrolls
input_look = "box"       # or "line", from one edge of the pane to the other
prompt = "arrow"         # nothing, folder, a theme like "agnoster", or one you added
welcome = true           # the logo and a few keys in an empty terminal
window = "auto"          # or the size and place of every new window in pixels, like "1240x780+100+50"
start_folder = ""        # the default terminal location, like "~/code". Empty is your home folder
scrollback = 10000
padding = 16
opacity = 100            # 10 to 100
blur = false
background = true        # stay in the background for a fast next window
prewarm = true           # keep a shell ready for the next tab
paste_warning = true     # ask before a shell without bracketed paste runs what you paste
program_copy = true      # let the program you are in copy to the clipboard
restore = "all"          # open tabs, splits and agents again after a restart, or only "tabs", or "off"
agent_control = "ask"    # may scripts and agents use the terminals: "ask", "on", "off"
local_model = ""         # for ffs local. Empty is the first one there is
local_model_address = "http://127.0.0.1:11434" # Ollama, or another server
pin_to_top = false       # stays in front of the windows of other programs
drop_down_key = "off"    # opens a window at the top of the screen from everywhere, like "F12" or "Ctrl+`"
drop_down_height = 50    # percent of the screen, from 10
notifications = true
updates = true
agents = true            # show what AI agents change, and let them show you things
remote = false           # let paired phones and computers connect
sign_in = false          # start in the background when you sign in
keep_sessions = false    # closing a window leaves its shells running
tmux_keys = false        # Ctrl+B and a letter, as in tmux
pins = []                # up to 6 folders above the tabs, like ["C:/code/ffs", { folder = "C:/code/app", icon = "rocket" }]
                         # or an agent: { folder = "C:/code/ffs", agent = "opencode", session = "ses_..." }, new without a session
shell_integration = true
suggestions = "ghost"    # keycap, off
cursor_blink = true

[font]
family = ""              # any installed monospace font, or one of ffs: JetBrains Mono, IBM Plex Mono,
                         # Source Code Pro, Fira Mono, DM Mono, Space Mono, Courier Prime, VT323
size = 13
line_height = 1.7
letter_spacing = 0       # pixels, -8 to 20
ligatures = true         # join signs like -> if the font can

[cursor]
shape = "rounded"        # block, bar, underline, outline
motion = "glide"         # jump, spring, stretch
blink = "blink"          # fade, pulse
glow = false
animation = "off"        # ripple, echo, sparkle, fire, bubbles, orbit, lightning, petals, confetti

[tabs]
place = "top/left"       # the row of the tabs and the side of the sidebar: top/right, bottom/left, bottom/right
sidebar = true           # false puts the tabs in the row
info = true              # pull requests, ports and the last words of agents in the sidebar
style = "pill"           # line, block, plain
label = "shell"          # folder, both
width = "fit"            # equal

[zen]
on = false               # only the terminal
notch = "top-left"       # the pins: top-middle, top-right, bottom-left, bottom-middle, bottom-right, off
notch_size = 100         # percent, 60 to 200

[animations]
enabled = true           # follows the system setting by default
speed = 1.0
typing = "glitch"
backspace = "dissolve"
completion = "scramble"
history = "wipe"
submit = true
reveal = true
power = true

[wallpaper]
image = ""               # a picture, "desktop" (Windows, also a live one), or painted by ffs in the colors of the theme:
                         # aurora, gradient, haze, waves, ripples, mountains, sunset, stars,
                         # contours, hexagons, grid, dots, rain
                         # or a video: northern-lights, canyon, summer-meadow, night-city, dunes, drift,
                         # synthwave, or a file of yours
style = "image"          # or "ascii", "ascii-theme"
transparency = 70
fit = "fill"             # or "whole"
blur = 0                 # to 100

[recording]
format = "gif"           # mp4
folder = ""

[keys]
new-tab = "Ctrl+Alt+N"   # any command of the palette, by its name

[shell]                  # default: PowerShell, or your login shell
program = "C:/Program Files/Git/bin/bash.exe"
args = ["-l", "-i"]

[[commands]]             # as many as you like, in the command palette
name = "Follow a log"
command = "tail -n {{lines=100}} -f {{file}}"

[[links]]                # as many as you like, what to click in the output
pattern = "PROJ-[0-9]+"
address = "https://example.com/browse/$0"
```

Programs like vim can still ask for another cursor shape.

### Videos behind the text

The page Background of the settings has seven videos, from nature, anime, minimal and aesthetic, and "Add your own..."
for more. MP4 and MOV with H.264 and GIF play everywhere, other formats like WebM and HEVC need
[ffmpeg](https://ffmpeg.org) on your PATH. Videos you add are copied to `backgrounds` in the data folder. They play
without sound, and only while the window can be seen. A video keeps the graphics card and a part of one processor core
busy, a picture does not.

### Fonts

The Text page of the settings lists the fonts of ffs and the monospace fonts on your computer. "Add font files..."
takes `.ttf`, `.otf` and `.ttc` files, for example from your downloads. Choose all styles of a font at once to get
its bold and italic too. ffs copies them into the `fonts` folder next to `ffs.toml`; delete them there to remove them.

Letters too far apart, or too close? `ffs letter-spacing -1` or the slider on the Text page changes it. A font whose
letters have different widths, like many of Google Fonts, gets columns as wide as its average letter, because a
terminal needs columns. Wider letters are made a little narrower to fit.

Signs like `->`, `!=`, `=>` and `<=` are joined if the font has ligatures. JetBrains Mono, which comes with ffs, does:
`ffs font "JetBrains Mono"`. Under the cursor they come apart, so you see what you edit. `ffs ligatures off` turns it off.

## 7. Comparison with other terminals

### Speed

Measured on one Windows 11 laptop (Core i5-11400H, 1920×1080) on 30 December 2026, with the current release of each
project. Each terminal starts `cmd.exe`, which writes a file and stays open. Every number is the median of 7 runs, and
the terminals took turns.

| terminal | start | window | shell |
|---|---|---:|---:|
| ffs 5.4.0 | from the background | **55 ms** | **113 ms** |
| ffs 5.4.0 | cold | 275 ms | **140 ms** |
| Windows Terminal 1.25 | already running | 194 ms | 223 ms |
| Windows Terminal 1.25 | cold | 425 ms | 452 ms |
| Alacritty 0.17.0 | cold | 176 ms | 278 ms |
| WezTerm 20240203 | cold | 390 ms | 327 ms |

A new ffs window from the background is there in less than a third of the time Windows Terminal takes for one, and your
shell is ready first in every case, because ffs starts it while the window is still being made.

- **Window** is the time from starting the program until its window is on screen.
- **Shell** is the time until the shell in it has run its first command.
- kitty, Ghostty and iTerm2 do not run on Windows and Warp was not measured, so they are compared on features only.

**ffs 7.0.0** starts faster than the 5.4.0 in the table. On the same laptop on 2 January 2027, the median of 9 cold starts, which
took turns:

- ffs 7.0.0 shows its window after **159 ms**, ffs 6.3.0 after 255 ms, and Alacritty 0.17.0 after 136 ms.
- From the background it is 54 ms, as before.
- 50 MB of output take 0.60 s instead of 0.95 s, with 40 % less work for the processor.
- The program is 32 MB instead of 41 MB. Alacritty, which has no previews, fonts, themes or videos in it, is 6 MB.

### Memory with a page and a PDF open

Work in a terminal rarely stays in the terminal: there is a page of the documentation, and a PDF. ffs shows them next to
the shell. With another terminal, a browser does. The same laptop and day, PowerShell 7 in both, each row on top of the one before:

| open | ffs 5.3.0 | Windows Terminal 1.25 and Edge 159 | saved |
|---|---:|---:|---:|
| the shell and a web page | **492 MB** | 764 MB | 272 MB |
| and a PDF | **628 MB** | 765 MB | 137 MB |

- This is private memory of all processes involved, the median of 3 runs, which were within 2 % of each other. ffs
  includes the WebView2 processes that show its pages.
- The page is a long one of the Rust documentation, the PDF was printed from it, and both are on the laptop. Edge ran as a guest, with a new
  profile and without extensions.

### Features

What each terminal does without add-ons, from its own documentation in December 2026 and January 2027.

| | ffs | Windows Terminal | WezTerm | Alacritty | kitty | Ghostty | Warp | iTerm2 |
|---|---|---|---|---|---|---|---|---|
| Windows / macOS / Linux | ✓ ✓ ✓ | ✓ – – | ✓ ✓ ✓ | ✓ ✓ ✓ | – ✓ ✓ | – ✓ ✓ | ✓ ✓ ✓ | – ✓ – |
| Effects on each typed, deleted or completed letter | ✓ 23, and your own in WGSL | – | – | – | – | – | – | – |
| Files, PDFs and web pages next to the shell | ✓ | – | – | – | – | – | Markdown and code | web pages |
| AI agents can open things in it | ✓ MCP, any agent | – | – | – | – | – | its own agent | its own AI chat |
| Records itself to GIF or MP4 | ✓ | – | – | – | – | – | – | – |
| A phone in the same live session | ✓ directly, no account | – | – | – | – | – | through its cloud | – |
| Command blocks with time and exit code | ✓ | marks | – | – | prompt jumps | prompt jumps | ✓ | marks |
| Suggestions from the history | ✓ grey and dropdown | dropdown, after setup | – | – | – | – | ✓ | command history |
| Sessions that go on without a window | ✓ | – | ✓ | – | – | – | – | ✓ |
| Tabs and splits come back after a restart | ✓ and agents go on | once turned on | – | – | with session files | on macOS | ✓ | ✓ |
| Scripts can open terminals and type in them | ✓ also agents over MCP, asks first | opens tabs | ✓ | – | ✓ | on macOS | – | ✓ |
| Pictures from programs | ✓ sixel, kitty, iTerm2 | sixel | ✓ | – | kitty | kitty | kitty, iTerm2 | ✓ |
| Ligatures | ✓ | ✓ | ✓ | – | ✓ | ✓ | ✓ | ✓ |
| Tabs and splits | ✓ | ✓ | ✓ | – | ✓ | ✓ | ✓ | ✓ |
| Settings | panel, TOML, `ffs <setting>` | panel, JSON | Lua | TOML | conf file | conf file | panel | panel |

Sources: [Windows Terminal shell integration and suggestions](https://learn.microsoft.com/en-us/windows/terminal/tutorials/shell-integration),
[Windows Terminal startup](https://learn.microsoft.com/en-us/windows/terminal/customize-settings/startup),
[WezTerm](https://wezterm.org/features.html), [WezTerm command line](https://wezterm.org/cli/cli/index.html), [WezTerm multiplexing](https://wezterm.org/multiplexing.html),
[kitty](https://sw.kovidgoyal.net/kitty/overview/),
[kitty graphics protocol](https://sw.kovidgoyal.net/kitty/graphics-protocol/),
[kitty remote control](https://sw.kovidgoyal.net/kitty/remote-control/),
[Ghostty](https://ghostty.org/docs/features), [Ghostty AppleScript](https://ghostty.org/docs/features/applescript),
[Warp session restoration](https://docs.warp.dev/terminal/sessions/session-restoration), [Warp](https://docs.warp.dev/changelog/2025/),
[Warp Markdown viewer](https://docs.warp.dev/terminal/more-features/markdown-viewer),
[Warp session sharing](https://docs.warp.dev/agents/cli-agents/remote-control/),
[iTerm2 features](https://iterm2.com/documentation-one-page.html),
[iTerm2 AI chat](https://iterm2.com/documentation-ai-chat.html), [iTerm2 images](https://iterm2.com/images.html).
Corrections are welcome as issues.

### When another terminal suits you better

ffs makes a few choices on purpose. This is what they cost, and for whom it matters.

| what | why | when it matters |
|---|---|---|
| A window with only a shell uses about 180 MB. Windows Terminal, WezTerm and Alacritty use 70 to 85 MB | ffs keeps the next shell and the parts for effects and previews ready, that is where the quick start comes from. `ffs prewarm off` gives a part of it back | on a computer with 4 GB, or with many windows that only hold a shell |
| Alacritty shows its first window about 25 ms sooner on a cold start | ffs prepares more before it shows one. It stays in the background, so this happens once | if you turn `background` off |
| Detached sessions and the output in your tabs end when the computer restarts | they live in ffs, on your computer. Only the tabs themselves come back | for work on a server that must survive your laptop. Run tmux there, it works in ffs like anywhere |
| On Linux, web pages and PDFs open in your browser | there is no web view that every Linux system has | if previews of pages are why you want ffs on Linux |
| No scripting language for the settings | a panel, one file and `ffs <setting>` do it for most people | if your setup is a program in Lua, WezTerm is made for that |

## License

GPL-3.0-or-later, see [LICENSE](LICENSE). Themes come from [aniterm](https://github.com/Itshardtofindagoodname/aniterm) and belong to their
authors. Font licenses are in `assets/fonts`, and the sources of the videos in `assets/loops`. Videos are decoded with
[OpenH264](https://github.com/cisco/openh264) (BSD-2-Clause). On Windows ffs brings the console of
[Windows Terminal](https://github.com/microsoft/terminal) (MIT), see `packaging/windows/console`.
The themes for the prompt are from [Oh My Posh](https://github.com/JanDeDobbeleer/oh-my-posh) (MIT), with its license in
`assets/prompts`.
The icons of pins are [Material Design Icons](https://pictogrammers.com/library/mdi/) (Apache-2.0), from the symbols of
[Nerd Fonts](https://www.nerdfonts.com).
The phone's pages use [xterm.js](https://github.com/xtermjs/xterm.js) (MIT) and [pdf.js](https://github.com/mozilla/pdf.js)
(Apache-2.0), with their licenses in `assets/remote/vendor`. The app uses
[ZXing](https://github.com/zxing/zxing) and its [Android library](https://github.com/journeyapps/zxing-android-embedded)
and AndroidX, all Apache-2.0. `vendor/wgpu-hal` is wgpu-hal (MIT or Apache-2.0), changed to start faster.
