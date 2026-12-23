# Release

A pushed tag `v*.*.*` releases a version with `.github/workflows/release.yml`. Pull requests and commits to `main` publish nothing.

## Make a release

1. Open a pull request that raises the version. All of these change together:

   | What | Where |
   | --- | --- |
   | Version of the crates and the npm package | `Cargo.toml`, `[workspace.package]` |
   | `pave-core` that the command line needs | `crates/pave-cli/Cargo.toml` |
   | Version of `pave-lopdf` or `pave-zune-jpeg`, if its sources changed since the last release | `vendor/<name>/Cargo.toml` and `crates/pave-core/Cargo.toml` |
   | Lock file | `Cargo.lock` |
   | What is new, for users | The section `Unreleased` in `CHANGELOG.md`, which gets the version as its title and becomes the release notes |

2. Run the workflow `Release` by hand on that branch. The dry run is the default: it builds and checks everything and publishes nothing. It also asks crates.io for a short-lived token, so it shows if crates.io accepts the workflow at all.
3. Merge the pull request, and push a tag with the version on the merged commit: `git tag v0.2.0 && git push origin v0.2.0`.

The workflow then does these steps:

1. **Checks:** formatting, lints, tests, licences, and that the tag, the version and `CHANGELOG.md` agree.
2. **crates.io:** `scripts/publish-crates.sh --publish` publishes the crates that have a new version, each after the ones that it needs.
3. **npm:** builds `@nxf/pave-core`, runs the examples of its README in Chrome and Node.js, and publishes it with provenance.
4. **GitHub:** builds the program `pave` for Windows, macOS and Linux, and publishes the release with the notes and `SHA256SUMS.txt`.

If a step fails, the later ones do not run. Correct the reason and run the failed jobs again. Crates that are already published are left out.

A version on crates.io or npm cannot be replaced. If something is wrong with it, release a new one.

## Who may publish

There are no stored tokens. crates.io and npm trust the workflow `release.yml` of `nullptrerror/pave-core` (trusted publishing). An owner of the packages sets this up once on each website:

| Package | Where |
| --- | --- |
| `pave-lopdf`, `pave-zune-jpeg`, `pave-core`, `pave-cli` | crates.io, each crate: Settings, Trusted Publishing |
| `@nxf/pave-core` | npmjs.com: Settings, Trusted Publisher, with permission to publish directly |

A new package has to be published by hand once, before trusted publishing can be set up.

## Bundled libraries

`pave-lopdf` and `pave-zune-jpeg` are changed copies of `lopdf` and `zune-jpeg` in `vendor/`. They keep the licences and authors of the originals, and their `PATCHES.md` lists the changes. They have names of their own because crates.io does not accept a crate that needs changed copies of others.
