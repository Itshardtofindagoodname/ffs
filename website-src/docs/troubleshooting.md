## Windows or macOS warns about the download

The files are not signed yet. On Windows choose "More info", then "Run anyway". On macOS, allow ffs under System Settings,
Privacy & Security. The [install command](#install) checks the download against the checksums of the release.

## ffs stopped, or something went wrong

```sh
ffs log
```

shows the last errors and where their files are. Attach them to an issue. They can name folders of yours, so have a look
at them first.

## A new tab is slow

It is usually the shell profile. This shows which of its lines cost the time:

```sh
ffs why-slow
```

## A phone or computer is not found

- Both have to be in the same network. Guest networks and those of offices and hotels often keep devices apart. The hotspot
  of the phone helps then.
- On Windows, allow ffs under Windows Security, Firewall & network protection, Allow an app through firewall.
- Some networks block only the search. Type the address that `ffs remote` shows into the app.

[ffs remote](#ffs-remote-your-sessions-on-a-phone-or-another-computer) has the details.

## "unknown terminal type" after ssh

The other computer does not know `xterm-ffs`, which the `.deb` installs. Copy the description there once, see [TERM on Linux](#term-on-linux).

## A push asks for a password

The git menu cannot answer questions. Sign in to the remote once in the shell, then it works from the menu too.

## Nothing moves

Animations follow the system setting for reduced motion. To have them anyway:

```sh
ffs animations on
```

## Something else

[Open an issue](https://github.com/Itshardtofindagoodname/ffs/issues) with what `ffs --version` prints.
