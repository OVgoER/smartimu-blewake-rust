set shell := ["sh", "-c"]

target := "thumbv7m-none-eabi"

default:
    @just --list

build:
    cargo build --target {{target}}

check:
    cargo check --target {{target}}

nm: build
    rust-nm -C ./target/{{target}}/debug/deps/app-*.o | grep '[0-9a-f]* [^N] '

nm-raw: build
    rust-nm ./target/{{target}}/debug/deps/app-*.o

qemu: build
    /d/Applications/Scoop/apps/qemu/current/qemu-system-arm.exe \
        -cpu cortex-m3 \
        -machine lm3s6965evb \
        -gdb tcp::3333 \
        -S \
        -nographic \
        -kernel target/thumbv7m-none-eabi/debug/app

clean:
    cargo clean

objdump:
    cargo objdump --bin app -- -d --no-show-raw-insn

gdb:
    arm-none-eabi-gdb -q target/thumbv7m-none-eabi/debug/app -ex "target remote :3333"