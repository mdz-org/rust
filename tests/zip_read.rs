//! ZIP reader: structural round-trips, readable safety checks, and the
//! canonical conformance rules.

mod common;

use mdz::error::Report;
use mdz::zip::read::{check_canonical, open, Archive, ArchiveEntry};
use mdz::zip::write::{build, Method, ZipEntry};

use common::fixture;

const MANIFEST: &[u8] =
    b"{\"specVersion\":\"0.1\",\"entry\":\"doc.md\",\"documents\":[{\"path\":\"doc.md\"}],\"assets\":[]}";
const DOCUMENT: &[u8] = b"# Hello\n\nA minimal MDZ package.\n";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

fn entry<'a>(name: &'a str, data: &'a [u8], method: Method) -> ZipEntry<'a> {
    ZipEntry { name, data, method }
}

/// Canonical archive bytes: manifest first, then the remaining names sorted by
/// UTF-8 bytes.
fn canonical_bytes() -> Vec<u8> {
    build(&[
        entry("mdz.json", MANIFEST, Method::Store),
        entry("assets/logo.png", PNG, Method::Store),
        entry("doc.md", DOCUMENT, Method::Deflate),
    ])
}

fn error_codes(report: &Report) -> Vec<&'static str> {
    report.errors.iter().map(|d| d.code).collect()
}

fn assert_has(report: &Report, code: &str) {
    assert!(
        report.errors.iter().any(|d| d.code == code),
        "expected {code}, got {:?}",
        error_codes(report)
    );
}

fn fixture_errors(name: &str) -> Report {
    let bytes = std::fs::read(fixture(name)).expect("fixture must exist");
    open(&bytes).expect_err("fixture must be rejected")
}

fn eocd_offset(bytes: &[u8]) -> usize {
    bytes
        .windows(4)
        .rposition(|window| window == 0x0605_4b50_u32.to_le_bytes())
        .expect("EOCD signature")
}

fn central_offset(bytes: &[u8]) -> usize {
    let eocd = eocd_offset(bytes);
    u32::from_le_bytes(bytes[eocd + 16..eocd + 20].try_into().unwrap()) as usize
}

// ---------------------------------------------------------------------------
// Round-trip through the in-repo writer.
// ---------------------------------------------------------------------------

#[test]
fn writer_output_round_trips() {
    let bytes = canonical_bytes();
    let archive = open(&bytes).expect("writer output must open");

    let names: Vec<&str> = archive.entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["mdz.json", "assets/logo.png", "doc.md"]);
    assert!(archive.comment.is_empty());

    assert_eq!(archive.read_entry("mdz.json").unwrap().as_slice(), MANIFEST);
    assert_eq!(
        archive.read_entry("assets/logo.png").unwrap().as_slice(),
        PNG
    );
    assert_eq!(archive.read_entry("doc.md").unwrap().as_slice(), DOCUMENT);
}

#[test]
fn writer_output_is_canonical() {
    let bytes = canonical_bytes();
    let archive = open(&bytes).expect("writer output must open");
    let report = check_canonical(&archive);
    assert!(report.ok(), "unexpected diagnostics: {:?}", report.errors);
    assert!(report.warnings.is_empty());
}

// ---------------------------------------------------------------------------
// Committed fixtures: readable safety.
// ---------------------------------------------------------------------------

#[test]
fn foreign_zip_opens_but_is_not_canonical() {
    let bytes = std::fs::read(fixture("foreign.zip")).expect("fixture must exist");
    let archive = open(&bytes).expect("foreign.zip must be readable");

    assert!(!archive.comment.is_empty(), "archive comment is preserved");
    assert_eq!(archive.read_entry("mdz.json").unwrap().as_slice(), MANIFEST);

    let report = check_canonical(&archive);
    for code in ["E511", "E512", "E513", "E516", "E517"] {
        assert_has(&report, code);
    }
    for code in ["E510", "E514", "E515", "E518", "E519", "E520"] {
        assert!(
            !report.errors.iter().any(|d| d.code == code),
            "unexpected {code} in {:?}",
            error_codes(&report)
        );
    }
}

