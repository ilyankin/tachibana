# Security Policy

## Current releases

For reports about the 2.1 release, include the exact version of each affected component.
The [Rust library](https://crates.io/crates/tachibana) and
[CLI](https://github.com/ilyankin/tachibana/releases/tag/v2.1.0) use `2.1.0`.
The [browser package](https://www.npmjs.com/package/@ilyankin/tachibana) uses `0.4.0`.

## Earlier versions

| Package / Version | Supported |
|---|---|
| `tachibana` `1.0.x` (crates.io) | Yes |
| `@ilyankin/tachibana` `0.1.x` (npm) | Yes |
| `< 1.0.0` (`tachibana`) | No |

## Reporting a Vulnerability

Report security issues privately through
[GitHub Private Vulnerability Reporting](https://github.com/ilyankin/tachibana/security/advisories/new).
Do not open a public issue or pull request for an undisclosed vulnerability.

Include:

- Affected package (`tachibana`, `tachibana-cli`, `tachibana-sudachi`, `tachibana-wasm`, or `@ilyankin/tachibana`) and version
- Minimal reproduction input or steps (for example a crafted ZIP archive, SQLite file, or lookup string)
- Expected vs. actual behavior and impact

## Scope

Security-relevant boundaries include:

- Importing untrusted Yomitan ZIP archives (path traversal, zip bombs, malformed JSON, resource limits)
- Decoding zstd frames and reading SQLite dictionary installations
- Lookup, normalization, and deinflection on untrusted UTF-8/UTF-16 text (panics, out-of-bounds slices, exponential expansion)
- Dependency advisories in `Cargo.lock` (including bundled C libraries `sqlite3` and `zstd`)
