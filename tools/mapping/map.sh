#!/bin/bash
# Map controls of the MODX Performance Editor running in Xephyr (:5) and
# talking to the MODX through `openmodx relay --log melas-map.log`.
#
# Start Xephyr at 1920x1200 so the whole editor fits where Wine opens it,
# and don't move its windows: with no window manager, Wine keeps the place
# it opened a window at, and reads clicks against that.
#
# Reads lines from stdin:   KIND X Y Name of the control
#   wheel   one wheel step up, record, one step down
#   toggle  click, record, click again
#   click   click only (tabs, buttons), nothing recorded
#   sleep   wait X seconds
# Prints each control with the parameter changes the editor sent for it, and
# stops if a window opens or closes, so that a dialog never gets the clicks
# meant for the main window. A click line resets what's expected, for
# opening a dialog on purpose.
# Never use it on a type or pattern selector: changing an effect type,
# Part or pattern resets settings that changing it back won't restore.
cd "$(dirname "$0")/../.." || exit 1
export DISPLAY=:5
X=./target/release/xdrive
LOG=melas-map.log
WAIT=${WAIT:-2.5}

sent_since() {
    tail -n +"$1" "$LOG" | grep 'editor>modx | F0 43 10 7F 1C 07' \
        | awk -F'|' '{n=split($2,b," "); a=b[7]" "b[8]" "b[9]; v=""; for(i=10;i<n;i++) v=v b[i]; print a"="v}' \
        | awk '!seen[$0]++' | tr '\n' ' '
}

windows() { $X windows | wc -l; }
EXPECT=${EXPECT:-$(windows)}

stop_if_new_window() {
    if [ "$(windows)" != "$EXPECT" ]; then
        echo "STOP after \"$1\": a window opened or closed:"
        $X windows
        exit 2
    fi
}

while read -r kind x y name; do
    [ -z "$kind" ] && continue
    case "$kind" in
        \#*) continue ;;
        sleep) sleep "$x"; continue ;;
        click) $X click "$x" "$y"; sleep "$WAIT"; EXPECT=$(windows); continue ;;
    esac
    start=$(($(wc -l < "$LOG") + 1))
    case "$kind" in
        wheel) $X scroll "$x" "$y" 1 ;;
        toggle) $X click "$x" "$y" ;;
    esac
    sleep "$WAIT"
    echo "$name: $(sent_since "$start")"
    stop_if_new_window "$name"
    case "$kind" in
        wheel) $X scroll "$x" "$y" -1 ;;
        toggle) $X click "$x" "$y" ;;
    esac
    sleep "$WAIT"
done
