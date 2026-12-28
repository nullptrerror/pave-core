# Contributing

Thank you for your help. PAVE is meant to be quick, to give the same result on every system, and to be maintained by the people who use it. The most useful things are files with a wrong result, and corrections for them.

## Report a wrong result

[Send the PDF](https://github.com/nullptrerror/pave-core/issues/new?template=1-pdf.yml), and if you can, the `id` of the finding, such as `heading-levels/skipped`, and why it is wrong. A small file that shows only this helps the most. Issues are public, so **do not attach a file with personal or confidential content**. If you cannot send the file, describe it: which program made it, and what is special about the place.

## Add a PDF to the tests

A file that you made, or that has a free licence, can become a test. Put it into [`fixtures/submitted`](fixtures/submitted/README.md) with a few lines about it, and open a pull request. You need no Rust, and the mistake does not have to be solved.

## Add documents

PAVE is only as good as the documents that it is measured with. [About 500 real ones](docs/accuracy.md#real-documents) are public files on GitHub, and most are in English. Do you know a repository in which an agency, a school or an organisation publishes PDFs, best of all in another language? Name it in [an issue](https://github.com/nullptrerror/pave-core/issues/new/choose), or add its documents yourself:

1. `cargo build --release -p pave-core --example page_tags`
2. `node scripts/accuracy-source.mjs owner/repository` puts six of its documents into [`accuracy/documents.json`](accuracy/documents.json). A hash of the names chooses them, so that nobody takes those that PAVE is good at. The files stay where they are: we only keep their addresses.
3. Look at each one. Delete the line of a document that is about private persons.
4. Open a pull request. The checks fail until veraPDF has looked at the documents as well. With Docker, `node scripts/accuracy-verapdf.mjs` does that. Without it, leave it to us.

## Look at a page

No program can say whether a warning such as "this line looks like a heading" is right. Somebody has to look. An AI assistant did so for [more than 500 places](docs/accuracy.md#findings-that-only-pave-has), and the page says how many of them a person has checked.

**The shortest way:** answer one of the seven questions in [this issue](https://github.com/nullptrerror/pave-core/issues/256). Or take a place yourself:

1. Open [`accuracy/judged.json`](accuracy/judged.json) and take any line. It names a public PDF, a page, and the place as left, bottom, right and top in points from the lower left corner of the page.
2. Look at the page. Would you change something there to make the document accessible, and does the finding say what?
3. If you see it in another way, say so in [this issue](https://github.com/nullptrerror/pave-core/issues/228), or change `is` and `why` in a pull request. If you agree, that helps as well: add `"checked": "your name on GitHub"` to the line.

This takes a few minutes, and no code.

### What does PAVE miss?

Nobody can ask a program what it does not see. So [some pages that were drawn by chance](docs/accuracy.md#mistakes-on-whole-pages) have a list of everything that is wrong there, written down **before** a look at the report. The more pages, the better we know where to go on.

1. Take any page of [`accuracy/pages.json`](accuracy/pages.json).
2. Look at the page and at its tags. Any program that shows tags will do, or this one: `cargo run --release -p pave-core --example page_tags -- document.pdf 3` for page 3. Do not scan it with PAVE yet.
3. Is something missing in the list, or is something in it no mistake? Change it. Then add `"checked": "your name on GitHub"` to the page.

For new pages, `node scripts/accuracy-draw.mjs` says which ones are next, so that nobody chooses those that PAVE is good at.

Each mistake has a `kind`, which the start of the file explains, and its place as left, bottom, right and top. GitHub counts what PAVE finds as soon as you open the pull request.

## Solve something from the list

[What is not right yet](docs/accuracy.md#what-is-not-right-yet) lists the public test files with a mistake that PAVE does not find, and says why. Take any of them. Those with a number have an issue with more help. You can see whether it worked without asking anybody:

```sh
node scripts/check.mjs --accuracy
```

This needs Rust and Node.js and shows each file whose result is another one than before. If the right ones changed, run it again with `--what "what you changed"` and commit the result. Your change is then a line in the [history](docs/accuracy.md#progress), with its date.

If a file or a difference is solved, the program names the line to delete in `accuracy/reasons.json`. If there is a new difference to veraPDF, look at the document and add what you found out to that file. That is useful without any code, too: if you think that one of [the reasons](docs/accuracy.md#why-they-differ) is wrong, open an issue.

[Places to solve](docs/accuracy.md#places-to-solve) lists findings that are wrong in real documents. Each one is a false alarm that a user would see, so solving one helps at once.

[Nothing yet](docs/coverage.md#nothing-yet) lists the ways to break PDF/UA-1 and the criteria of WCAG for which PAVE has no finding at all. For most of them only a person can decide, but a warning about a typical case helps already. Start with a PDF that shows one.

A change that finds a mistake but fails a right file is not better. If one cannot be had without the other, say so in the pull request, and we look for a way together.

## Contributions with AI

They are welcome, also from agents that work on their own. The same rules count as for everybody. Please say what was tested, and answer questions about the change. [For AI assistants](docs/assistants.md#report-a-problem) has the details.

A file that crashes or blocks the program is different: see [SECURITY.md](SECURITY.md).

## Build and test

You need [Rust](https://rustup.rs). The version in `rust-toolchain.toml` is installed on the first build.

```sh
cargo build --release -p pave-cli
./target/release/pave document.pdf --text
```

With [Node.js](https://nodejs.org) 22 or later, one command prepares a change for a pull request:

```sh
node scripts/check.mjs
```

It formats the code, writes all generated files, runs Clippy and all tests, and shows which reports change. It does not matter where you start it, and it can run as often as you like. `--accuracy` also compares with the [public test files](docs/accuracy.md), which are a download of about 90 MB.

The WebAssembly package also needs [wasm-pack](https://github.com/wasm-bindgen/wasm-pack) and Node.js:

```sh
wasm-pack build crates/pave-wasm --target web --release --out-dir pkg
node scripts/prepare-npm-pkg.mjs --pkg-dir crates/pave-wasm/pkg
```

## Where things are

| Folder | |
| --- | --- |
| `crates/pave-core` | The checks. `src/rules` has a file for each topic, and `src/issues.rs` the list of all findings. |
| `crates/pave-cli` | The program `pave` |
| `crates/pave-wasm` | The npm package |
| `crates/pave-core/tests/fixture_suite` | The test documents, written in Rust |
| `fixtures` | These documents as PDFs, with the report of each, and in `submitted` the files that people sent |
| `accuracy` | The results for public test files. `node scripts/accuracy.mjs` measures them. |
| `docs/findings-fixes.json`, `docs/findings-why.json` | How to fix each finding, and why it matters to a reader. `node scripts/findings.mjs` writes `docs/findings.md` from both. |
| `docs/coverage.json` | The conditions of the Matterhorn Protocol and the criteria of WCAG. `node scripts/coverage.mjs` writes `docs/coverage.md` from it and the reports, and adds what is new to `accuracy/coverage.jsonl`. |
| `vendor` | Changed copies of two libraries |

## Change a check

1. Add a small document that shows the mistake to `crates/pave-core/tests/fixture_suite`, and one that is right.
2. Change the rule. Name the clause of the standard behind it, from ISO 14289, ISO 32000 or WCAG.
3. For a new finding, add its name to `RULES` in `src/issues.rs`, and write how to fix it into `docs/findings-fixes.json`. A new rule also needs a title and a reason in `docs/findings-why.json`.
4. Run `node scripts/check.mjs --accuracy`. It says what is missing. Look at each changed report: it is a change that users will see. If the figures for the public test files changed, and for the better, `--what "what you changed"` records them.
5. Add a line to `Unreleased` in `CHANGELOG.md` if users will notice the change.

Please keep these rules:

- **All files in the repository are made by us or have a free licence.** PDFs from elsewhere only go into `fixtures/submitted`, with their source and licence.
- **Do not copy from programs whose licence does not allow it.** Write checks from the text of the standards.
- **A damaged file is normal input.** Return an error or a finding, do not panic, and give each loop and each allocation a limit.
- **Every scan of a file gives the same report,** on every system, in the native program and in WebAssembly. The checks on GitHub compare the reports of all test documents on Linux, Windows and macOS.

## Pull requests

Give the title the form `fix(tables): ...` or `feat(report): ...` ([Conventional Commits](https://www.conventionalcommits.org)), because it becomes the commit message. The checks on GitHub have to pass.

Your contribution gets the licence of the project, the [Mozilla Public License 2.0](LICENSE).
