default:
    @just --list

setup:
    cargo fetch --locked

build:
    cargo build --release --locked

fmt:
    cargo fmt --all

fmt-check:
    cargo fmt --all -- --check

lint:
    cargo clippy --all-targets --locked -- -D warnings

test:
    cargo test --locked

test-affected base="HEAD":
    @if git diff --quiet {{base}} -- Cargo.toml Cargo.lock src tests assets skills; then echo "No affected tests"; else just test; fi

coverage:
    docker build -t agent-snip-live tests/live
    cargo llvm-cov --locked --fail-under-lines 90 -- --include-ignored

check: fmt-check lint test

run *args:
    cargo run --locked -- {{args}}

run-ai *args:
    AGENT=1 cargo run --locked -- {{args}}

static:
    cargo build --release --locked --target $(uname -m)-unknown-linux-musl

test-live backend: static
    docker build -t agent-snip-live tests/live
    docker run --rm -v "$PWD/target/$(uname -m)-unknown-linux-musl/release/agent-snip:/usr/local/bin/agent-snip:ro" -v "$PWD/tests/live:/tests:ro" agent-snip-live sh /tests/session.sh {{backend}}

test-bare: static
    docker run --rm -v "$PWD/target/$(uname -m)-unknown-linux-musl/release/agent-snip:/usr/local/bin/agent-snip:ro" -v "$PWD/tests/fixtures:/fixtures:ro" -v "$PWD/tests/live:/tests:ro" debian:bookworm-slim sh /tests/bare.sh

test-macos: build
    sh tests/live/macos.sh

test-android serial: build
    sh tests/live/android.sh {{serial}}

# Remove ignored, reinstallable outputs and expired scratch files
clean:
    #!/bin/sh
    set -eu
    git config --no-includes --file .cleanup --list >/dev/null
    targets=$(git config --no-includes --file .cleanup --get-all clean.path) || test "$?" -eq 1
    printf '%s\n' "$targets" | while IFS= read -r target; do
        case "$target" in
            '') continue ;;
            /*|../*|*/../*|*/..|..|.|./*|*/./*) exit 1 ;;
            */) [ -d "$target" ] && [ ! -L "${target%/}" ] || continue ;;
            *) [ -f "$target" ] && [ ! -L "$target" ] || continue ;;
        esac
        git --literal-pathspecs clean -fdX -- "$target"
    done
    if [ -d .tmp ] && [ ! -L .tmp ] && git check-ignore -q -- .tmp/; then
        find .tmp -xdev -mindepth 1 -maxdepth 1 -type f -mtime +0 -ctime +0 \
            -exec git --literal-pathspecs clean -fX -- {} +
    fi
