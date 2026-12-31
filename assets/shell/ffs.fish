# ffs shell integration for fish (OSC 133 and 7).

# With the key ffs knows that a mark is ours and not part of some text, so no program gets to see it.
set -g __ffs_key "ffs=$FFS_KEY"
set -e FFS_KEY

function __ffs_folder --on-variable PWD
    printf '\e]7;file://%s#%s\a' (string escape --style=url -- $PWD) $__ffs_key
end
__ffs_folder

# fish 4 prints marks of its own, but without the key.
functions -c fish_prompt __ffs_prompt
function fish_prompt
    set -l code $status
    printf '\e]133;A;%s\a' $__ffs_key
    # The prompt that was chosen in ffs.
    test -f "$FFS_PROMPT"
    and "$FFS_EXE" --prompt fish $code "$CMD_DURATION" "$COLUMNS" 2>/dev/null
    or __ffs_prompt
    printf '\e]133;B;%s\a' $__ffs_key
end
function __ffs_run --on-event fish_preexec
    printf '\e]133;C;cmdline_url=%s;%s\a' (string escape --style=url -- "$argv") $__ffs_key
end
function __ffs_done --on-event fish_postexec
    printf '\e]133;D;%s;%s\a' $status $__ffs_key
end