#[test]
fn garbage_is_unreadable() {
    assert_has(&fixture_errors("garbage.bin"), "E500");
}

#[test]
fn truncated_archive_is_unreadable() {
    assert_has(&fixture_errors("truncated.zip"), "E500");
}

#[test]
fn duplicate_entry_is_rejected() {
    assert_has(&fixture_errors("dup-entry.zip"), "E504");
}

#[test]
fn traversal_name_is_rejected() {
    assert_has(&fixture_errors("traversal.zip"), "E505");
}

#[test]
fn symlink_entry_is_rejected() {
    assert_has(&fixture_errors("symlink.zip"), "E506");
}

#[test]
fn encrypted_entry_is_rejected() {
    assert_has(&fixture_errors("encrypted-flag.zip"), "E502");
}

#[test]
fn zip64_archive_is_rejected() {
    assert_has(&fixture_errors("zip64.zip"), "E503");
}

#[test]
fn overlapping_local_data_ranges_are_rejected() {
    assert_has(&fixture_errors("overlap.zip"), "E508");
}

#[test]
fn excessive_total_uncompressed_size_is_rejected() {
    assert_has(&fixture_errors("huge-declared.zip"), "E509");
}

// ---------------------------------------------------------------------------
// Canonical codes, exercised through a synthetic archive so every rule is
// reachable without a dedicated fixture.
// ---------------------------------------------------------------------------

fn canonical_entry(name: &str, method: u16) -> ArchiveEntry {
    ArchiveEntry {
        name: name.to_owned(),
        method,
        flags: 0x0800,
        version_needed: 20,
        dos_time: 0,
        dos_date: 0x0021,
        external_attr: 0o100_644 << 16,
        internal_attr: 0,
        extra: Vec::new(),
        comment: Vec::new(),
        compressed_size: 0,
        uncompressed_size: 0,
        crc32: 0,
        local_version_needed: 20,
        local_flags: 0x0800,
        local_method: method,
        local_dos_time: 0,
        local_dos_date: 0x0021,
        local_crc32: 0,
        local_compressed_size: 0,
        local_uncompressed_size: 0,
        data_start: 0,
        data_end: 0,
    }
}

fn canonical_archive() -> Archive<'static> {
    Archive {
        bytes: &[],
        comment: Vec::new(),
        entries: vec![
            canonical_entry("mdz.json", 0),
            canonical_entry("assets/logo.png", 0),
            canonical_entry("doc.md", 8),
        ],
    }
}

fn canonical_with(mutate: impl FnOnce(&mut Archive)) -> Report {
    let mut archive = canonical_archive();
    mutate(&mut archive);
    check_canonical(&archive)
}

#[test]
fn canonical_archive_is_clean() {
    let report = check_canonical(&canonical_archive());
    assert!(report.ok(), "unexpected diagnostics: {:?}", report.errors);
}

#[test]
fn e510_manifest_is_not_first() {
    assert_has(&canonical_with(|a| a.entries.swap(0, 1)), "E510");
}

#[test]
fn e511_manifest_is_not_stored() {
    assert_has(&canonical_with(|a| a.entries[0].method = 8), "E511");
}

#[test]
fn e512_timestamp_is_not_epoch() {
    assert_has(&canonical_with(|a| a.entries[1].dos_time = 1), "E512");
}

#[test]
fn e513_extra_field_present() {
    assert_has(&canonical_with(|a| a.entries[1].extra = vec![0]), "E513");
}

#[test]
fn e514_data_descriptor_present() {
    assert_has(&canonical_with(|a| a.entries[1].flags |= 0x0008), "E514");
}

#[test]
fn e515_method_is_not_canonical() {
    assert_has(&canonical_with(|a| a.entries[2].method = 0), "E515");
}

#[test]
fn e516_external_attributes_are_wrong() {
    assert_has(&canonical_with(|a| a.entries[1].external_attr = 0), "E516");
}

#[test]
fn e517_entry_comment_present() {
    assert_has(
        &canonical_with(|a| a.entries[1].comment = b"x".to_vec()),
        "E517",
    );
}

#[test]
fn e517_archive_comment_present() {
    assert_has(&canonical_with(|a| a.comment = b"x".to_vec()), "E517");
}

