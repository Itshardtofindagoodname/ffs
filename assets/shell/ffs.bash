# ffs shell integration for bash (OSC 133 and 7).

# With the key ffs knows that a mark is ours and not part of some text, so no program gets to see it.
__ffs_key="ffs=$FFS_KEY"
unset FFS_KEY

if [ -n "$FFS_LOGIN" ]; then
    unset FFS_LOGIN
    [ -r /etc/profile ] && . /etc/profile
    for __ffs_file in ~/.bash_profile ~/.bash_login ~/.profile; do
        if [ -r "$__ffs_file" ]; then . "$__ffs_file"; break; fi
    done
    unset __ffs_file
elif [ -r ~/.bashrc ]; then
    . ~/.bashrc
fi

__ffs_encode() {
    local LC_ALL=C text=$1 out= c i
    for ((i = 0; i < ${#text}; i++)); do
        c=${text:i:1}
        case $c in
            [a-zA-Z0-9/:._~-]) out+=$c ;;
            *) printf -v c '%%%02X' "$(($(printf '%d' "'$c") & 255))"; out+=$c ;;
        esac
    done
    printf '%s' "$out"
}

__ffs_before() {
    local code=$?
    [ -n "$__ffs_ran" ] && printf '\e]133;D;%s;%s\a' "$code" "$__ffs_key"
    __ffs_took=$((__ffs_ran ? (SECONDS + 1 - __ffs_ran) * 1000 : 0))
    __ffs_ran= __ffs_code=$code
    return $code
}

__ffs_after() {
    if [ "$PWD" != "$__ffs_folder" ]; then
        __ffs_folder=$PWD
        local folder
        # Windows path in Git Bash.
        folder=$(builtin pwd -W 2>/dev/null) || folder=$PWD
        printf '\e]7;file:///%s#%s\a' "$(__ffs_encode "${folder#/}")" "$__ffs_key"
    fi
    # The prompt that was chosen in ffs. bash does not run what a variable in PS1 has in it.
    if [ -f "$FFS_PROMPT" ] &&
        __ffs_text=$("$FFS_EXE" --prompt bash "$__ffs_code" "$__ffs_took" "${COLUMNS:-0}" 2>/dev/null); then
        case $PS1 in
            *'$__ffs_text'*) ;;
            *) __ffs_own=$PS1 PS1='$__ffs_text' ;;
        esac
    elif [ -n "$__ffs_own" ]; then
        PS1=$__ffs_own __ffs_own=
    fi
    # Prompt themes overwrite PS1.
    case $PS1 in
        *"$__ffs_key"*) ;;
        *) PS1="\[\e]133;A;$__ffs_key\a\]$PS1\[\e]133;B;$__ffs_key\a\]" ;;
    esac
}

if [ "${#PROMPT_COMMAND[@]}" -gt 1 ]; then
    PROMPT_COMMAND=(__ffs_before "${PROMPT_COMMAND[@]}" __ffs_after)
else
    PROMPT_COMMAND=$'__ffs_before\n'"$PROMPT_COMMAND"$'\n__ffs_after'
fi
__ffs_dot=.
PS0='\e]133;C;'$__ffs_key'\a${__ffs_dot:$((__ffs_ran=SECONDS+1)):0}'$PS0
