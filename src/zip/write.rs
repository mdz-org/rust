//! Deterministic canonical ZIP writer.
//!
//! Layout, all integers little-endian:
//!
//! * Local file header (`0x04034b50`, 30 bytes) + UTF-8 name + entry data, per
//!   entry in caller-supplied order.
//! * Central directory entry (`0x02014b50`, 46 bytes) + UTF-8 name, per entry.
//! * End of central directory (`0x06054b50`, 22 bytes). No trailing bytes.
//!
//! The writer does not sort entries: the caller supplies the canonical order
//! (`mdz.json` first, then the remaining paths sorted by UTF-8 bytes).

use std::io::Write;

use flate2::write::DeflateEncoder;
use flate2::Compression;

pub use crate::canonical::{method_for, Method};

/// One file to write into an archive.
pub struct ZipEntry<'a> {
    /// Package-relative path, written as UTF-8.
    pub name: &'a str,
    /// Uncompressed contents.
    pub data: &'a [u8],
    /// Canonical compression method for the entry.
    pub method: Method,
}

const LOCAL_SIGNATURE: u32 = 0x0403_4b50;
const CENTRAL_SIGNATURE: u32 = 0x0201_4b50;
const EOCD_SIGNATURE: u32 = 0x0605_4b50;

const VERSION_NEEDED: u16 = 20;
const VERSION_MADE_BY: u16 = 0x0314; // Unix, spec 2.0
const FLAGS_UTF8: u16 = 0x0800;
const DOS_TIME: u16 = 0;
const DOS_DATE: u16 = 0x0021; // 1980-01-01
const EXTERNAL_ATTRS: u32 = 0o100_644 << 16;
const DEFLATE_LEVEL: u32 = 6;

fn method_code(method: Method) -> u16 {
    match method {
        Method::Store => 0,
        Method::Deflate => 8,
    }
}

fn compress(entry: &ZipEntry<'_>) -> Vec<u8> {
    match entry.method {
        Method::Store => entry.data.to_vec(),
        Method::Deflate => {
            let mut encoder = DeflateEncoder::new(Vec::new(), Compression::new(DEFLATE_LEVEL));
            encoder
                .write_all(entry.data)
                .expect("writing to a Vec cannot fail");
            encoder.finish().expect("writing to a Vec cannot fail")
        }
    }
}

/// Fields shared by the local and central headers, written in the same order so
/// the two layouts cannot drift: flags, method, time, date, CRC, compressed
/// size, uncompressed size, name length, extra length.
fn write_common_fields(
    out: &mut Vec<u8>,
    method: Method,
    crc: u32,
    compressed_size: u32,
    uncompressed_size: u32,
    name_len: u16,
) {
    out.extend_from_slice(&FLAGS_UTF8.to_le_bytes());
    out.extend_from_slice(&method_code(method).to_le_bytes());
    out.extend_from_slice(&DOS_TIME.to_le_bytes());
    out.extend_from_slice(&DOS_DATE.to_le_bytes());
    out.extend_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(&compressed_size.to_le_bytes());
    out.extend_from_slice(&uncompressed_size.to_le_bytes());
    out.extend_from_slice(&name_len.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // extra field length
}

fn u32_of(value: usize) -> u32 {
    u32::try_from(value).expect("zip64 unsupported in v0.1")
}

fn u16_of(value: usize) -> u16 {
    u16::try_from(value).expect("zip64 unsupported in v0.1")
}

/// Write `entries` into canonical ZIP bytes in exactly the order given.
///
/// # Panics
///
/// Panics when an entry needs zip64: a name longer than 65,535 bytes, a
/// compressed or uncompressed size above `u32::MAX`, or a total archive layout
/// larger than `4 GiB`. Callers must enforce those limits first (see
/// `pack::check_zip64_supported`); the v0.1 writer has no zip64 fallback.
pub fn build(entries: &[ZipEntry<'_>]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();

    for entry in entries {
        let name = entry.name.as_bytes();
        let compressed = compress(entry);
        let crc = crc32fast::hash(entry.data);
        let name_len = u16_of(name.len());
        let compressed_size = u32_of(compressed.len());
        let uncompressed_size = u32_of(entry.data.len());
        let local_offset = u32_of(out.len());

        // Local file header: 30 bytes, then name, then data.
        out.extend_from_slice(&LOCAL_SIGNATURE.to_le_bytes());
        out.extend_from_slice(&VERSION_NEEDED.to_le_bytes());
        write_common_fields(
            &mut out,
            entry.method,
            crc,
            compressed_size,
            uncompressed_size,
            name_len,
        );
        out.extend_from_slice(name);
        out.extend_from_slice(&compressed);

        // Central directory entry: 46 bytes, then name.
        central.extend_from_slice(&CENTRAL_SIGNATURE.to_le_bytes());
        central.extend_from_slice(&VERSION_MADE_BY.to_le_bytes());
        central.extend_from_slice(&VERSION_NEEDED.to_le_bytes());
        write_common_fields(
            &mut central,
            entry.method,
            crc,
            compressed_size,
            uncompressed_size,
            name_len,
        );
        central.extend_from_slice(&0u16.to_le_bytes()); // comment length
        central.extend_from_slice(&0u16.to_le_bytes()); // disk number start
        central.extend_from_slice(&0u16.to_le_bytes()); // internal attributes
        central.extend_from_slice(&EXTERNAL_ATTRS.to_le_bytes());
        central.extend_from_slice(&local_offset.to_le_bytes());
        central.extend_from_slice(name);
    }

    let central_offset = u32_of(out.len());
    let central_size = u32_of(central.len());
    let entry_count = u16_of(entries.len());
    out.extend_from_slice(&central);

    // End of central directory: 22 bytes, no archive comment.
    out.extend_from_slice(&EOCD_SIGNATURE.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // this disk
    out.extend_from_slice(&0u16.to_le_bytes()); // central directory disk
    out.extend_from_slice(&entry_count.to_le_bytes()); // entries on this disk
    out.extend_from_slice(&entry_count.to_le_bytes()); // total entries
    out.extend_from_slice(&central_size.to_le_bytes());
    out.extend_from_slice(&central_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // comment length

    out
}
