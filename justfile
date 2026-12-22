# im_promise: async calls for immediate mode UIs.

# `just jobs=N <recipe>` caps build and test parallelism for that run; unset leaves CARGO_BUILD_JOBS and
# NEXTEST_TEST_THREADS as inherited.
jobs := ""
export CARGO_BUILD_JOBS := if jobs != "" { jobs } else { env_var_or_default('CARGO_BUILD_JOBS', num_cpus()) }
export NEXTEST_TEST_THREADS := if jobs != "" { jobs } else { env_var_or_default('NEXTEST_TEST_THREADS', 'num-cpus') }

# Bare `just` only lists the recipes
default:
    @just --list

# The tests. `just test`: all of them (test-all). `just test --changed`: only the crates changed against main and
# those depending on them.
test *flags:
    {{ if flags == "--changed" { "changedtests run" } else { just_executable() + " test-all " + flags } }}

# Unit and integration tests, then the doctests (nextest does not run those)
test-all:
    cargo nextest run --workspace --all-targets --all-features
    cargo test --workspace --doc --all-features

# spirit_level (its lints run rustfmt and clippy too), then the web build checked for wasm32
lint:
    spl check
    cargo clippy -p im_promise --target wasm32-unknown-unknown --features egui,derive -- -D warnings

# A library: nothing to put on PATH, install is a build check in the deploy profile
install:
    cargo build --workspace --profile deploy --all-features

# Bring this checkout up to main: refuses on local changes, then pull, build, test
deploy:
    test -z "$(git status --porcelain)" || { echo "local changes, refusing to deploy"; git status --short; exit 1; }
    git pull --ff-only
    just install
    just test
