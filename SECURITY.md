# Security

PAVE reads files that other people made. No PDF should make it crash, run without an end, use up the memory, or do anything but write a report. If you have a file that does, please tell us.

## Report a problem

**Please do not open a public issue.** Use [Report a vulnerability](https://github.com/nullptrerror/pave-core/security/advisories/new) instead. Only the maintainers can see it. Tell us:

- the version, and whether you use the command line, the npm package or the Rust crate
- the file, or how to make it
- what happens, and how much time or memory it takes

We answer as soon as we can. The [changelog](CHANGELOG.md) says which version corrects the problem, and thanks you if you like.

## Which versions get corrections

The newest one. Versions on crates.io and npm cannot be changed, so a correction is always a new version.

## What is a security problem, and what is not

- **It is one** if a file of a few MB takes more time or memory than [docs/limits.md](docs/limits.md) allows, or stops the program without an error message.
- **It is none** if a result is wrong, or a large file takes long. Please open an [issue](https://github.com/nullptrerror/pave-core/issues/new/choose) for these.
