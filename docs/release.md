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
   | Examples with a version | `README.md`, `crates/pave-cli/README.md`, `crates/pave-wasm/README.md` |
   | What is new, for users | The section `Unreleased` in `CHANGELOG.md`, which gets the version as its title and becomes the release notes |

2. Run the workflow `Release` by hand on that branch. The dry run is the default: it builds and checks everything and publishes nothing. It also asks crates.io for a short-lived token, so it shows if crates.io accepts the workflow at all.
3. Merge the pull request, and push a tag with the version on the merged commit: `git tag v0.2.0 && git push origin v0.2.0`.

The workflow then does these steps:

1. **Checks:** formatting, lints, tests, licences, and that the tag, the version and `CHANGELOG.md` agree.
2. **Programs:** builds `pave` for Windows, macOS and Linux, and scans a PDF with it on each of these systems, and on old versions of Linux.
3. **crates.io:** `scripts/publish-crates.sh --publish` publishes the crates that have a new version, each after the ones that it needs.
4. **npm:** builds `@nxf/pave-core`, runs the examples of its README in Chrome and Node.js, and publishes it with provenance.
5. **GitHub:** publishes the release with the notes, the programs and `SHA256SUMS.txt`.
6. **Docker and PyPI:** starts the workflow `Packages`, which packs the programs of the release as the image `ghcr.io/nullptrerror/pave` and as wheels of `pave-cli`, tests them, and publishes them. It can also be started by hand for a version that is released.

If a step fails, the later ones do not run. Correct the reason and run the failed jobs again. Crates that are already published are left out.

## After a release

Homebrew and Scoop read `Formula/pave.rb` and `bucket/pave.json` on `main`. They have the checksums of the archives, so they can only change after the release:

```sh
node scripts/install-files.mjs 0.3.1
```

Start the workflow `Speed` as well. Its log ends with a new `docs/speed.json`, from which `node scripts/speed.mjs` writes [Speed](speed.md).

Open a pull request with these files. The workflow `Install` then installs the version with Homebrew, Scoop, winget, pip, `cargo binstall` and the GitHub Action.

winget has its files in a repository of Microsoft. Write them into a folder, check them, and open a pull request for [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs) with nothing else in it. They belong into `manifests/n/NullPtrError/PAVE/<version>`.

```sh
node scripts/install-files.mjs 0.3.1 winget
winget validate --manifest winget
```

The GitHub Marketplace lists the action of a release if the box "Publish this Action to the GitHub Marketplace" is ticked. Only an owner of the repository can do this, on the page where a release is edited.

## Correct a release

A version on crates.io or npm cannot be replaced. If something is wrong with it, release a new one.

## Who may publish

There are no stored tokens. crates.io, npm and PyPI trust a workflow of `nullptrerror/pave-core` (trusted publishing). An owner of the packages sets this up once on each website:

| Package | Workflow | Where |
| --- | --- | --- |
| `pave-lopdf`, `pave-zune-jpeg`, `pave-core`, `pave-cli` | `release.yml` | crates.io, each crate: Settings, Trusted Publishing |
| `@nxf/pave-core` | `release.yml` | npmjs.com: Settings, Trusted Publisher, with permission to publish directly |
| `pave-cli` on PyPI | `packages.yml`, environment `pypi` | pypi.org: Your projects, Publishing |
| `ghcr.io/nullptrerror/pave` | `packages.yml` | Nothing to set up. GitHub knows its own workflows. |

On crates.io and npm, a new package has to be published by hand once, before trusted publishing can be set up. PyPI can do this before the first version ("pending publisher").

## Bundled libraries

`pave-lopdf` and `pave-zune-jpeg` are changed copies of `lopdf` and `zune-jpeg` in `vendor/`. They keep the licences and authors of the originals, and their `PATCHES.md` lists the changes. They have names of their own because crates.io does not accept a crate that needs changed copies of others.
