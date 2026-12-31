#!/usr/bin/env bash
# Shows a theme for the prompt in bash, zsh and fish, in a folder whose name is a command that may not run.
set -uo pipefail
exe=$(realpath "$1")
scripts=$(realpath "$(dirname "$0")/../assets/shell")
dir=$(mktemp -d)
folder="$dir/\$(touch ran)\`touch ran\`"
mkdir "$folder" && cd "$folder" || exit 1
printf robbyrussell > "$dir/prompt"
export FFS_EXE=$exe FFS_KEY=key FFS_PROMPT=$dir/prompt FFS_CONFIG=$dir/ffs.toml TERM=xterm-256color
failed=
for shell in bash zsh fish; do
    case $shell in
        bash) run="bash --rcfile '$scripts/ffs.bash' -i" ;;
        zsh) run="ZDOTDIR='$scripts/zsh' zsh -i" ;;
        fish) run="fish -i -C \"source '$scripts/ffs.fish'\"" ;;
    esac
    out=$( (sleep 2; printf 'true\r'; sleep 1; printf 'exit\r'; sleep 1) | SHELL=/bin/sh timeout 20 script -qec "$run" /dev/null)
    if [[ $out == *➜*'touch ran'* && ! -e ran ]]; then
        echo "ok: $shell shows the theme"
    else
        echo "$shell does not show the theme, or ran the name of the folder:"
        cat -v <<< "$out" | head -30
        rm -f ran
        failed=1
    fi
done
[ -z "$failed" ]
