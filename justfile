bin := "smartimu-blewake"

default:
    @just --list

build:
    cargo build --bin {{bin}}

build-release:
    cargo build --release --bin {{bin}}

check:
    cargo check --bin {{bin}}

run:
    cargo run --bin {{bin}}

run-release:
    cargo run --release --bin {{bin}}

flash: run

flash-release: run-release

clippy:
    cargo clippy --bin {{bin}} -- -D warnings

objdump:
    cargo objdump --bin {{bin}} -- --disassemble --no-show-raw-insn

clean:
    cargo clean
