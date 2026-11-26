#!/bin/sh
# A deliberately boring launchd test job: one timestamped line per run, then a
# short nap so the PID column has something to show.
#
# Point the job's StandardOutPath at a file and tail it; nothing else happens,
# so this is safe to leave loaded. Handy edits for poking at the app:
#
#   exit 3          -> the row turns red and Exit shows 3
#   no sleep        -> the PID blinks past instead of lingering
#
# Keep a copy outside ~/Desktop, ~/Documents, ~/Downloads and cloud folders:
# jobs that read from those trip macOS's privacy prompts and fail confusingly.

echo "$(date '+%Y-%m-%d %H:%M:%S') tick from pid $$"
sleep 3
