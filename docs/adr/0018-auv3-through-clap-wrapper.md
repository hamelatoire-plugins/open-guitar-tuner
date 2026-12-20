---
status: accepted
---

# A macOS AUv3, wrapped by clap-wrapper like the AUv2

Some hosts load only AUv3 extensions, and an AUv3 runs out of process in its own sandbox. This adopts Open Bass Pedalboard's ADR 0073: the AUv3 is the same universal CLAP as the AUv2, wrapped a second time by clap-wrapper v0.18.0, with no Rust changes.

## Decision

- `au/CMakeLists.txt` adds an appex target, `tuner_auv3`, and a host app, `tuner_auv3_app`. These exist only under the Xcode generator, which clap-wrapper needs to link an appex. `au/build-auv3.sh` configures with `-G Xcode` and writes `target/bundled/Tuner AUv3.app`. It needs Xcode itself. Its deployment target is macOS 12 (`AUV3_DEPLOYMENT_TARGET`), since Xcode 27 refuses lower targets for the appex even though clap-wrapper's code needs macOS 11.
- The script copies the CLAP into the appex and signs from the inside out, with `au/auv3.entitlements`. The entitlements allow the sandbox and network client access (the update check, ADR 0015). The tuner loads no files, so it has no file-access entitlement.
- `au/clap-wrapper-main-thread.patch` is applied to both Audio Units. It makes clap-wrapper's CLAP thread check answer for AppKit's main thread only, so nice-plug queues editor work instead of running it on the XPC thread.
- Identities, permanent like the AUv2's (ADR 0010):
  - AUv2: `Tunr` (unchanged).
  - AUv3: subtype `Tun3`, manufacturer `Hmlt`, type `aufx`. Its own subtype keeps the two from being chosen for the same saved project.
  - Host app: `com.hamelatoire.tuner-auv3`. The appex: `com.hamelatoire.tuner-auv3.extension`, as clap-wrapper requires.
- CI builds the app on the macOS job, registers its extension with `pluginkit`, and runs `auval -v aufx Tun3 Hmlt`.

## Consequences

- The macOS installer does not offer an AUv3 choice yet. The AUv3 ships in the plugins zip with the AUv2, as the app does.
- Builds are ad-hoc signed like the other formats. A player may need to open the host app once from `/Applications` before hosts list the AUv3.
- A clap-wrapper bump changes both wrappers and must carry the patch. Check `auval` for both.
- The AUv3 has not been run in a host here; the first CI run is its first `auval` check.
