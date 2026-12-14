#!/bin/bash
# Map the controls on Part 1's row of the MODX Performance Editor's
# "Performance Parts - General" page. The editor runs in Xephyr (:5) and
# talks to the MODX through `openmodx relay --log melas-map.log`; each
# control is moved, what the editor sent is read from the log, and the
# control is put back. Coordinates are Xephyr's screen, from a screenshot,
# with the editor window at 336,135.
cd "$(dirname "$0")/../.." || exit 1
export DISPLAY=:5
X=./target/release/xdrive
LOG=melas-map.log

sent_since() {
    tail -n +"$1" "$LOG" | grep 'editor>modx | F0 43 10' | awk -F'|' '{print $2}' | cut -c20-28 | sort -u | tr '\n' ' '
}

wheel() { # name x y
    local start
    start=$(($(wc -l < "$LOG") + 1))
    $X scroll "$2" "$3" 1; sleep 2.5
    echo "$1: $(sent_since "$start")"
    $X scroll "$2" "$3" -1; sleep 2.5
}

toggle() { # name x y
    local start
    start=$(($(wc -l < "$LOG") + 1))
    $X click "$2" "$3"; sleep 2.5
    echo "$1: $(sent_since "$start")"
    $X click "$2" "$3"; sleep 2.5
}

wheel "Pan" 785 440
wheel "Note Shift" 858 440
wheel "Reverb" 933 440
wheel "Variation" 998 440
toggle "Ins" 1053 438
toggle "InsA" 1087 438
toggle "InsB" 1121 438
toggle "ARP" 1551 438
toggle "Mute" 647 438
toggle "Solo" 672 438
