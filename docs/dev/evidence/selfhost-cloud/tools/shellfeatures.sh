#!/bin/bash
# shellfeatures.sh <shell command>...: which of the bash features arroyo uses does this shell have.
#   shellfeatures.sh dash "busybox ash"
t() { $S -c "$2" >/dev/null 2>&1 && echo "$S: ok    $1" || echo "$S: LACKS $1"; }
for S in "$@"; do
    t array 'a=(1 2); [ "${a[1]}" = 2 ]'
    t dbl '[[ "a" < "b" ]]'
    t procsub 'x=$(cat <(echo hi)); [ "$x" = hi ]'
    t herestr 'x=$(cat <<<hi); [ "$x" = hi ]'
    t patsub 'v=a,b; [ "${v//,/ }" = "a b" ]'
    t substr 'v=abcdef; [ "${v:0:3}" = abc ]'
    t ansic "[ \$'a\\tb' != 'a\\tb' ]"
    t local 'f(){ local a=1 b; }; f'
    t cfor 'for ((i=0;i<2;i++)); do :; done; [ "$i" = 2 ]'
    t apos 'f(){ set -- a b c; [ "${*:2}" = "b c" ]; }; f'
    t append 's=a; s+=b; [ "$s" = ab ]'
    t pipefail 'set -o pipefail'
    t trapret 'trap : RETURN'
    t traperr 'trap : EXIT INT TERM'
    t echoe '[ "$(echo -e "\033[0m")" = "$(printf "\033[0m")" ]'
    t readd 'printf "a\0" | { read -r -d "" x; [ "$x" = a ]; }'
    t ampgt 'echo x &>/dev/null'
    t lower 'v=AB; [ "${v,,}" = ab ]'
    t indirect 'a=b; b=c; [ "${!a}" = c ]'
    t bashsrc '[ -n "${BASH_SOURCE[0]}" ]'
    t fdvar 'exec {fd}>/dev/null'
    t compgen 'compgen -e'
    t arithshift '[ $((1<<3)) = 8 ]'
done
