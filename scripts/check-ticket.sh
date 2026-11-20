#!/usr/bin/env bash
# Guard a ticket before it is marked done.
#
# Usage: scripts/check-ticket.sh .scratch/<effort>/issues/NN-<slug>.md
#
# Passes when every acceptance checkbox is checked and the ticket is not stuck in `partial`.
# Fails with the unchecked criteria when the ticket is not ready to close.
set -euo pipefail

usage() {
    printf 'usage: %s <ticket.md>\n' "${0##*/}" >&2
    exit 2
}

(( $# == 1 )) || usage
ticket=$1
[[ -f $ticket ]] || {
    printf '%s: no such ticket: %s\n' "${0##*/}" "$ticket" >&2
    exit 2
}

status=$(
    sed -nE \
        -e 's/^\*\*Status:\*\*[[:space:]]*([^[:space:]]+).*/\1/p' \
        -e 's/^Status:[[:space:]]*([^[:space:]]+).*/\1/p' \
        "$ticket" | head -n 1
)
[[ -n $status ]] || {
    printf '%s: %s has no Status: line\n' "${0##*/}" "$ticket" >&2
    exit 2
}

case $status in
    needs-triage | needs-info | ready-for-agent | ready-for-human | wontfix | partial | done) ;;
    *)
        printf '%s: %s has unknown status %q\n' "${0##*/}" "$ticket" "$status" >&2
        exit 2
        ;;
esac

unchecked=$(grep -cE '^[[:space:]]*[-*] \[ \]([[:space:]]|$)' "$ticket" || true)
checked=$(grep -cE '^[[:space:]]*[-*] \[[xX]\]([[:space:]]|$)' "$ticket" || true)
total=$((checked + unchecked))

if ((total == 0)); then
    printf '%s: %s has no acceptance checklist\n' "${0##*/}" "$ticket" >&2
    exit 1
fi

if ((unchecked > 0)); then
    printf '%s: %s cannot be marked done: %d of %d acceptance item(s) unchecked\n' \
        "${0##*/}" "$ticket" "$unchecked" "$total" >&2
    grep -nE '^[[:space:]]*[-*] \[ \]([[:space:]]|$)' "$ticket" >&2
    if [[ $status == partial ]]; then
        printf 'Keep %s partial until those items are checked.\n' "$ticket" >&2
    else
        printf 'Finish the items or mark %s partial with a Handoff section.\n' "$ticket" >&2
    fi
    exit 1
fi

if [[ $status == partial ]]; then
    printf '%s: %s has every criterion checked; change Status to done\n' "${0##*/}" "$ticket" >&2
    exit 1
fi

printf '%s: %s is ready to mark done (%d/%d acceptance items checked)\n' \
    "${0##*/}" "$ticket" "$checked" "$total"
