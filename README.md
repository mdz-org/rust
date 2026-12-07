# mdz

`mdz` is the reference command-line implementation of **MDZ**, a portable,
deterministic document package format for AI agents and tooling.

An MDZ package is a directory of Markdown documents and assets with a single
`mdz.json` manifest at its root. The same package can be packed into a `.mdz`
archive — a deterministic ZIP file — and unpacked back into an equivalent
directory.

## Folder-first

The directory is the canonical form. Agents and tools edit ordinary files in a
directory; `mdz pack` only captures that state in a distributable archive.
Packing never modifies the source directory, and `mdz unpack` restores a
directory equivalent to the one that was packed.

## Layout

```text
my-package/
├── mdz.json
├── index.md
├── ch1.md
└── assets/
    └── figure.png
```

`mdz.json` is the only index:

```json
{
  "specVersion": "0.1",
  "entry": "index.md",
  "documents": [
    { "path": "index.md", "title": "Index", "order": 1 },
    { "path": "ch1.md", "title": "Chapter 1", "order": 2 }
  ],
  "assets": [
    { "path": "assets/figure.png", "mediaType": "image/png" }
  ],
  "presentation": { "title": "My Package" }
}
```

Every file must be listed exactly once, every listed path must exist, and
document paths must end in `.md`.

The [`examples/hello`](examples/hello) and [`examples/handbook`](examples/handbook)
directories are complete, valid packages.

## Commands

### Pack

```sh
mdz pack my-package --output my-package.mdz
mdz pack my-package --seal          # recompute sha256 seals into the archive
```

The output archive must lie outside the input directory: `mdz pack` rejects an
output path equal to or inside the input directory with exit code 2. Without
`--output`, the archive is written to the current directory as
`<directory-name>.mdz`; for `.` or `..` it is written beside the resolved input
directory and named after it. Packing never adds files to the source tree.

A v0.1 package has at most 65,534 entries, manifest included. Larger inputs
would need zip64, which v0.1 rejects.

### Check

```sh
mdz check my-package                # readable tier
mdz check my-package.mdz --canonical
mdz check my-package.mdz --json
```

`--canonical` additionally enforces the deterministic producer rules (entry
order, timestamps, compression, headers). `--require-seal` reports a missing
seal. Exit codes: `0` pass, `1` validation failure, `2` usage error, `3` I/O
error.

### Unpack

```sh
mdz unpack my-package.mdz --dir restored-package
```

Extraction is all-or-nothing and rejects unsafe archives (`..`, absolute or
backslash paths, duplicate entries, symlinks, zip64, encryption).

## Install

```sh
cargo install --path .
```

## Repositories

The specification, JSON Schema, examples, and conformance corpus are published
in [`mdz-org/spec`](https://github.com/mdz-org/spec). This reference CLI lives
in [`mdz-org/rust`](https://github.com/mdz-org/rust).

## Specification

- Specification repository: [`mdz-org/spec`](https://github.com/mdz-org/spec)
- [Chinese specification](https://github.com/mdz-org/spec/blob/main/spec/SPEC.zh.md)
- [English specification](https://github.com/mdz-org/spec/blob/main/spec/SPEC.en.md)
- [JSON Schema](https://github.com/mdz-org/spec/blob/main/schema/mdz.schema.json)
- Conformance corpus:
  [`conformance/cases`](https://github.com/mdz-org/spec/tree/main/conformance/cases),
  with the expected diagnostics for each case in its `expected.json`.

In the monorepo these files are at `spec/`, `schema/`, `examples/`, and
`conformance/`. Rust tests read them from `MDZ_SPEC_DIR` when it is set
(default: the crate root), so CI can pin the specification repository at a tag.

## Non-goals

MDZ v0.1 does not define rendering, a networking layer, a cloud registry, or an
`mdz://` addressing scheme. It also does not normalize or rewrite file names:
invalid names are reported, not repaired.

## Compatibility

| mdz | specVersion |
| --- | --- |
| 0.1.x | 0.1 |

Readers accept the same major version and ignore unknown top-level manifest
fields.

## License

The CLI is licensed under MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`).
The specification text is CC-BY-4.0 (`LICENSE-SPEC`); the JSON Schema and
conformance corpus are Apache-2.0.
