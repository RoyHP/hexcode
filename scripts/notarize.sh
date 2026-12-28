#!/bin/sh
# Have Apple notarize a file: send it, and wait for the answer to that.
#
#   NOTARY_PROFILE=name scripts/notarize.sh FILE
#
# using credentials saved with `xcrun notarytool store-credentials name`
# (NOTARY_KEYCHAIN: the keychain they are in, if not the usual one).
#
# The answer takes a minute or two as a rule, and has taken more than half an
# hour. What has been sent is not sent again then: it is asked after for as
# long as NOTARY_PATIENCE says (in seconds, an hour unless told), whatever goes
# wrong with asking. Only the sending is tried again, three times: it has hung on
# connecting, with nothing sent, for as long as it was left.
set -eu

file=$1
: "${NOTARY_PROFILE:?the name the credentials were saved under}"
patience=${NOTARY_PATIENCE:-3600}
# How long one sending may take, how long one question, and how long from one
# question to the next, in seconds.
send=${NOTARY_SEND:-600}
ask=${NOTARY_ASK:-60}
every=${NOTARY_EVERY:-20}

answer=$(mktemp)
trap 'rm -f "$answer"' EXIT

# notarytool, ended if it has not finished in so many seconds. (perl's alarm
# outlasts the exec, and xcrun becomes the tool, so the signal reaches
# notarytool itself.)
notarytool() {
    seconds=$1
    shift
    if [ -n "${NOTARY_KEYCHAIN:-}" ]; then
        set -- "$@" --keychain "$NOTARY_KEYCHAIN"
    fi
    perl -e 'alarm shift; exec @ARGV or die "$!\n"' "$seconds" \
        xcrun notarytool "$@" --keychain-profile "$NOTARY_PROFILE"
}
# One thing the last answer says. (Where it does not say it, plutil fails, and
# writes why where the value would be.)
said() {
    plutil -extract "$1" raw -o - "$answer" 2> /dev/null
}

tries=1
until notarytool "$send" submit "$file" --output-format json > "$answer" && id=$(said id); do
    if [ "$tries" -ge 3 ]; then
        echo "sending $file to be notarized failed $tries times" >&2
        exit 1
    fi
    tries=$((tries + 1))
    echo "== sending it again (try $tries of 3)"
done
echo "== sent, as $id"

began=$(date +%s)
was=
while :; do
    if notarytool "$ask" info "$id" --output-format json > "$answer"; then
        status=$(said status) || status="no status"
    else
        status="no answer"
    fi
    took=$(($(date +%s) - began))
    if [ "$status" != "$was" ]; then
        echo "== $status, after $took s"
        was=$status
    fi
    case $status in
        Accepted) exit 0 ;;
        Invalid | Rejected)
            echo "Apple does not notarize $file:" >&2
            notarytool "$ask" log "$id" >&2 || true
            exit 1
            ;;
    esac
    if [ "$took" -ge "$patience" ]; then
        echo "no word on $file ($id) from Apple in $took s" >&2
        exit 1
    fi
    sleep "$every"
done
