# ffs shell integration for zsh (OSC 133 and 7).

# With the key ffs knows that a mark is ours and not part of some text, so no program gets to see it.
__ffs_key="ffs=$FFS_KEY"
unset FFS_KEY

if [[ -n ${FFS_ZDOTDIR+x} ]]; then
    export ZDOTDIR=$FFS_ZDOTDIR
    unset FFS_ZDOTDIR
else
    unset ZDOTDIR
fi
[[ -r ${ZDOTDIR:-$HOME}/.zshenv ]] && source ${ZDOTDIR:-$HOME}/.zshenv

if [[ -o interactive ]]; then
    __ffs_encode() {
        emulate -L zsh
        setopt no_multibyte extended_glob
        local text=$1 out= c
        for c in ${(s::)text}; do
            if [[ $c == [a-zA-Z0-9/:._~-] ]]; then out+=$c; else out+=$(printf '%%%02X' "'$c"); fi
        done
        print -rn -- $out
    }
    __ffs_before() {
        local code=$?
        [[ -n $__ffs_ran ]] && printf '\e]133;D;%s;%s\a' $code $__ffs_key
        __ffs_took=$((__ffs_ran ? (SECONDS + 1 - __ffs_ran) * 1000 : 0))
        __ffs_ran= __ffs_code=$code
        return $code
    }
    __ffs_after() {
        if [[ $PWD != $__ffs_folder ]]; then
            __ffs_folder=$PWD
            printf '\e]7;file://%s#%s\a' "$(__ffs_encode $PWD)" $__ffs_key
        fi
        # The prompt that was chosen in ffs. As a variable, because zsh would run commands that stand in PS1.
        if [[ -f $FFS_PROMPT ]] &&
            __ffs_text=$("$FFS_EXE" --prompt zsh "${__ffs_code:-0}" "${__ffs_took:-0}" "${COLUMNS:-0}" 2>/dev/null); then
            if [[ $PS1 != *'${__ffs_text}'* ]]; then
                [[ -o prompt_subst ]] && __ffs_subst=1 || __ffs_subst=
                __ffs_own=$PS1 PS1='${__ffs_text}'
                setopt prompt_subst
            fi
        elif [[ -n $__ffs_own ]]; then
            PS1=$__ffs_own __ffs_own=
            [[ -n $__ffs_subst ]] || unsetopt prompt_subst
        fi
        # Prompt themes overwrite PS1.
        [[ $PS1 == *$__ffs_key* ]] || PS1=$'%{\e]133;A;'$__ffs_key$'\a%}'$PS1$'%{\e]133;B;'$__ffs_key$'\a%}'
    }
    __ffs_run() {
        __ffs_ran=$((SECONDS + 1))
        printf '\e]133;C;cmdline_url=%s;%s\a' "$(__ffs_encode $1)" $__ffs_key
    }
    __ffs_start() {
        precmd_functions=(__ffs_before ${precmd_functions:#__ffs_start} __ffs_after)
        preexec_functions+=(__ffs_run)
        unfunction __ffs_start
        __ffs_after
    }
    typeset -ga precmd_functions preexec_functions
    precmd_functions+=(__ffs_start)
fi
