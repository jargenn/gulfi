#just manual: https://github.com/casey/just/#readme

_default:
    @just --list

# Build the gulfi binary, bundling the ui first
build: bundle
    cargo build --bin gulfi

machete:
    cargo machete

hack:
    cargo hack check --feature-powerset --no-dev-deps --exclude-no-default-features 

check:
    cargo clippy --workspace --all-targets --all-features --locked -- -D warnings

test:
    cargo nextest r --locked --all-features --all-targets --profile ci

test-ui: api-client
    pnpm --dir frontend exec vp test run

check-ui: api-client
    pnpm --dir frontend run check
    pnpm --dir frontend run typecheck

# Run the Svelte dev server proxying /api to a running gulfi backend
dev-ui backend="http://127.0.0.1:3000":
    GULFI_BACKEND_URL={{backend}} pnpm --dir frontend run dev

setup-hooks:
    git config core.hooksPath .githooks
    chmod +x .githooks/pre-commit

bundle:
    #!/usr/bin/env bash
    set -euo pipefail
    out_dir="static"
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

deny:
    cargo-deny --all-features check

audit:
    cargo audit

# Test the default Nix package build
nix-build:
    nix build .#default -L

# Test the static musl Nix package build and verify linking
nix-build-static:
    nix build .#static -L
    file ./result/bin/gulfi

# Regenerate docs/openapi.json from the compiled server routes
openapi:
    cargo run --bin gulfi -- openapi --output docs/openapi.json

# Generate TypeScript API schema types from docs/openapi.json
api-client:
    pnpm --dir frontend run generate:api

# Launch the interactive Tracey spec dashboard
tracey *args:
    #!/usr/bin/env bash
    set -euo pipefail
    tracey_bin="$(command -v tracey || echo "$HOME/.cargo/bin/tracey")"
    exec "$tracey_bin" web --open {{args}}

ci: check test machete audit deny bundle

