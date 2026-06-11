set shell := ["powershell.exe", "-NoProfile", "-Command"]

default:
    @just --list

check-node:
    cargo check --manifest-path apps/node-esp32/Cargo.toml --target riscv32imac-unknown-none-elf --no-default-features --features chip-esp32c6

check-node-c3:
    cargo check --manifest-path apps/node-esp32/Cargo.toml --target riscv32imc-unknown-none-elf --no-default-features --features chip-esp32c3

check-host:
    cargo check --manifest-path apps/host-esp32/Cargo.toml --target riscv32imac-unknown-none-elf --no-default-features --features chip-esp32c6

check-host-c3:
    cargo check --manifest-path apps/host-esp32/Cargo.toml --target riscv32imc-unknown-none-elf --no-default-features --features chip-esp32c3

check-sim:
    cargo check -p host-pc-sim --target x86_64-pc-windows-msvc

test:
    cargo test -p smartimu-profile -p smartimu-host -p smartimu-node -p smartimu-protocol --target x86_64-pc-windows-msvc

test-hil:
    cargo test -p hil-tests --target x86_64-pc-windows-msvc

verify-hil scenario node_log host_log:
    cargo run -p hil-tests --bin verify-hil --target x86_64-pc-windows-msvc -- "{{scenario}}" "{{node_log}}" "{{host_log}}"

run-sim:
    cargo run -p host-pc-sim --target x86_64-pc-windows-msvc

clean:
    cargo clean
