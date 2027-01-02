The window has three parts. The shell, its folder and the branch are at the top. Commands and what they print are in the
middle. You type in the box at the bottom. Programs like vim get the whole window.

## Run something

Type a command and press Enter. When it ends, its run time is at the right, and its exit code if it failed. Click the bar
next to a command to fold what it printed. [Command blocks](#command-blocks) has the keys for the rest.

Start typing it again and ffs completes it in grey. Press Right to take it, or Ctrl+Space for a list of everything that
matches.

If you prefer a prompt of the usual kind:

```sh
ffs input inline
```

## Open something

Hold Ctrl (Cmd on macOS) and click a file name or an address in the output. It opens next to the shell: Markdown, source
code, pictures, folders, PDFs and web pages. On Linux, web pages and PDFs open in your own programs.

```sh
ffs show README.md
ffs show http://localhost:3000
```

## Choose a shell

ffs finds PowerShell, Command Prompt, Git Bash, WSL, bash, zsh and fish. Choose the one for new tabs on the Shell page of
the settings, or open a single tab with another one from the arrow next to the plus.

## Make it look like yours

Ctrl+, opens the settings. The same can be done from the shell, and open windows follow at once:

```sh
ffs theme ffs-dark           # the default is ffs-light
ffs typing particles         # or glitch, blur, spring, neon
ffs font "Fira Code" 14
ffs wallpaper night-city     # a video, or a file of yours
ffs start-folder ~/code      # where new tabs open
ffs prompt agnoster          # a theme of Oh My Posh, nothing to install
ffs zen on                   # only the terminal, Ctrl+Shift+Q brings the rest back
```

## Five keys to remember

| | |
|---|---|
| Ctrl+Shift+K | every command, in one list |
| Ctrl+Space | what you ran before |
| Ctrl+Shift+D | split to the right |
| Ctrl+Shift+G | the git menu |
| Ctrl+Shift+F | search the output |

On macOS, Cmd takes the place of Ctrl+Shift. All of them are on the page [Keys](#keys).

## If you work with an agent

What it changes opens next to it from the start. To let it open documents and pages for you too, run this once and start
the agent again:

```sh
ffs agents on
```

Then give it an address, and it reads the page next to the conversation, clicks and types there. You are asked first:

```
scan these docs: https://docs.example.com
```

No account for an agent? With [Ollama](https://ollama.com) and a model that can use tools, `ffs local claude` or
`ffs local opencode` works on your computer alone. See [Local models](#local-models).
