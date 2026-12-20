---
status: accepted
---

# Tell the player a newer version is out: an opt-in check of a release file

The plugin ships through GitHub releases (ADR 0008), and nothing tells a player that a newer one exists. This ADR adopts the design from Open Bass Pedalboard (its ADR 0051), which the other Open plugins share, for the tuner.

## Decision

- **Off by default.** The check runs only when the player turns on **Check for updates** in the update menu at the foot of the window. The menu says what is sent. The setting lives in a small per-user file, `update.json` in the app-data folder (`open-guitar-tuner`), not in a host parameter, so it isn't saved in each session and doesn't show in automation lists.
- **Where the version comes from:** `releases/latest/download/latest.json`, a small file the release job writes beside the zips (`version`, `tag`, `url`, `published`). GitHub's REST API is the fallback only if that file is missing, since its unauthenticated limit is 60 requests an hour per address.
- **When:** at most once a day, from a background thread started when the editor opens. A failed attempt counts, so an offline machine doesn't retry on every open. A 5-second timeout, a 64 KiB limit on the body, and every error is silent.
- **What it sends:** a fixed `User-Agent: OpenGuitarTuner/<version>` and nothing else. No host, OS, DAW or install ID.
- **What it shows:** a line in the update menu, **New version**, with **Open release page**, **Skip this version** and **Dismiss**. It never downloads or installs anything, and the URL must start with this repository's prefix.
- **HTTP:** `ureq` 3 (MIT or Apache-2.0, GPL-compatible), with rustls and the default features. `serde`, `serde_json` and `dirs` are the usual MIT or Apache-2.0 crates.

## Consequences

- Players who never turn it on make no request. The plugin's audio and the editor's painting never wait for the check: the result is one value the editor reads without blocking.
- `build.yml` writes `release/latest.json` from the release's own version, so the file can't run ahead of the release it describes.
- A binary-size cost for `ureq` is not measured here. That is still open.
- The redirect from `releases/latest/download/latest.json` is GitHub's documented behaviour; it is confirmed by the first release that carries the file.
- Sandboxed hosts and offline machines see no notice, which is the same as no update.
