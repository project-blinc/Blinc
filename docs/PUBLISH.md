# Publishing the crates

The script `scripts/publish_crates.py` decides which crates are published and in what order. The
shell wrapper `scripts/publish-crates.sh` runs it. This page describes what the script does and
what to check before a release.

## Commands

Run the commands from the repository root.

```bash
scripts/publish-crates.sh              # print the order, change nothing
scripts/publish-crates.sh --dry-run    # package each crate and build it, upload nothing
scripts/publish-crates.sh --publish    # upload each crate, building it first
scripts/publish-crates.sh --publish --start-at blinc_app   # resume after a failure
```

The script waits 20 seconds between uploads. The option `--wait SECONDS` changes the pause.

## Which crates

The list is `RELEASE_CRATES` in `scripts/publish_crates.py`. It holds the framework crates, the
platform crates, `blinc_recorder`, the `blinc` facade and `blinc_cli`.

These crates are not published:

- The DSL crates: `blinc_dsl_core`, `blinc_dsl_macro` and `blinc_cn_dsl`.
- `blinc_runtime`, `blinc_debugger`, `blinc_test_suite` and `blinc_platform_harmony`.
- The examples and the tools.

The script refuses a release crate that has `publish = false`, or that needs a local crate which is
not in the list.

## Order

The script reads the dependencies of each crate from `cargo metadata` and puts every crate after
the crates it needs. It ignores dev-dependencies, so a crate can use a later crate in its tests.
It stops with an error on a cycle.

All release crates share the workspace version. Each dependency on another release crate must pin
that version, and the script checks it.

## Before a release

1. Make sure that the root `Cargo.toml` has no local `[patch]` block. Run
   `scripts/check-no-local-patch.sh`.
2. Make sure that the lock file resolves from a fresh clone. The workflow "Fresh resolve" does
   this.
3. Run `cargo semver-checks` for each crate against the last release. Write each break that it
   reports, and each change to a type that was `#[non_exhaustive]`, in the changelog of the
   crate and in the migration page of the book.
4. Update the version in the workspace `Cargo.toml` and in the version pin of each internal
   dependency.
5. Run `scripts/publish-crates.sh --dry-run`. If a release crate that a crate needs is not on
   crates.io at the new version, the dry run fails for that crate. For a first upload, the dry
   run passes only up to the first crate with an unpublished need. Publish in order, and make
   sure that each crate builds from the registry before the next upload.
6. Make sure that a consumer that uses only the `blinc` facade, and one that renames it, build
   against the uploaded crates.

An archive made with `--no-verify` is not a registry check.

## Metal builds from crates.io

The workspace patches `wgpu-hal` to `third_party/wgpu-hal`. A crate that depends on `blinc_gpu`
from crates.io does not get the patch, so it uses the published `wgpu-hal`. See
`third_party/wgpu-hal/BLINC.md` for the two changes that it carries.
