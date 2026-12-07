//! The shipped examples pack into canonical archives, validate at both tiers,
//! and survive a pack/unpack round trip byte for byte.

#[allow(dead_code)]
mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use mdz::error::{Options, Report};
use mdz::pack::pack_dir;
use mdz::unpack::unpack_file;
use mdz::validate::validate_target;
use mdz::zip::read;

use common::spec_dir;

/// Every example package shipped in `examples/`.
const EXAMPLES: &[&str] = &["hello", "handbook"];

fn example_dir(name: &str) -> PathBuf {
    spec_dir().join("examples").join(name)
}

fn canonical_options() -> Options {
    Options {
        canonical: true,
        require_seal: false,
        skip_seal_check: false,
    }
}

fn codes(report: &Report) -> Vec<&'static str> {
    report
        .errors
        .iter()
        .map(|diagnostic| diagnostic.code)
        .collect()
}

/// Collect every regular file under `root` as package-relative path -> bytes.
fn read_tree(root: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut files = BTreeMap::new();
    let mut stack = vec![(root.to_path_buf(), String::new())];

    while let Some((dir, prefix)) = stack.pop() {
        for entry in fs::read_dir(&dir).expect("read directory") {
            let entry = entry.expect("directory entry");
            let name = entry.file_name().to_string_lossy().into_owned();
            let rel = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };

            if entry.file_type().expect("file type").is_dir() {
                stack.push((entry.path(), rel));
            } else {
                files.insert(rel, fs::read(entry.path()).expect("read file"));
            }
        }
    }

    files
}

#[test]
fn examples_pack_canonically_and_round_trip() {
    for name in EXAMPLES {
        let root = example_dir(name);
        assert!(
            root.is_dir(),
            "missing example directory {}",
            root.display()
        );

        let bytes = pack_dir(&root, false)
            .unwrap_or_else(|report| panic!("example {name} must pack: {:?}", codes(&report)));

        let archive = read::open(&bytes).unwrap_or_else(|report| {
            panic!("example {name} archive must open: {:?}", codes(&report))
        });
        assert!(
            !archive.entries.is_empty(),
            "example {name} archive is empty"
        );
        assert_eq!(
            archive.entries[0].name, "mdz.json",
            "example {name} manifest must be first"
        );

        let temp = tempfile::tempdir().expect("create temp dir");
        let archive_path = temp.path().join(format!("{name}.mdz"));
        fs::write(&archive_path, &bytes).expect("write archive");

        let report = validate_target(&archive_path, &canonical_options()).expect("read archive");
        assert!(
            report.ok(),
            "example {name} must be canonical: {:?}",
            codes(&report)
        );

        let unpacked = temp.path().join("unpacked");
        unpack_file(&archive_path, &unpacked).expect("unpack succeeds");

        let dir_report = validate_target(&unpacked, &Options::default()).expect("read directory");
        assert!(
            dir_report.ok(),
            "example {name} unpacked tree must validate: {:?}",
            codes(&dir_report)
        );

        assert_eq!(
            read_tree(&root),
            read_tree(&unpacked),
            "example {name} bytes must survive the round trip"
        );
    }
}