#[test]
fn e518_entry_order_is_wrong() {
    assert_has(&canonical_with(|a| a.entries.swap(1, 2)), "E518");
}

#[test]
fn e519_version_needed_is_wrong() {
    assert_has(
        &canonical_with(|a| a.entries[1].version_needed = 45),
        "E519",
    );
}

#[test]
fn e520_utf8_flag_is_missing() {
    assert_has(&canonical_with(|a| a.entries[1].flags &= !0x0800), "E520");
}

#[test]
fn e521_flags_are_not_exactly_the_utf8_bit() {
    assert_has(&canonical_with(|a| a.entries[1].flags = 0x0802), "E521");
}

#[test]
fn e522_local_header_differs_from_central() {
    assert_has(&canonical_with(|a| a.entries[1].local_crc32 = 1), "E522");
    assert_has(
        &canonical_with(|a| a.entries[1].local_version_needed = 45),
        "E522",
    );
    assert_has(
        &canonical_with(|a| a.entries[1].local_compressed_size = 7),
        "E522",
    );
}

#[test]
fn local_header_fields_are_retained_and_compared() {
    let mut bytes = build(&[entry("doc.md", b"hello", Method::Store)]);
    bytes[4..6].copy_from_slice(&45_u16.to_le_bytes()); // local version needed

    let archive = open(&bytes).expect("open succeeds");
    assert_eq!(archive.entries[0].local_version_needed, 45);
    assert_eq!(archive.entries[0].version_needed, 20);
    assert_has(&check_canonical(&archive), "E522");
}

#[test]
fn e500_nonzero_disk_number() {
    let mut bytes = canonical_bytes();
    let eocd = eocd_offset(&bytes);
    bytes[eocd + 4..eocd + 6].copy_from_slice(&1_u16.to_le_bytes());
    assert_has(&open(&bytes).expect_err("multi-disk"), "E500");
}

#[test]
fn e500_entry_count_mismatch() {
    let mut bytes = canonical_bytes();
    let eocd = eocd_offset(&bytes);
    let total = u16::from_le_bytes(bytes[eocd + 10..eocd + 12].try_into().unwrap());
    bytes[eocd + 8..eocd + 10].copy_from_slice(&(total - 1).to_le_bytes());
    assert_has(&open(&bytes).expect_err("count mismatch"), "E500");
}

// ---------------------------------------------------------------------------
// Readable codes that need corrupted bytes: E501 and E507.
// ---------------------------------------------------------------------------

#[test]
fn unsupported_method_is_rejected() {
    let mut bytes = build(&[entry("doc.md", b"hello", Method::Store)]);
    let cd = central_offset(&bytes);
    bytes[8..10].copy_from_slice(&1_u16.to_le_bytes()); // local method
    bytes[cd + 10..cd + 12].copy_from_slice(&1_u16.to_le_bytes()); // central method

    let report = open(&bytes).expect_err("method 1 must be rejected");
    assert_has(&report, "E501");
}

#[test]
fn read_entry_detects_crc_mismatch() {
    let mut bytes = build(&[entry("mdz.json", b"{}", Method::Store)]);
    let cd = central_offset(&bytes);
    let crc = u32::from_le_bytes(bytes[cd + 16..cd + 20].try_into().unwrap());
    bytes[cd + 16..cd + 20].copy_from_slice(&(crc ^ 0xffff_ffff).to_le_bytes());

    let archive = open(&bytes).expect("open does not verify the CRC");
    let diagnostic = archive.read_entry("mdz.json").expect_err("CRC mismatch");
    assert_eq!(diagnostic.code, "E507");
}

#[test]
fn read_entry_detects_size_mismatch() {
    let mut bytes = build(&[entry("mdz.json", b"{}", Method::Store)]);
    let cd = central_offset(&bytes);
    bytes[cd + 24..cd + 28].copy_from_slice(&3_u32.to_le_bytes()); // uncompressed size

    let archive = open(&bytes).expect("open does not verify the size");
    let diagnostic = archive.read_entry("mdz.json").expect_err("size mismatch");
    assert_eq!(diagnostic.code, "E507");
}
