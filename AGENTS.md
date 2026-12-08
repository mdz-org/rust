# AGENTS.md

Working guide for contributors and coding agents on `mdz`, the reference CLI
for the MDZ document package format (specVersion 0.1).

## What this repository is

`mdz` packs a directory of Markdown documents and assets into a deterministic
ZIP archive (`.mdz`), validates packages, and unpacks archives. The
specification is authoritative and lives in
[`mdz-org/spec`](https://github.com/mdz-org/spec); this repository implements
it. When the two disagree, the specification wins and the code changes.

## Setup

The test suite reads the specification repository. Clone it next to this one:

```sh
git clone https://github.com/mdz-org/spec ../spec
```

`MDZ_SPEC_DIR` points the tests at that checkout; it defaults to the crate
root, where spec assets do not exist. CI checks out `mdz-org/spec` at the
release tag and sets the same variable.

## Commands

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
MDZ_SPEC_DIR=../spec cargo test
```

Run the focused test for what you change while iterating; run the full suite
once before committing. A test that reads `conformance/`, `examples/`, or
`spec/` through `tests/common/mod.rs` needs `MDZ_SPEC_DIR` set.

## Layout

| Path | Responsibility |
| --- | --- |
| `src/cli.rs` | Argument parsing, human and `--json` output, exit codes 0/1/2/3 |
| `src/error.rs` | `Diagnostic`, `Report`, tier/path/code ordering, `Options` |
| `src/manifest.rs` | Schema-first manifest parsing (`E101`–`E104`); embedded schema |
| `src/paths.rs` | Package-path rules (`E200`–`E203`), link resolution |
| `src/package.rs` | Directory loading and inventory diagnostics (`E204`–`E206`) |
| `src/validate.rs` | Directory and archive validation, seal checks |
| `src/links.rs` | Markdown link extraction and checks (`E400`, `E401`) |
| `src/canonical.rs` | Canonical producer rules (`E510`–`E522`) |
| `src/zip/read.rs` | Defensive ZIP reader, `E500`–`E509` |
| `src/zip/write.rs` | Canonical ZIP writer |
| `src/pack.rs`, `src/unpack.rs` | Archive creation and atomic extraction |
| `schema/mdz.schema.json` | Vendored copy embedded with `include_str!` |
| `tests/` | Integration tests, including the conformance corpus |

## Invariants

1. **The wire format is specified, not discovered.** Do not change archive
   layout, manifest shape, path rules, or diagnostics without a matching
   change to both specification texts, the schema, and a conformance case in
   `mdz-org/spec`.
2. **Error codes are stable API.** Codes `E1xx` (manifest), `E2xx` (paths),
   `E3xx` (inventory), `E4xx` (links), `E5xx` (archive), `E6xx` (seal) are
   catalogued in the spec's error-code appendix. `tests/error_codes.rs` scans
   the source and the spec; do not reuse or renumber a code.
3. **Output is deterministic.** The same input directory must produce the same
   archive bytes. `mdz.json` is the first entry and STORED; entries are sorted
   by UTF-8 path bytes; timestamps, flags, extras, comments, and attributes are
   fixed. `pack` never modifies the source directory.
4. **Archives are untrusted.** Parsing is bounds-checked, rejects zip64,
   encryption, duplicate names, traversal, symlinks, and overlapping data
   ranges, and verifies sizes and CRC-32. Library code forbids `unsafe`;
   `tests/zip_parse_memory.rs` is the one deliberate exception (a counting
   allocator). Parsing must not copy entry data: entries keep ranges and
   `read_entry` reads on demand, so `E508`/`E509` run before any per-entry
   allocation.
5. **The vendored schema is a copy.** `schema/mdz.schema.json` must stay
   byte-identical to the file in `mdz-org/spec`; it is embedded at compile time.
6. **Dependencies carry their weight.** `jsonschema` is built with
   `default-features = false` to keep HTTP stacks out; do not add a dependency
   for something the standard library or an existing crate does.

## Adding a diagnostic or behavior change

1. Change the specification in `mdz-org/spec` first (both languages).
2. Add or update a conformance case with its `expected.json`.
3. Implement here, with a regression test that fails before the change.
4. Update the error-code appendix and `tests/error_codes.rs` together when a
   code is added.

## Commits and pull requests

- Conventional prefixes, as in the history: `feat:`, `fix:`, `docs:`, `ci:`,
  `chore:`, `test:`.
- One concern per commit or pull request. Keep CI green; it runs formatting,
  clippy with `-D warnings`, and the full suite against the published spec.
- By contributing you agree to license your work under MIT OR Apache-2.0, the
  same terms as the crate.

## License

MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`). The specification text is
CC-BY-4.0; the schema and conformance corpus are Apache-2.0.
