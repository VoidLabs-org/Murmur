set windows-shell := ["powershell.exe", "-NoLogo", "-NoProfile", "-Command"]
set dotenv-load

# List the available commands
default:
    @just --list

# Install JavaScript packages (run once after cloning)
setup:
    pnpm install --frozen-lockfile

# Start Postgres, Redis and Floci
up:
    docker compose up -d --wait

# Stop the local services; their data is kept
down:
    docker compose down

# Delete the debug builds to free disk space; the next build starts from scratch
clean:
    cargo clean --profile dev

# Run the API, gateway and desktop app together
[parallel]
dev: api gateway desktop

api:
    cargo run -p murmur-api

gateway:
    cargo run -p murmur-gateway

worker:
    cargo run -p murmur-worker

desktop:
    pnpm --filter @murmur/desktop tauri dev

# Regenerate the TypeScript types from crates/protocol
gen-types:
    node scripts/gen-types.mjs

# A database of its own, so that checking queries never touches local data
query_db := "postgres://murmur:murmur@127.0.0.1:5433/murmur_queries"

# Save the metadata of the SQL queries after changing one (needs `just up` and sqlx-cli)
prepare: query-db
    cargo sqlx prepare --workspace --database-url {{query_db}}

# Fail if the saved query metadata is out of date
check-queries: query-db
    cargo sqlx prepare --workspace --check --database-url {{query_db}}

[private]
query-db:
    cargo sqlx database reset -y --source migrations --database-url {{query_db}}

# Format everything
fmt:
    cargo fmt --all
    pnpm format

# Run every linter and the type checker
lint:
    cargo fmt --all --check
    cargo clippy --workspace --all-targets -- -D warnings
    pnpm format:check
    pnpm lint
    pnpm typecheck

# Run all tests (needs `just up` first)
test:
    cargo test
    pnpm test

# Check dependency licences and security advisories (needs cargo-deny)
deny:
    cargo deny check

# Everything CI checks, except the installer build
check: lint check-queries test deny
    node scripts/gen-types.mjs --check
