# Releasing MDZ 0.1

MDZ ships as two repositories with independent versions:

- `mdz-org/spec`: the MDZ specification (CC-BY-4.0), JSON Schema and conformance
  corpus (Apache-2.0), examples, and design documents.
- `mdz-org/rust`: the `mdz` reference CLI (MIT OR Apache-2.0).

`scripts/split-repos.sh` builds both trees from the monorepo; it never pushes
and never creates repositories. Every outward action below (repository creation,
push, tag, publish) happens only after the maintainer's explicit confirmation.

## 0. Prepare the split trees

Run from the monorepo. The script clones `HEAD`, so commit anything you want
included. It warns (but does not refuse) when the working tree is dirty, because
uncommitted changes are not included in either output tree:

```sh
bash scripts/split-repos.sh --dry-run   # build and verify, print nothing to run
bash scripts/split-repos.sh             # build and verify, print publish commands
```

The script:

- refuses to run if `../mdz-spec` or `../mdz-rust` already exists;
- prefers `git filter-repo` and falls back to `git filter-branch --prune-empty`;
- keeps `spec/`, `schema/`, `conformance/`, `examples/`, and
  `docs/superpowers/specs/` in `../mdz-spec`;
- keeps everything else, including `schema/` (the crate embeds it at compile
  time), in `../mdz-rust`, except `tools/` and `scripts/`, which are
  monorepo-only and omitted from both trees;
- copies `LICENSE-SPEC` and `LICENSE-APACHE` into the spec tree (with
  Apache-2.0 notes under `schema/` and `conformance/`) and the MIT/Apache pair
  into the rust tree;
- renames each default branch to `main`, removes the clone's `origin`, and
  commits the license files;
- runs `MDZ_SPEC_DIR=../mdz-spec cargo test` in `../mdz-rust`.

## 1. Spec review

- [ ] Review both normative texts: `spec/SPEC.zh.md` and `spec/SPEC.en.md`.
- [ ] Confirm the bilingual parity check passes:
      `cargo test --test spec_parity`.
- [ ] Review every case under `conformance/cases` and its `expected.json`.
- [ ] Confirm the license notes: CC-BY-4.0 for the specification text,
      Apache-2.0 for `schema/` and `conformance/`.
- [ ] Confirm the split trees from step 0 passed verification.

## 2. Tag the specification `v0.1.0`

Maintainer confirmation required: this is the first outward release action.

- [ ] In `../mdz-spec`: `git tag -a v0.1.0 -m "MDZ specification 0.1"`.
- [ ] Push the tag with the repository (step 6).

## 3. Confirm the Rust implementation declares `specVersion 0.1`

- [ ] `src/cli.rs` emits `"specVersion": "0.1"` in `--json` output.
- [ ] `README.md` states `mdz 0.1.x` implements `specVersion 0.1`.
- [ ] `Cargo.toml` version is `0.1.0` and the license is
      `MIT OR Apache-2.0`.

## 4. Run the conformance suite against the tagged spec

Read the spec assets from the split tree, not the monorepo:

```sh
cd ../mdz-rust
MDZ_SPEC_DIR=../mdz-spec cargo test
MDZ_SPEC_DIR=../mdz-spec cargo test --test conformance
MDZ_SPEC_DIR=../mdz-spec cargo test --test spec_parity
```

The rust repository's CI MUST check out `mdz-org/spec` at the release tag and
set `MDZ_SPEC_DIR` to that checkout, for example:

```yaml
- uses: actions/checkout@v4
- uses: actions/checkout@v4
  with:
    repository: mdz-org/spec
    ref: v0.1.0
    path: spec
- run: cargo test
  env:
    MDZ_SPEC_DIR: ${{ github.workspace }}/spec
```

`MDZ_SPEC_DIR` defaults to the crate root, which only has spec assets inside
the monorepo; without it, tests that read the corpus fail in the split rust
repository. The workflow checked in from the monorepo does not yet contain this
spec checkout, so the rust repository's first CI run after publishing will fail
until this snippet replaces `.github/workflows/ci.yml`.

## 5. Tag the Rust implementation `v0.1.0`

Maintainer confirmation required.

- [ ] In `../mdz-rust`: `git tag -a v0.1.0 -m "mdz 0.1.0"`.
- [ ] Push the tag with the repository (step 6).

## 6. Create and push the repositories

Maintainer confirmation required. The split script printed the exact commands;
run them one at a time:

Option A creates the repository with `gh`, adds `origin`, and pushes `main`:

```sh
gh repo create mdz-org/spec --public --source=../mdz-spec --remote=origin --push
git -C ../mdz-spec push origin v0.1.0
gh repo create mdz-org/rust --public --source=../mdz-rust --remote=origin --push
git -C ../mdz-rust push origin v0.1.0
```

Option B creates an empty repository on GitHub by hand, then adds the remote
and pushes:

```sh
git -C ../mdz-spec remote add origin git@github.com:mdz-org/spec.git
git -C ../mdz-spec push -u origin main
git -C ../mdz-spec push origin v0.1.0
git -C ../mdz-rust remote add origin git@github.com:mdz-org/rust.git
git -C ../mdz-rust push -u origin main
git -C ../mdz-rust push origin v0.1.0
```

Use one option per repository, not both. Push the tags separately. Do not
create the repositories before the spec is tagged.

## 7. Publish to crates.io

Maintainer confirmation required.

- [ ] Confirm the rust CI is green against spec `v0.1.0`.
- [ ] Re-check the IANA media-type registry and the common extension tables:
      `.mdz` and `application/mdz+zip` must still be unclaimed. If either is
      taken, stop and revisit Section 13 of the specification before publishing.
- [ ] In `../mdz-rust`: `cargo publish --dry-run`.
- [ ] In `../mdz-rust`: `cargo publish`.
- [ ] Create the GitHub release notes for `v0.1.0` in both repositories.

## Rollback

Tags and published crates are immutable in practice. To correct a bad release,
publish a new patch version; do not force-push or move tags that were pushed.
