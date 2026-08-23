set shell := ["powershell.exe", "-NoProfile", "-Command"]

default:
    @just --list

check-sim:
    cargo check -p host-pc-sim --target x86_64-pc-windows-msvc

check:
    cargo check --workspace --target x86_64-pc-windows-msvc

check-firmware:
    cargo check --manifest-path apps/pose-esp32c6/Cargo.toml --target riscv32imac-unknown-none-elf
    cargo check --manifest-path apps/controller-esp32c6/Cargo.toml --target riscv32imac-unknown-none-elf

test:
    cargo test --workspace --target x86_64-pc-windows-msvc

run-sim:
    cargo run -p host-pc-sim --target x86_64-pc-windows-msvc

hil-preflight pose_port controller_port:
    powershell.exe -NoProfile -ExecutionPolicy Bypass -File tools/hil-preflight.ps1 -PosePort "{{pose_port}}" -ControllerPort "{{controller_port}}"

hil-preflight-default:
    powershell.exe -NoProfile -ExecutionPolicy Bypass -File tools/hil-preflight.ps1

flash-pose:
    cargo build --release --manifest-path apps/pose-esp32c6/Cargo.toml --target riscv32imac-unknown-none-elf
    espflash flash --chip esp32c6 -p COM3 apps\pose-esp32c6\target\riscv32imac-unknown-none-elf\release\pose-esp32c6

flash-controller:
    cargo build --release --manifest-path apps/controller-esp32c6/Cargo.toml --target riscv32imac-unknown-none-elf
    espflash flash --chip esp32c6 -p COM7 apps\controller-esp32c6\target\riscv32imac-unknown-none-elf\release\controller-esp32c6

clean:
    cargo clean
