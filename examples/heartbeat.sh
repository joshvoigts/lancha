#!/bin/sh
# Timestamped test job; sleep keeps the PID visible.
# Keep logs outside protected and cloud folders.

echo "$(date '+%Y-%m-%d %H:%M:%S') tick from pid $$"
sleep 3
