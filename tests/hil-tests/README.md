# HIL Tests

This directory is the independent hardware-in-the-loop verification asset required by
`docs/componentized-architecture-plan.md`.

It verifies the real node / host firmware by checking UART log captures emitted by actual
ESP32 boards and connected peripherals. It is not a deterministic double harness.

## Physical Fixture

See [`fixtures/WIRING.md`](fixtures/WIRING.md) for the required wiring and devices.

## Stable HIL Markers

The firmware emits stable log markers prefixed with `HIL `, for example:

- `HIL node.motion_wake`
- `HIL node.advertising_started`
- `HIL node.config_patch_applied sequence=...`
- `HIL host.local_pose_ready`
- `HIL host.node_telemetry_received`
- `HIL host.servo_target_published angle=...`

## Scenario Files

Real-hardware verification scenarios live under [`scenarios/`](scenarios).

- `01-node-wake-report.toml`
- `02-node-link-failure.toml`
- `03-node-config-patch.toml`
- `04-host-servo-output.toml`
- `05-persisted-restart.toml`
- `06-deep-sleep-rewake.toml`

## Running the Verifier

1. Flash the real node / host firmware.
2. Capture UART logs from both boards into files.
3. Run the verifier against one scenario.

Example:

```powershell
cargo run -p hil-tests --bin verify-hil --target x86_64-pc-windows-msvc -- \
  tests/hil-tests/scenarios/01-node-wake-report.toml \
  captures/node.log \
  captures/host.log
```

Or via `just`:

```powershell
just verify-hil tests/hil-tests/scenarios/01-node-wake-report.toml captures/node.log captures/host.log
```

## Self-checks

The crate also contains host-side parser/verifier unit tests:

```powershell
just test-hil
```
