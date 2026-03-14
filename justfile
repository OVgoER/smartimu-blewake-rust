pkg := "fw-esp32c6"
bin := "smartimu-blewake"

default:
    @just --list

build:
    cargo build -p {{pkg}} --bin {{bin}}

build-release:
    cargo build -p {{pkg}} --release --bin {{bin}}

check:
    cargo check -p {{pkg}} --bin {{bin}}

run:
    cargo run -p {{pkg}} --bin {{bin}}

run-release:
    cargo run -p {{pkg}} --release --bin {{bin}}

flash: run

flash-release: run-release

clippy:
    cargo clippy -p {{pkg}} --bin {{bin}} -- -D warnings

objdump:
    cargo objdump -p {{pkg}} --bin {{bin}} -- --disassemble --no-show-raw-insn

clean:
    cargo clean
