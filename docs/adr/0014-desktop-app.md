---
status: accepted (built)
---

# The desktop app is a small eframe program of its own, released beside the plugins

Tuning shouldn't need a DAW. `tuner-mic/` is a desktop app that opens a microphone or audio interface with cpal, feeds the plugin's analyzer, and draws its own window with eframe. CI builds it with `installer/app/package.sh` on all three systems, and every release carries `open-guitar-tuner-app-windows.zip`, `open-guitar-tuner-app-macos-universal.zip` (`Guitar Tuner.app`) and `open-guitar-tuner-app-linux.tar.gz`.

## Considered Options

- **Ship the plugin's `tuner-standalone` binary:** it asks the device for a fixed format that some inputs refuse, and picks the input from a command-line argument.
- **Add the app to the installers:** their checkboxes are plugin formats. The app is one file (or one `.app`) that runs from anywhere.

## Consequences

- The app draws its own window, so a change to the plugin's editor doesn't reach it. A new tuning has to be added to `TUNING_CHOICES` too.
- The app isn't signed with a publisher certificate, so Windows and macOS warn the first time (see the README).
- `Guitar Tuner.app` has the identifier `com.hamelatoire.open-guitar-tuner.app`. macOS ties the microphone permission to it, so don't change it.
- The release waits for the app build, so a failing one blocks the release.
