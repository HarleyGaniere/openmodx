#!/bin/bash
# Map controls of the MODX Performance Editor running in Xephyr (:5), its
# main window at 0,0 (`xdrive --window "MODX Performance Editor" place 0 0`)
# and its MIDI going through `openmodx relay --log melas-map.log`.
#
# Reads lines from stdin:   KIND X Y Name of the control
#   wheel   one wheel step up, record, one step down
#   toggle  click, record, click again
#   click   click only (tabs, buttons), nothing recorded
#   sleep   wait X seconds
# Prints each control with the parameter changes the editor sent for it.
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

while read -r kind x y name; do
    [ -z "$kind" ] && continue
    case "$kind" in
        \#*) continue ;;
        sleep) sleep "$x"; continue ;;
        click) $X click "$x" "$y"; sleep "$WAIT"; continue ;;
    esac
    start=$(($(wc -l < "$LOG") + 1))
    case "$kind" in
        wheel) $X scroll "$x" "$y" 1 ;;
        toggle) $X click "$x" "$y" ;;
    esac
    sleep "$WAIT"
    echo "$name: $(sent_since "$start")"
    case "$kind" in
        wheel) $X scroll "$x" "$y" -1 ;;
        toggle) $X click "$x" "$y" ;;
    esac
    sleep "$WAIT"
done
