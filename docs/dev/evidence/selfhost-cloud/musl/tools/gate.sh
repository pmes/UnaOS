#!/bin/bash
# gate.sh <cmd>: wait for load < 6, 6000 MB, 5 GB of disk, then run
until awk '{exit !($1<6)}' /proc/loadavg && [ $(free -m | awk 'NR==2{print $7}') -ge 6000 ] && [ $(df -Pm / | awk 'NR==2{print $4}') -ge 5000 ]; do sleep 5; done; exec "$@"
