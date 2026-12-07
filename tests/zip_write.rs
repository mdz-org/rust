//! Canonical ZIP writer: raw-byte assertions against the fixed header layout.

use mdz::zip::write::{build, method_for, Method, ZipEntry};

fn entry<'a>(name: &'a str, data: &'a [u8], method: Method) -> ZipEntry<'a> {
    ZipEntry {
        name,
        data,
        method,
    }
}

fn u16_at(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

fn u32_at(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

#[test]
fn first_local_header_is_canonical() {
    let bytes = build(&[entry("mdz.json", b"{}", Method::Store)]);

    assert_eq!(&bytes[0..4], &[0x50, 0x4b, 0x03, 0x04]); // local file header
    assert_eq!(u16_at(&bytes, 4), 20); // version needed
    assert_eq!(u16_at(&bytes, 6), 0x0800); // UTF-8 flag
    assert_eq!(u16_at(&bytes, 8), 0); // method: Store
    assert_eq!(u16_at(&bytes, 10), 0); // DOS time
    assert_eq!(u16_at(&bytes, 12), 0x0021); // DOS date
    assert_eq!(u32_at(&bytes, 14), 0xa3a6_bf43); // CRC-32 of b"{}"
    assert_eq!(u32_at(&bytes, 18), 2); // compressed size
    assert_eq!(u32_at(&bytes, 22), 2); // uncompressed size
    assert_eq!(u16_at(&bytes, 26), 8); // name length
    assert_eq!(u16_at(&bytes, 28), 0); // extra field length
    assert_eq!(&bytes[30..38], b"mdz.json"); // name starts at offset 30
    assert_eq!(&bytes[38..40], b"{}"); // data follows the name
}

#[test]
fn central_directory_entry_is_canonical() {
    let bytes = build(&[entry("mdz.json", b"{}", Method::Store)]);
    let cd = 30 + "mdz.json".len() + 2;

    assert_eq!(&bytes[cd..cd + 4], &[0x50, 0x4b, 0x01, 0x02]);
    assert_eq!(u16_at(&bytes, cd + 4), 0x0314); // version made by (Unix, 2.0)
    assert_eq!(u16_at(&bytes, cd + 6), 20); // version needed
    assert_eq!(u16_at(&bytes, cd + 8), 0x0800); // UTF-8 flag
    assert_eq!(u16_at(&bytes, cd + 10), 0); // method: Store
    assert_eq!(u16_at(&bytes, cd + 12), 0); // DOS time
    assert_eq!(u16_at(&bytes, cd + 14), 0x0021); // DOS date
    assert_eq!(u32_at(&bytes, cd + 16), 0xa3a6_bf43); // CRC-32 of b"{}"
    assert_eq!(u32_at(&bytes, cd + 20), 2); // compressed size
    assert_eq!(u32_at(&bytes, cd + 24), 2); // uncompressed size
    assert_eq!(u16_at(&bytes, cd + 28), 8); // name length
    assert_eq!(u16_at(&bytes, cd + 30), 0); // extra field length
    assert_eq!(u16_at(&bytes, cd + 32), 0); // comment length
    assert_eq!(u16_at(&bytes, cd + 34), 0); // disk number start
    assert_eq!(u16_at(&bytes, cd + 36), 0); // internal attributes
    assert_eq!(u32_at(&bytes, cd + 38), 0o100_644 << 16); // external attributes
    assert_eq!(u32_at(&bytes, cd + 42), 0); // local header offset
    assert_eq!(&bytes[cd + 46..cd + 54], b"mdz.json");
}

#[test]
fn eocd_closes_the_archive_with_no_comment() {
    let bytes = build(&[
        entry("mdz.json", b"{}", Method::Store),
        entry("a.bin", b"hello", Method::Deflate),
    ]);
    let eocd = bytes.len() - 22;

    assert_eq!(&bytes[eocd..eocd + 4], &[0x50, 0x4b, 0x05, 0x06]);
    assert_eq!(u16_at(&bytes, eocd + 4), 0); // disk number
    assert_eq!(u16_at(&bytes, eocd + 6), 0); // central directory disk
    assert_eq!(u16_at(&bytes, eocd + 8), 2); // entries on this disk
    assert_eq!(u16_at(&bytes, eocd + 10), 2); // total entries
    assert_eq!(
        u32_at(&bytes, eocd + 12) + u32_at(&bytes, eocd + 16) + 22,
        bytes.len() as u32
    ); // cd size + cd offset + EOCD covers the archive exactly
    assert_eq!(u16_at(&bytes, eocd + 20), 0); // comment length
}

#[test]
fn build_is_byte_identical_across_runs() {
    let body = b"# Hello\n\nSome text that deflates well. ".repeat(10);
    let entries = [
        entry("mdz.json", b"{\"specVersion\":\"0.1\"}", Method::Store),
        entry("index.md", body.as_slice(), Method::Deflate),
    ];

    assert_eq!(build(&entries), build(&entries));
}

#[test]
fn deflated_entry_reports_a_smaller_compressed_size() {
    let data = vec![b'a'; 1000];
    let bytes = build(&[entry("a.txt", &data, Method::Deflate)]);

    assert_eq!(u16_at(&bytes, 8), 8); // method: Deflate
    assert_eq!(u32_at(&bytes, 22), 1000); // uncompressed size
    assert!(u32_at(&bytes, 18) < 1000); // compressed size shrank
}

#[test]
fn method_for_follows_the_rule() {
    assert_eq!(method_for("mdz.json"), Method::Store);
    assert_eq!(method_for("a.png"), Method::Store);
    assert_eq!(method_for("a.MD"), Method::Deflate);
    assert_eq!(method_for("a.bin"), Method::Deflate);
}
