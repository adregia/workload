# Run `just` to list the recipes. Install just with `cargo install just`
# or `brew install just`.

hide_local_paths := 'export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo --remap-path-prefix=$(rustc --print sysroot)=/rust"'

# List the recipes.
default:
    @just --list --unsorted

# Install the tools the other recipes need. Safe to run again.
setup: && wasm-bindgen
    cargo --version
    rustup toolchain install nightly --profile minimal
    cargo install --locked cargo-llvm-cov cargo-deny cargo-insta cargo-fuzz

# Run every CI check except the minimum-Rust-version build and fuzzing.
check: fmt-check lint test coverage wasm-test uniffi-test upstream-names core-deps versions deny

# Format the code.
fmt:
    cargo fmt --all

# Fail if the code isn't formatted.
fmt-check:
    cargo fmt --all --check

# Run Clippy, treating warnings as errors.
lint:
    cargo clippy --workspace --all-targets -- -D warnings

# Run every test, the examples in doc comments included.
test:
    cargo test --workspace --locked

# Run the conformance cases in `conformance/`.
conformance:
    cargo test -p workload --test conformance --locked

# Check program models, resolved programs, completed workouts, athlete settings, pieces of program text, and structure edits from the conformance cases and schema fixtures against `schemas/`.
schema:
    cargo test -p workload --test schema --locked

# Verify every example in `docs/guide.md` against the parser, resolver, and write-back engine.
guide:
    cargo test -p workload --test guide --locked

# Run the oracle comparer's own tests, which don't need a Liftosaur checkout.
oracle-selftest:
    cargo test -p workload --test oracle --locked

# Install the wasm-bindgen CLI into `target/wasm-bindgen`, at the version of the crate in Cargo.lock.
wasm-bindgen:
    #!/bin/sh
    set -eu
    crate=$(cargo pkgid --locked wasm-bindgen)
    cargo install --locked --root target/wasm-bindgen --version "=${crate##*@}" wasm-bindgen-cli

_wasm-build crate out *flags: wasm-bindgen
    #!/bin/sh
    set -eu
    {{hide_local_paths}}
    cargo build --locked -p {{crate}} --profile wasm --target wasm32-unknown-unknown --target-dir target
    rm -rf {{out}}
    target/wasm-bindgen/bin/wasm-bindgen --target web --remove-name-section --out-dir {{out}} {{flags}} \
        target/wasm32-unknown-unknown/wasm/{{replace(crate, "-", "_")}}.wasm

# Build the npm package in crates/workload-wasm. Needs Node.js.
wasm: (_wasm-build "workload-wasm" "crates/workload-wasm/dist" "--no-typescript")
    #!/bin/sh
    set -eu
    cp LICENSE-APACHE LICENSE-MIT crates/workload-wasm/
    cd crates/workload-wasm
    npm ci --ignore-scripts --no-audit --no-fund --prefer-offline
    npm run types

# Build the npm package, then run its tests and check its types.
wasm-test: wasm
    cd crates/workload-wasm && npm test

# Install the npm dependencies of crates/workload-uniffi, and build the ubrn binding generator that they include into `target/ubrn`. Needs Node.js.
ubrn:
    #!/bin/sh
    set -eu
    package=crates/workload-uniffi
    (cd $package && npm ci --ignore-scripts --no-audit --no-fund --prefer-offline)
    RUSTFLAGS=--cap-lints=warn CARGO_PROFILE_DEV_DEBUG=false cargo build --target-dir target/ubrn \
        --manifest-path $package/node_modules/uniffi-bindgen-react-native/crates/ubrn_cli/Cargo.toml

_uniffi-bindings: ubrn
    #!/bin/sh
    set -eu
    cargo build --locked -p workload-uniffi --target-dir target
    ubrn="$PWD/target/ubrn/debug/uniffi-bindgen-react-native"
    library="$PWD/target/debug/libworkload_uniffi.a"
    cd crates/workload-uniffi
    rm -rf dist
    "$ubrn" generate wasm bindings --no-format --library --ts-dir dist/web --cpp-dir ../workload-uniffi-web/src "$library"
    "$ubrn" generate jsi bindings --no-format --library --ts-dir dist/native/bindings --cpp-dir cpp/generated "$library"
    "$ubrn" generate jsi turbo-module --config ubrn.config.yaml workload_uniffi

