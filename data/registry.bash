# bash completion for registry
_registry() {
    local cur words cword; COMPREPLY=()
    # a # or : in a path is no end of a word
    _get_comp_words_by_ref -n '#:=' cur words cword 2>/dev/null || { cur=${COMP_WORDS[COMP_CWORD]}; words=("${COMP_WORDS[@]}"); cword=$COMP_CWORD; }
    if [ "$cword" = 1 ]; then
        COMPREPLY=($(compgen -W "list get info set reset search changes export import apply help" -- "$cur"))
        return
    fi
    case ${words[1]} in
    import) COMPREPLY=($(compgen -f -- "$cur")); return ;;
    list | get | info | set | reset) ;;
    *) return ;;
    esac
    [ "${words[1]}" = set ] && [ $((cword % 2)) = 1 ] && return
    local IFS=$'\n' folder=${cur%/*}
    COMPREPLY=($(compgen -W "$(registry --json list "${folder:-/}" 2>/dev/null | python3 -c '
import json,sys
l=json.load(sys.stdin)
print("\n".join([f["path"]+"/" for f in l["folders"]]+[v["path"] for v in l["values"]]))' 2>/dev/null)" -- "$cur"))
    [[ ${COMPREPLY[0]} == */ ]] && compopt -o nospace
}
complete -F _registry registry
