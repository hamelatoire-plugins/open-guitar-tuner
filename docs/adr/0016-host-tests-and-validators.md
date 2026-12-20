---
status: accepted
---

# Host checks: the readings don't depend on the host's block size, and validators run in CI

Hosts hand the plugin audio in blocks of any size, and a plugin can give different output for the same input at different block sizes. This ADR adopts the host checks from Open Bass Pedalboard (its ADR 0069, and the fix recorded in its v0.6.2) for the tuner, and the validators in CI.

## Decision

- **Block size.** `src/host_tests.rs` feeds the measurement the same samples in blocks of 1, 7, 64, 441, 480, 1024 and 4096 frames and requires the readings after every sample to be bit-identical to a block of 512. The measurement (`src/measure.rs`) has no per-block state: `process` calls it once per frame.
- **Stiff strings.** The same file checks that a stiff bass string reads within half a cent once the stretch fit has settled (ADR 0019), that the fit waits for its window, and that silence clears the note and the fit.
- **Latency.** The tuner reports no latency and has no parameter that changes it, so the rule in Open Bass Pedalboard's ADR 0078 (report latency only from `activate()`) doesn't apply and nothing is added.
- **Validators.** A `validate` job runs `clap-validator` 0.4.1 on the CLAP bundle (Windows and Linux) and `pluginval` 1.0.4 at strictness 5 on the VST3 bundle (Windows). The job is non-blocking (`continue-on-error`) and is not in the ruleset. Archives are unpacked with PowerShell `Expand-Archive` on Windows, since the Windows runner has no `unzip`. `auval` stays in the macOS build.

## Consequences

- A failing validator shows on the pull request without blocking the merge. When it fails, the log names the failing tests, and those are the things to fix.
- The host matrix (Logic, Reaper, Bitwig and so on) is still a hand test. Nothing here runs the plugin inside a host.
- Validator versions are pinned in `build.yml`; updating one means checking its own help text first.
