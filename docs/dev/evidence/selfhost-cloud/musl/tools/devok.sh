#!/bin/bash
# devok.sh <where>: /dev/null must be the device, before and after every run (a tool that writes by rename replaces it: rustc -o does)
[ "$(stat -c %F /dev/null)" = "character special file" ] && exit 0; echo "STOP: /dev/null is no device ($1, $(date +%T))" >&2; exit 99
