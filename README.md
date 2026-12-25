# Lancha

Lancha is a lightweight macOS app for managing launchd jobs.

## Download

Download the latest app from the **Releases** tab on GitHub, then open `Lancha.app`.

## Features

- Browse LaunchAgents and LaunchDaemons.
- See live status and recent logs.
- Start, stop, restart, load, unload, enable, and disable jobs.
- Create and edit jobs and schedules.

## Quick start

1. Open Lancha.
2. Choose **All** for every job, or **Mine** for jobs labelled `com.<your-login>.`.
3. Select a job to edit it or view its logs.

> **Careful:** Lancha can stop jobs and change system configuration. macOS may ask for your password when modifying root-owned daemons.

Lancha supports macOS only. No Node.js or frontend build tools are required to use the app.

## Development

- [Build and test](docs/development.md)
- [Architecture](docs/architecture.md)
- [Launchd details](docs/launchd.md)

## License

MIT. See [LICENSE](LICENSE).