# Build the npm package in crates/workload-uniffi for the Web and Node.js, and generate its code for iOS and Android. Needs Node.js.
uniffi: _uniffi-bindings (_wasm-build "workload-uniffi-web" "crates/workload-uniffi/dist/web/wasm-bindgen" "--out-name index")
    cp LICENSE-APACHE LICENSE-MIT crates/workload-uniffi/
    cd crates/workload-uniffi && npm run build

# Build the npm package in crates/workload-uniffi with the library for Android in it. Needs Node.js, and the Android NDK in `ANDROID_NDK_HOME`.
uniffi-android: uniffi
    #!/bin/sh
    set -eu
    cargo install --locked --root target/cargo-ndk --version =4.1.2 cargo-ndk
    rustup target add aarch64-linux-android x86_64-linux-android
    export PATH="$PWD/target/cargo-ndk/bin:$PATH"
    export ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-${ANDROID_HOME:-$HOME/Android/Sdk}/ndk/27.1.12297006}"
    {{hide_local_paths}}
    ubrn="$PWD/target/ubrn/debug/uniffi-bindgen-react-native"
    cd crates/workload-uniffi
    "$ubrn" build android --config ubrn.config.yaml --and-generate --release

# Build the npm package in crates/workload-uniffi with the library for iOS in it. Needs Node.js, and a Mac with Xcode.
uniffi-ios: uniffi
    #!/bin/sh
    set -eu
    rustup target add aarch64-apple-ios aarch64-apple-ios-sim
    {{hide_local_paths}}
    ubrn="$PWD/target/ubrn/debug/uniffi-bindgen-react-native"
    cd crates/workload-uniffi
    "$ubrn" build ios --config ubrn.config.yaml --and-generate --release

# Build the npm package in crates/workload-uniffi with the libraries for iOS and Android in it, pack it into the folder `out`, and fail if the tarball lacks a file that an app needs. Only a Mac can build the library for iOS, so for a package without it, run `just uniffi-pack android`.
uniffi-pack platforms="android ios" out="target/uniffi-pack":
    #!/bin/sh
    set -eu
    platforms={{quote(platforms)}}
    out={{quote(out)}}
    libraries=android/src/main/jniLibs
    framework=WorkloadUniffiFramework.xcframework
    needs="index.js index.d.ts index.native.ts api.js cpp/generated/workload_uniffi.cpp dist/native/index.tsx
        dist/web/workload_uniffi.js dist/web/wasm-bindgen/index.js dist/web/wasm-bindgen/index_bg.wasm
        android/build.gradle $libraries/arm64-v8a/libworkload_uniffi.a $libraries/x86_64/libworkload_uniffi.a"
    builds=uniffi-android
    case $platforms in
        android) ;;
        "android ios")
            needs="$needs WorkloadUniffi.podspec ios/WorkloadUniffi.mm $framework/Info.plist
                $framework/ios-arm64/libworkload_uniffi.a $framework/ios-arm64-simulator/libworkload_uniffi.a"
            if [ {{os()}} != macos ]; then
                echo "error: only a Mac can build the library for iOS. For a package without it, run 'just uniffi-pack android'." >&2
                exit 1
            fi
            builds="$builds uniffi-ios" ;;
        *) echo "error: the platforms must be 'android ios' or 'android', not '$platforms'." >&2; exit 2 ;;
    esac
    rm -rf crates/workload-uniffi/$libraries crates/workload-uniffi/$framework
    "{{just_executable()}}" $builds

    mkdir -p "$out"
    out=$(cd "$out" && pwd)
    tarball="$out/$(cd crates/workload-uniffi && npm pack --silent --pack-destination "$out")"
    packed=$(tar -tzf "$tarball")
    missing=$(for file in $needs; do echo "$packed" | grep -qxF "package/$file" || echo "  $file"; done)
    if [ -n "$missing" ]; then
        rm "$tarball"
        echo "error: the package for $platforms is incomplete, so its tarball was deleted. It lacks:" >&2
        echo "$missing" >&2
        exit 1
    fi
    echo "$tarball has the libraries for $platforms ($(($(wc -c < "$tarball"))) bytes, $(($(echo "$packed" | wc -l))) files)."

