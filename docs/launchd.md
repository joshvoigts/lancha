# Launchd details

## Locations

New jobs can be saved to `~/Library/LaunchAgents`, `/Library/LaunchAgents`, or `/Library/LaunchDaemons`. Existing jobs can only be edited within the supported launchd directories.

## Plist editing

The form manages `Label`, `Program`, `ProgramArguments`, `RunAtLoad`, `KeepAlive`, `StartInterval`, `StartCalendarInterval`, `WorkingDirectory`, `StandardOutPath`, and `StandardErrorPath`. Other keys are preserved when a job is saved.

`ProgramArguments[0]` is `argv[0]`; Lancha writes the program there and appends the remaining arguments. If `Program` is absent, it reads the executable from `ProgramArguments[0]`.

Saving an already loaded job boots it out and bootstraps it again. Saving a new job only writes the plist; press **Load** to start it. A write that fails with permission denied is staged and installed as `root:wheel` with mode `0644`. System-domain commands are tried as the current user first and escalated through AppleScript only for permission errors.

## Schedules

`StartInterval` is a positive number of seconds. `StartCalendarInterval` supports month, day, weekday, hour, and minute fields. Blank fields match any value. Blank rows, including an existing empty calendar dictionary, are omitted because an empty dictionary would mean every minute. One trigger is written as a dictionary; multiple triggers are written as an array.

Valid ranges are month 1–12, day 1–31, weekday 0–7 (both 0 and 7 are Sunday), hour 0–23, and minute 0–59.

## Logs and macOS limitations

The log sheet shows selected `launchctl print` lines and up to 60 lines from each configured output file. For larger files, it reads only the final 512 KiB; if that chunk contains a newline, the first partial line is discarded. Non-regular files are skipped. Missing files or unknown jobs produce empty log output rather than an error.

launchd may not access programs, arguments, working directories, or logs in Desktop, Documents, Downloads, or cloud folders without Full Disk Access. Lancha checks these paths, including symlinks, and shows a warning when it detects them.

`/System/Library` entries are SIP-protected and are read-only in practice. `launchctl print-disabled system` needs root, so daemon disabled state may be shown as enabled unless Lancha is running as root.
