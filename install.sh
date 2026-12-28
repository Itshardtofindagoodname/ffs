#!/bin/sh
# Installs the latest ffs on macOS or Linux, or updates it:
#   curl -fsSL https://raw.githubusercontent.com/Itshardtofindagoodname/ffs/main/install.sh | sh
set -eu

fail() { echo "$1" >&2; exit 1; }

# In a function, so a download of this script that stops halfway runs nothing.
main() {
    releases=https://github.com/Itshardtofindagoodname/ffs/releases
    case "$(uname -s)" in
        Darwin) file='-macos\.dmg' ;;
        Linux)
            # The .deb brings the libraries ffs needs.
            if command -v apt-get > /dev/null; then kind=deb; else kind='tar\.gz'; fi
            file="-linux-$(uname -m)\.$kind" ;;
        *) fail 'This script is for macOS and Linux. On Windows use install.ps1.' ;;
    esac

    folder=$(mktemp -d)
    trap 'hdiutil detach -quiet "$folder/image" 2> /dev/null || true; rm -rf "$folder"' EXIT
    trap 'exit 1' INT TERM
    # The newest release may still wait for the files of this system. Then it is the one before.
    curl -fsSL -o "$folder/feed" "$releases.atom"
    line=
    for tag in $(grep -o '/releases/tag/v[0-9.]*"' "$folder/feed" | sed 's|.*/||; s|"||'); do
        release=$releases/download/$tag
        curl -fsL -o "$folder/SHA256SUMS" "$release/SHA256SUMS" || { [ $? = 22 ] && continue; fail "Could not download $release/SHA256SUMS."; }
        line=$(grep -- "$file\$" "$folder/SHA256SUMS") && break
    done
    [ -n "$line" ] || fail "Found no release for $(uname -s) $(uname -m)."
    sum=${line%% *} name=${line##* }
    echo "Downloading $name"
    curl -fL --progress-bar -o "$folder/$name" "$release/$name"
    if command -v sha256sum > /dev/null; then got=$(sha256sum "$folder/$name"); else got=$(shasum -a 256 "$folder/$name"); fi
    [ "${got%% *}" = "$sum" ] || fail 'The download is damaged, nothing was installed.'

    case $name in
        *.dmg)
            apps=/Applications
            [ -w "$apps" ] || { apps=$HOME/Applications; mkdir -p "$apps"; }
            hdiutil attach -quiet -nobrowse -readonly -mountpoint "$folder/image" "$folder/$name"
            # Copied in full before the old one goes.
            rm -rf "$apps/.ffs-new.app"
            cp -R "$folder/image/ffs.app" "$apps/.ffs-new.app"
            rm -rf "$apps/ffs.app"
            mv "$apps/.ffs-new.app" "$apps/ffs.app"
            echo "ffs is in $apps." ;;
        *.deb)
            sudo=
            [ "$(id -u)" = 0 ] || sudo=sudo
            $sudo apt-get install -y "$folder/$name"
            echo 'ffs is installed. Open it from your apps, or run ffs.' ;;
        *)
            bin=$HOME/.local/bin
            mkdir -p "$bin"
            tar -xzf "$folder/$name" -C "$folder"
            # mv, because a running ffs cannot be written over.
            cp "$folder/ffs" "$bin/.ffs-new"
            mv -f "$bin/.ffs-new" "$bin/ffs"
            # Releases before 1.3.0 do not have these.
            if [ -f "$folder/ffs.desktop" ]; then
                share=${XDG_DATA_HOME:-$HOME/.local/share}
                icon=$share/icons/hicolor/256x256/apps/ffs.png
                mkdir -p "$share/applications" "${icon%/*}"
                cp "$folder/ffs-256.png" "$icon"
                # With full paths, because desktops often do not have ~/.local/bin on their PATH.
                sed -e "s|^Exec=.*|Exec=\"$bin/ffs\"|" -e "s|^Icon=.*|Icon=$icon|" \
                    "$folder/ffs.desktop" > "$share/applications/ffs.desktop"
            fi
            echo "ffs is in $bin."
            case ":$PATH:" in *":$bin:"*) ;; *) echo "Add $bin to your PATH to run it as ffs." ;; esac ;;
    esac
}

main