# Build crates/workload-uniffi for a platform (`android`, `ios`, or `web`), run its example app there, and fail unless the app gets the same results as Node.js (see the README in `example`).
uniffi-example platform:
    "{{just_executable()}}" {{ if platform == "web" { "uniffi" } else { "uniffi-" + platform } }}
    node crates/workload-uniffi/example/prove.mjs {{quote(platform)}}

# Build both npm packages, then run the tests of crates/workload-uniffi and check that it has the same types as crates/workload-wasm.
uniffi-test: wasm uniffi
    cd crates/workload-uniffi && npm test

# Run the unit and CLI tests, not the conformance cases, and fail if coverage is below 100%.
coverage:
    cargo llvm-cov --workspace --locked --lib --test cli \
        --fail-under-lines 100 --fail-under-regions 100 --fail-under-functions 100

# Fail if crates/workload has any normal or build dependency.
core-deps:
    #!/bin/sh
    set -eu
    deps=$(cargo tree -p workload -e normal,build --depth 1 --prefix none | tail -n +2)
    if [ -n "$deps" ]; then
        echo "crates/workload must have no dependencies, found:"
        echo "$deps"
        exit 1
    fi
    echo "crates/workload has no dependencies."

# Fail if the crates, the npm packages, the specification, the grammar, and the lockfiles don't all have the same version. Needs Node.js.
versions:
    #!/bin/sh
    set -eu
    crates=$(cargo tree --workspace --locked --depth 0 --prefix none)
    expected=$(echo "$crates" | sed -n 's/^workload v\([^ ]*\).*/\1/p')
    status=0
    check() {
        if [ "$2" != "$expected" ]; then
            echo "error: $1 has version ${2:-(none found)}, but crates/workload has $expected." >&2
            status=1
        fi
    }
    for crate in $(echo "$crates" | sed -n 's/^\([^ ]*\) v\([^ ]*\).*/\1=\2/p'); do
        check "crates/${crate%=*}/Cargo.toml" "${crate#*=}"
    done
    for crate in workload workload-uniffi; do
        check "Cargo.toml ([workspace.dependencies] $crate)" "$(sed -n '/^\[workspace\.dependencies\]$/,/^\[/s/^'$crate' = .*version = "\([^"]*\)".*/\1/p' Cargo.toml)"
    done
    check fuzz/Cargo.lock "$(sed -n '/^name = "workload"$/{n;s/^version = "\(.*\)"$/\1/p;}' fuzz/Cargo.lock)"
    # release-please updates only the lines with its marker in these two files, so a missing marker fails too.
    check docs/spec.md "$(sed -n 's/^- \*\*Version:\*\* `\(.*\)` <!-- x-release-please-version -->$/\1/p' docs/spec.md)"
    check docs/grammar.ebnf "$(sed -n 's/^ \* Specification version : \(.*\) (x-release-please-version)$/\1/p' docs/grammar.ebnf)"
    for npm in crates/workload-uniffi crates/workload-wasm; do
        check $npm/package.json "$(node -p "require('./$npm/package.json').version")"
        check $npm/package-lock.json "$(node -p "require('./$npm/package-lock.json').version")"
        check "$npm/package-lock.json (packages[''])" "$(node -p "require('./$npm/package-lock.json').packages[''].version")"
    done
    if [ "$status" -eq 0 ]; then echo "Every version is $expected."; fi
    exit "$status"

# Fail if any file but oracle/upstream.js uses one of the upstream names that file lists.
upstream-names:
    #!/bin/sh
    set -eu
    harness=oracle/upstream.js
    names=$(sed -n '/^const NAMES_ONLY_THIS_FILE_MAY_USE = \[/,/^\];/p' "$harness" | grep -oE '"[^"]+"' | tr -d '"')
    if [ -z "$names" ]; then
        echo "error: $harness lists no upstream names." >&2
        exit 1
    fi
    for name in $names; do
        if [ "$(grep -cw -- "$name" "$harness")" -lt 2 ]; then
            echo "error: $harness lists $name but no longer uses it." >&2
            exit 1
        fi
    done
    status=0
    found=$(printf '%s\n' "$names" | git grep --untracked -n -w -F -f - -- . ":!$harness") || status=$?
    if [ "$status" -eq 0 ]; then
        echo "error: only $harness may use upstream names, found:" >&2
        echo "$found" >&2
        exit 1
    fi
    if [ "$status" -ne 1 ]; then
        echo "error: the search for upstream names failed (git grep exited with $status)." >&2
        exit 1
    fi
    echo "Only $harness uses upstream names."

# Check dependencies for advisories, licenses, and sources.
deny:
    cargo deny check

# Run each fuzz target for the given number of seconds, seeded with the conformance inputs and the schema fixtures.
fuzz seconds="60":
    #!/bin/sh
    set -eu
    host=$(rustc +nightly -vV | sed -n 's/^host: //p')
    for target in $(cargo +nightly fuzz list); do
        mkdir -p "fuzz/corpus/$target"
        cargo +nightly fuzz run --target "$host" "$target" "fuzz/corpus/$target" conformance crates/workload/tests/schema \
            -- -max_total_time={{seconds}}
    done

# Check write-back on every program and workout in a bound against the model of section 10 of the spec. Takes about a minute on 16 cores.
verify-write-back:
    cargo test --release -p workload --test write_back_exhaustive --locked -- --ignored --nocapture --test-threads=1

# Review changed snapshots and accept or reject each one.
review:
    cargo insta review

# Run the conformance cases and the recorded decisions (or the `.wkl` inputs under one other folder) through a local Liftosaur checkout, then compare Workload with the results (see "Oracle runs" in the README).
oracle upstream inputs="":
    #!/bin/sh
    set -eu
    cd "{{justfile_directory()}}"
    compare() {
        "{{just_executable()}}" _oracle-upstream {{quote(upstream)}} "$1" "$(realpath "$2")"
        WORKLOAD_ORACLE_RESULTS="{{justfile_directory()}}/target/oracle/$1.json" \
        WORKLOAD_ORACLE_INPUTS="$(realpath "$2")" \
            cargo test -p workload --test oracle --locked -- --exact workload_matches_the_oracle_results
    }
    if [ -n {{quote(inputs)}} ]; then
        compare inputs {{quote(inputs)}}
    else
        compare conformance conformance
        compare decisions oracle/decisions
    fi

# Run Liftosaur's built-in programs through a local Liftosaur checkout, then compare Workload with the results. Prints only the summary, since the report quotes the programs.
oracle-builtin upstream: (_oracle-upstream upstream "builtin")
    #!/bin/sh
    set -eu
    cargo test -p workload --test oracle --locked --no-run
    results="{{justfile_directory()}}/target/oracle/builtin.json"
    report="target/oracle/builtin.report.txt"
    rm -f "$report"
    status=0
    WORKLOAD_ORACLE_RESULTS="$results" \
        cargo test -p workload --test oracle --locked -q -- --exact workload_matches_the_oracle_results \
        >/dev/null 2>&1 || status=$?
    if [ ! -f "$report" ]; then
        echo "error: the comparison wrote no report. Rerun it to see why:" >&2
        echo "  WORKLOAD_ORACLE_RESULTS=$results cargo test -p workload --test oracle" >&2
        exit 1
    fi
    tail -n 1 "$report"
    echo "The full report is in $report."
    exit "$status"

_oracle-upstream upstream name inputs="":
    #!/bin/sh
    set -eu
    upstream=$(realpath {{quote(upstream)}})
    if [ ! -d "$upstream/node_modules" ]; then
        echo "error: $upstream has no node_modules. Run 'npm ci --ignore-scripts' and then 'npm run build:markdown' in it once (see \"Oracle runs\" in the README)." >&2
        exit 1
    fi
    if [ -n {{quote(inputs)}} ]; then set -- --inputs {{quote(inputs)}}; else set -- --builtin; fi
    out="{{justfile_directory()}}/target/oracle/{{name}}.json"
    node "{{justfile_directory()}}/oracle/upstream.js" --upstream "$upstream" --out "$out" "$@"
