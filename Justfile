#just manual: https://github.com/casey/just/#readme

_default:
    @just --list

run: build
    ./target/debug/gulfi serve --open

# Build the gulfi binary, bundling the ui first
build: bundle
    cargo build --bin gulfi

# Runs cargo fmt
fmt: 
    cargo fmt

watch: 
    watchexec -r -e rs -- cargo run --bin gulfi -- serve 

# Searches for unused dependencies
udeps:
    RUSTC_BOOTSTRAP=1 cargo udeps --all-targets --backend depinfo

# Runs cargo hack
hack:
    cargo hack check --feature-powerset --no-dev-deps --exclude-no-default-features 

# Runs clippy
check:
    cargo clippy --locked -- -D warnings -D clippy::unwrap_used 

# Runs the test suite
test:
    cargo nextest r --locked --all-features --all-targets --profile ci

# Builds the UI into gulfi_server/static
bundle:
    #!/usr/bin/env bash
    set -euo pipefail
    out_dir="gulfi_server/static"
    if [[ "${CI:-}" =~ ^(true|1|yes)$ || "${GITHUB_ACTIONS:-}" =~ ^(true|1|yes)$ ]]; then
        echo "Skipping frontend build in CI"
        mkdir -p "$out_dir"
        printf '<!DOCTYPE html><html><body><h1>Placeholder for CI</h1></body></html>' > "$out_dir/placeholder.html"
        echo "Placeholder created for CI at: $out_dir/placeholder.html"
        exit 0
    fi

    if ! command -v pnpm >/dev/null 2>&1; then
        echo "Error: pnpm is not installed or not in PATH" >&2
        exit 1
    fi

    echo "pnpm $(pnpm --version) — building frontend into $out_dir..."
    if [[ "${VERBOSE:-}" =~ ^(true|1|yes)$ ]]; then
        (cd frontend && pnpm build --outDir "../$out_dir")
    else
        (cd frontend && pnpm build --outDir "../$out_dir" >/dev/null)
    fi
    echo "Frontend build complete: $out_dir"

# Runs cargo-deny
deny:
    cargo-deny --all-features check

# Runs cargo-audit
audit:
    cargo audit

ci: fmt check test udeps audit deny bundle

validate-ci:
    circleci config validate
