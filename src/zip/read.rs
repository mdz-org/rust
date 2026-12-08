//! ZIP reader: structural parsing, readable safety checks, and canonical
//! conformance.
//!
//! Parsing is a single pass over the end-of-central-directory record and the
//! central directory, followed by a bounds-checked read of each entry's local
//! header. Compressed bytes are retained verbatim; decompression happens only in
//! [`Archive::read_entry`].

use std::collections::HashSet;
use std::io::Read;

use flate2::read::DeflateDecoder;

use crate::canonical::{method_for, Method};
use crate::error::{Diagnostic, Report};
use crate::paths::check_package_path;

const EOCD_SIGNATURE: u32 = 0x0605_4b50;
const ZIP64_EOCD_LOCATOR: u32 = 0x0706_4b50;
const CENTRAL_SIGNATURE: u32 = 0x0201_4b50;
const LOCAL_SIGNATURE: u32 = 0x0403_4b50;

const ZIP64_EXTRA_ID: u16 = 0x0001;
const EOCD_LEN: usize = 22;
const MAX_COMMENT: usize = 0xffff;
const CENTRAL_LEN: usize = 46;
const LOCAL_LEN: usize = 30;

const FLAG_ENCRYPTED: u16 = 0x0001;
const FLAG_DATA_DESCRIPTOR: u16 = 0x0008;
const FLAG_UTF8: u16 = 0x0800;

const EXTERNAL_ATTR_FILE: u32 = 0o100_644 << 16;
const FILE_TYPE_MASK: u32 = 0o170000;
const FILE_TYPE_REGULAR: u32 = 0o100000;

const EPOCH_TIME: u16 = 0;
const EPOCH_DATE: u16 = 0x0021;
const VERSION_NEEDED: u16 = 20;

const METHOD_STORE: u16 = 0;
const METHOD_DEFLATE: u16 = 8;

/// Upper bound on the total uncompressed size a single archive may declare.
///
/// This is an implementation limit of the reference reader, chosen so a crafted
/// archive cannot make extraction allocate an unbounded amount of memory.
/// Other implementations MAY choose a different limit.
pub const MAX_TOTAL_UNCOMPRESSED: u64 = 512 * 1024 * 1024;

/// A parsed ZIP archive.
#[derive(Debug, Clone)]
pub struct Archive<'a> {
    /// Input bytes the entries' data ranges refer to.
    ///
    /// The archive borrows its input so parsing never copies entry data; each
    /// entry records its range and `read_entry` reads only the bytes it needs.
    pub bytes: &'a [u8],
    /// Archive-level comment from the end-of-central-directory record.
    pub comment: Vec<u8>,
    /// Entries in central-directory order.
    pub entries: Vec<ArchiveEntry>,
}

/// One central-directory entry, with its compressed data range located.
#[derive(Debug, Clone)]
pub struct ArchiveEntry {
    /// Entry name, decoded as UTF-8.
    pub name: String,
    /// Compression method (0 = STORED, 8 = DEFLATE).
    pub method: u16,
    /// General-purpose flags from the central directory.
    pub flags: u16,
    /// Version needed to extract.
    pub version_needed: u16,
    /// DOS modification time.
    pub dos_time: u16,
    /// DOS modification date.
    pub dos_date: u16,
    /// Unix mode in the high 16 bits.
    pub external_attr: u32,
    /// Internal attributes.
    pub internal_attr: u16,
    /// Extra field, verbatim.
    pub extra: Vec<u8>,
    /// Entry comment, verbatim.
    pub comment: Vec<u8>,
    /// Compressed size declared by the central directory.
    pub compressed_size: u32,
    /// Uncompressed size declared by the central directory.
    pub uncompressed_size: u32,
    /// CRC-32 declared by the central directory.
    pub crc32: u32,
    /// Version needed to extract, from the local file header.
    pub local_version_needed: u16,
    /// General-purpose flags, from the local file header.
    pub local_flags: u16,
    /// Compression method, from the local file header.
    pub local_method: u16,
    /// DOS modification time, from the local file header.
    pub local_dos_time: u16,
    /// DOS modification date, from the local file header.
    pub local_dos_date: u16,
    /// CRC-32, from the local file header.
    pub local_crc32: u32,
    /// Compressed size, from the local file header.
    pub local_compressed_size: u32,
    /// Uncompressed size, from the local file header.
    pub local_uncompressed_size: u32,
    /// Offset of this entry's compressed data in the archive.
    pub data_start: usize,
    /// End offset (exclusive) of this entry's compressed data.
    pub data_end: usize,
}

impl Archive<'_> {
    /// Decompress one entry and verify its declared size and CRC-32.
    ///
    /// Returns `E500` when the name is absent, `E501` for an unknown method, and
    /// `E507` when the decompressed length or CRC-32 does not match the central
    /// directory.
    pub fn read_entry(&self, name: &str) -> Result<Vec<u8>, Diagnostic> {
        let entry = self
            .entries
            .iter()
            .find(|entry| entry.name == name)
            .ok_or_else(|| {
                Diagnostic::new(
                    "E500",
                    Some(name.to_owned()),
                    format!("entry `{name}` is not present"),
                )
            })?;

        let compressed = self
            .bytes
            .get(entry.data_start..entry.data_end)
            .ok_or_else(|| {
                Diagnostic::new(
                    "E500",
                    Some(entry.name.clone()),
                    format!("entry `{}` data range is out of bounds", entry.name),
                )
            })?;

        let data = match entry.method {
            METHOD_STORE => compressed.to_vec(),
            METHOD_DEFLATE => {
                // Bound the read so a crafted entry cannot expand without limit.
                let decoder = DeflateDecoder::new(compressed);
                let mut limited = decoder.take(u64::from(entry.uncompressed_size) + 1);
                let mut data = Vec::new();
                limited.read_to_end(&mut data).map_err(|error| {
                    Diagnostic::new(
                        "E507",
                        Some(entry.name.clone()),
                        format!("decompression failed: {error}"),
                    )
                })?;
                data
            }
            other => {
                return Err(Diagnostic::new(
                    "E501",
                    Some(entry.name.clone()),
                    format!("unsupported compression method {other}"),
                ));
            }
        };

        if data.len() != entry.uncompressed_size as usize {
            return Err(Diagnostic::new(
                "E507",
                Some(entry.name.clone()),
                format!(
                    "decompressed size {} does not match declared {}",
                    data.len(),
                    entry.uncompressed_size
                ),
            ));
        }

        let crc = crc32fast::hash(&data);
        if crc != entry.crc32 {
            return Err(Diagnostic::new(
                "E507",
                Some(entry.name.clone()),
                format!(
                    "CRC-32 {crc:08x} does not match declared {:08x}",
                    entry.crc32
                ),
            ));
        }

        Ok(data)
    }
}

/// Parse a ZIP archive and apply the readable safety checks.
///
/// Returns every readable-level diagnostic (`E500`–`E509`) in a [`Report`] when
/// the archive is malformed or unsafe. A zip64 archive is rejected with `E503`.
pub fn open(bytes: &[u8]) -> Result<Archive<'_>, Report> {
    let archive = match parse(bytes) {
        Ok(archive) => archive,
        Err(diagnostic) => return Err(report(diagnostic)),
    };

    let errors = readable_errors(&archive);
    if errors.is_empty() {
        Ok(archive)
    } else {
        Err(Report {
            errors,
            warnings: Vec::new(),
        })
    }
}

/// Compare an archive against the canonical producer rules (`E510`–`E522`).
pub fn check_canonical(archive: &Archive<'_>) -> Report {
    let mut errors = Vec::new();

    if !archive.comment.is_empty() {
        errors.push(Diagnostic::new(
            "E517",
            None,
            "archive comment is not allowed",
        ));
    }

    if archive
        .entries
        .first()
        .is_none_or(|entry| entry.name != "mdz.json")
    {
        errors.push(Diagnostic::new(
            "E510",
            None,
            "mdz.json must be the first entry",
        ));
    }

    if !canonical_order(&archive.entries) {
        errors.push(Diagnostic::new(
            "E518",
            None,
            "entries are not in canonical order",
        ));
    }

    for entry in &archive.entries {
        let path = Some(entry.name.clone());

        if entry.name == "mdz.json" && entry.method != METHOD_STORE {
            errors.push(Diagnostic::new(
                "E511",
                path.clone(),
                "mdz.json must be STORED",
            ));
        }
        if entry.dos_time != EPOCH_TIME || entry.dos_date != EPOCH_DATE {
            errors.push(Diagnostic::new(
                "E512",
                path.clone(),
                "timestamp is not the ZIP epoch",
            ));
        }
        if !entry.extra.is_empty() {
            errors.push(Diagnostic::new(
                "E513",
                path.clone(),
                "entry extra field is not allowed",
            ));
        }
        if entry.flags & FLAG_DATA_DESCRIPTOR != 0 {
            errors.push(Diagnostic::new(
                "E514",
                path.clone(),
                "data descriptor is not allowed",
            ));
        }
        // E511 owns the "mdz.json must be STORED" rule; mdz.json is excluded
        // here so a non-STORED manifest is reported once (E511), not twice
        // (E511 plus E515).
        if entry.name != "mdz.json" && entry.method != method_code(method_for(&entry.name)) {
            errors.push(Diagnostic::new(
                "E515",
                path.clone(),
                format!("compression method {} is not canonical", entry.method),
            ));
        }
        if entry.external_attr != EXTERNAL_ATTR_FILE {
            errors.push(Diagnostic::new(
                "E516",
                path.clone(),
                "external attributes are not 0100644",
            ));
        }
        if !entry.comment.is_empty() {
            errors.push(Diagnostic::new(
                "E517",
                path.clone(),
                "entry comment is not allowed",
            ));
        }
        if entry.version_needed != VERSION_NEEDED {
            errors.push(Diagnostic::new(
                "E519",
                path.clone(),
                format!("version needed {} is not 20", entry.version_needed),
            ));
        }
        if entry.flags & FLAG_UTF8 == 0 {
            errors.push(Diagnostic::new(
                "E520",
                path.clone(),
                "UTF-8 flag is not set",
            ));
        }
        if entry.flags != FLAG_UTF8 {
            errors.push(Diagnostic::new(
                "E521",
                path.clone(),
                format!(
                    "general purpose flags {:04x} are not exactly 0x0800",
                    entry.flags
                ),
            ));
        }
        if entry.local_version_needed != entry.version_needed
            || entry.local_flags != entry.flags
            || entry.local_method != entry.method
            || entry.local_dos_time != entry.dos_time
            || entry.local_dos_date != entry.dos_date
            || entry.local_crc32 != entry.crc32
            || entry.local_compressed_size != entry.compressed_size
            || entry.local_uncompressed_size != entry.uncompressed_size
        {
            errors.push(Diagnostic::new(
                "E522",
                path.clone(),
                "local file header fields do not match the central directory",
            ));
        }
    }

    Report {
        errors,
        warnings: Vec::new(),
    }
}

/// Structural parse. Structural failures are fatal; safety checks run later so
/// they can be aggregated across every entry.
fn parse(bytes: &[u8]) -> Result<Archive<'_>, Diagnostic> {
    let eocd = find_eocd(bytes)?;

    let disk_number = le16(bytes, eocd + 4).ok_or_else(|| unreadable("truncated EOCD"))?;
    let cd_disk = le16(bytes, eocd + 6).ok_or_else(|| unreadable("truncated EOCD"))?;
    let entries_this_disk = le16(bytes, eocd + 8).ok_or_else(|| unreadable("truncated EOCD"))?;
    let total_entries = le16(bytes, eocd + 10).ok_or_else(|| unreadable("truncated EOCD"))?;
    let cd_size = le32(bytes, eocd + 12).ok_or_else(|| unreadable("truncated EOCD"))?;
    let cd_offset = le32(bytes, eocd + 16).ok_or_else(|| unreadable("truncated EOCD"))?;

    if entries_this_disk == u16::MAX
        || total_entries == u16::MAX
        || cd_size == u32::MAX
        || cd_offset == u32::MAX
    {
        return Err(zip64());
    }

    // v0.1 supports only single-file ZIPs: no volume numbers and one disk's
    // worth of entries.
    if disk_number != 0 || cd_disk != 0 {
        return Err(unreadable("multi-disk archives are not supported"));
    }
    if entries_this_disk != total_entries {
        return Err(unreadable(
            "entry count on this disk differs from the total entry count",
        ));
    }

    // A zip64 end-of-central-directory locator sits immediately before the EOCD.
    if eocd >= 20 && le32(bytes, eocd - 20) == Some(ZIP64_EOCD_LOCATOR) {
        return Err(zip64());
    }

    let cd_start = cd_offset as usize;
    let cd_end = checked_add(cd_start, cd_size as usize)?;
    if cd_end > eocd {
        return Err(unreadable(
            "central directory extends past the end-of-central-directory record",
        ));
    }

    let comment_len = le16(bytes, eocd + 20).ok_or_else(|| unreadable("truncated EOCD"))?;
    let comment_start = checked_add(eocd, EOCD_LEN)?;
    let comment = slice(bytes, comment_start, comment_len as usize)?.to_vec();

    let mut entries = Vec::with_capacity(total_entries as usize);
    let mut cursor = cd_start;

    for _ in 0..total_entries {
        let header = slice(bytes, cursor, CENTRAL_LEN)?;
        if le32(header, 0) != Some(CENTRAL_SIGNATURE) {
            return Err(unreadable("bad central directory entry signature"));
        }

        let version_needed = le16(header, 6).unwrap_or(0);
        let flags = le16(header, 8).unwrap_or(0);
        let method = le16(header, 10).unwrap_or(0);
        let dos_time = le16(header, 12).unwrap_or(0);
        let dos_date = le16(header, 14).unwrap_or(0);
        let crc32 = le32(header, 16).unwrap_or(0);
        let compressed_size = le32(header, 20).unwrap_or(0);
        let uncompressed_size = le32(header, 24).unwrap_or(0);
        let name_len = le16(header, 28).unwrap_or(0) as usize;
        let extra_len = le16(header, 30).unwrap_or(0) as usize;
        let entry_comment_len = le16(header, 32).unwrap_or(0) as usize;
        let internal_attr = le16(header, 36).unwrap_or(0);
        let external_attr = le32(header, 38).unwrap_or(0);
        let local_offset = le32(header, 42).unwrap_or(0);

        let name_start = checked_add(cursor, CENTRAL_LEN)?;
        let name_bytes = slice(bytes, name_start, name_len)?;
        let name = match std::str::from_utf8(name_bytes) {
            Ok(name) => name.to_owned(),
            Err(_) => {
                return Err(Diagnostic::new(
                    "E505",
                    Some(String::from_utf8_lossy(name_bytes).into_owned()),
                    "entry name is not valid UTF-8",
                ));
            }
        };

        let extra_start = checked_add(name_start, name_len)?;
        let extra = slice(bytes, extra_start, extra_len)?;
        if find_extra_id(extra, ZIP64_EXTRA_ID)? {
            return Err(zip64());
        }

        let entry_comment_start = checked_add(extra_start, extra_len)?;
        let entry_comment = slice(bytes, entry_comment_start, entry_comment_len)?.to_vec();
        let next = checked_add(entry_comment_start, entry_comment_len)?;

        let local = local_header(bytes, local_offset as usize, compressed_size as usize)?;
        slice(bytes, local.data_start, compressed_size as usize)?;

        entries.push(ArchiveEntry {
            name,
            method,
            flags,
            version_needed,
            dos_time,
            dos_date,
            external_attr,
            internal_attr,
            extra: extra.to_vec(),
            comment: entry_comment,
            compressed_size,
            uncompressed_size,
            crc32,
            local_version_needed: local.version_needed,
            local_flags: local.flags,
            local_method: local.method,
            local_dos_time: local.dos_time,
            local_dos_date: local.dos_date,
            local_crc32: local.crc32,
            local_compressed_size: local.compressed_size,
            local_uncompressed_size: local.uncompressed_size,
            data_start: local.data_start,
            data_end: local.data_end,
        });

        cursor = next;
    }

    if cursor != cd_end {
        return Err(unreadable(
            "central directory size does not match the recorded entries",
        ));
    }

    Ok(Archive {
        bytes,
        comment,
        entries,
    })
}

/// Header fields located in an entry's local file header.
struct LocalHeader {
    version_needed: u16,
    flags: u16,
    method: u16,
    dos_time: u16,
    dos_date: u16,
    crc32: u32,
    compressed_size: u32,
    uncompressed_size: u32,
    data_start: usize,
    data_end: usize,
}

/// Locate an entry's compressed bytes and read its local file header.
fn local_header(
    bytes: &[u8],
    local_start: usize,
    compressed_size: usize,
) -> Result<LocalHeader, Diagnostic> {
    let header = slice(bytes, local_start, LOCAL_LEN)?;
    if le32(header, 0) != Some(LOCAL_SIGNATURE) {
        return Err(unreadable("bad local file header signature"));
    }

    let version_needed = le16(header, 4).unwrap_or(0);
    let flags = le16(header, 6).unwrap_or(0);
    let method = le16(header, 8).unwrap_or(0);
    let dos_time = le16(header, 10).unwrap_or(0);
    let dos_date = le16(header, 12).unwrap_or(0);
    let crc32 = le32(header, 14).unwrap_or(0);
    let local_compressed_size = le32(header, 18).unwrap_or(0);
    let uncompressed_size = le32(header, 22).unwrap_or(0);

    let name_len = le16(header, 26).unwrap_or(0) as usize;
    let extra_len = le16(header, 28).unwrap_or(0) as usize;

    let extra_start = checked_add(checked_add(local_start, LOCAL_LEN)?, name_len)?;
    let extra = slice(bytes, extra_start, extra_len)?;
    if find_extra_id(extra, ZIP64_EXTRA_ID)? {
        return Err(zip64());
    }

    let data_start = checked_add(extra_start, extra_len)?;
    let data_end = checked_add(data_start, compressed_size)?;
    // Validate that the whole data range is in bounds.
    slice(bytes, data_start, compressed_size)?;

    Ok(LocalHeader {
        version_needed,
        flags,
        method,
        dos_time,
        dos_date,
        crc32,
        compressed_size: local_compressed_size,
        uncompressed_size,
        data_start,
        data_end,
    })
}

/// The readable-level safety checks that run after a successful parse.
fn readable_errors(archive: &Archive) -> Vec<Diagnostic> {
    let mut errors = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();

    // A crafted archive could declare an enormous total decompressed size while
    // staying small on disk; cap the aggregate so extraction stays bounded.
    let declared: u64 = archive.entries.iter().fold(0_u64, |total, entry| {
        total.saturating_add(u64::from(entry.uncompressed_size))
    });
    if declared > MAX_TOTAL_UNCOMPRESSED {
        errors.push(Diagnostic::new(
            "E509",
            None,
            format!(
                "declared uncompressed size {declared} exceeds the implementation limit of {MAX_TOTAL_UNCOMPRESSED} bytes"
            ),
        ));
    }

    for entry in &archive.entries {
        if entry.method != METHOD_STORE && entry.method != METHOD_DEFLATE {
            errors.push(Diagnostic::new(
                "E501",
                Some(entry.name.clone()),
                format!("unsupported compression method {}", entry.method),
            ));
        }
        if entry.flags & FLAG_ENCRYPTED != 0 {
            errors.push(Diagnostic::new(
                "E502",
                Some(entry.name.clone()),
                "entry is encrypted",
            ));
        }
        if !seen.insert(entry.name.as_str()) {
            errors.push(Diagnostic::new(
                "E504",
                Some(entry.name.clone()),
                format!("duplicate entry name `{}`", entry.name),
            ));
        }
        if let Err(code) = check_package_path(&entry.name) {
            errors.push(Diagnostic::new(
                "E505",
                Some(entry.name.clone()),
                format!("unsafe entry name `{}` ({code})", entry.name),
            ));
        }
        let file_type = (entry.external_attr >> 16) & FILE_TYPE_MASK;
        if file_type != 0 && file_type != FILE_TYPE_REGULAR {
            errors.push(Diagnostic::new(
                "E506",
                Some(entry.name.clone()),
                "entry is a symlink or non-regular file",
            ));
        }
    }

    // Two entries sharing (or overlapping) one local data range would make the
    // reader retain the same bytes twice and could be used to amplify memory.
    let mut ranges: Vec<(usize, usize, &str)> = archive
        .entries
        .iter()
        .map(|entry| (entry.data_start, entry.data_end, entry.name.as_str()))
        .collect();
    ranges.sort_by_key(|(start, end, _)| (*start, *end));
    for pair in ranges.windows(2) {
        let (_, previous_end, _) = pair[0];
        let (next_start, next_end, next_name) = pair[1];
        if next_start < next_end && next_start < previous_end {
            errors.push(Diagnostic::new(
                "E508",
                Some(next_name.to_string()),
                format!("entry `{next_name}` shares compressed data with another entry"),
            ));
        }
    }

    errors
}

/// Whether `entries` is the canonical sequence: `mdz.json` first (when present)
/// and the remainder sorted by UTF-8 name bytes.
fn canonical_order(entries: &[ArchiveEntry]) -> bool {
    let actual: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
    let mut expected = actual.clone();
    expected.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
    if let Some(position) = expected.iter().position(|name| *name == "mdz.json") {
        let manifest = expected.remove(position);
        expected.insert(0, manifest);
    }
    actual == expected
}

fn method_code(method: Method) -> u16 {
    match method {
        Method::Store => METHOD_STORE,
        Method::Deflate => METHOD_DEFLATE,
    }
}

/// Find the EOCD record whose declared comment length ends exactly at the end of
/// the input. Scanning is limited to the final 65,557 bytes.
fn find_eocd(bytes: &[u8]) -> Result<usize, Diagnostic> {
    if bytes.len() < EOCD_LEN {
        return Err(unreadable(
            "input is shorter than an end-of-central-directory record",
        ));
    }

    let lowest = bytes.len().saturating_sub(EOCD_LEN + MAX_COMMENT);
    let highest = bytes.len() - EOCD_LEN;

    for offset in (lowest..=highest).rev() {
        if le32(bytes, offset) != Some(EOCD_SIGNATURE) {
            continue;
        }
        let Some(comment_len) = le16(bytes, offset + 20) else {
            continue;
        };
        if offset + EOCD_LEN + comment_len as usize == bytes.len() {
            return Ok(offset);
        }
    }

    Err(unreadable("end-of-central-directory record was not found"))
}

/// Whether `extra`, a sequence of `(id, size, data)` fields, contains `id`.
fn find_extra_id(extra: &[u8], id: u16) -> Result<bool, Diagnostic> {
    let mut offset = 0;

    while offset < extra.len() {
        let header_end = checked_add(offset, 4)?;
        let header = extra
            .get(offset..header_end)
            .ok_or_else(|| unreadable("malformed extra field"))?;
        let field_id = u16::from_le_bytes([header[0], header[1]]);
        let size = u16::from_le_bytes([header[2], header[3]]) as usize;

        if field_id == id {
            return Ok(true);
        }

        offset = checked_add(header_end, size)?;
        if offset > extra.len() {
            return Err(unreadable("extra field extends past its region"));
        }
    }

    Ok(false)
}

fn le16(bytes: &[u8], offset: usize) -> Option<u16> {
    let end = offset.checked_add(2)?;
    let slice = bytes.get(offset..end)?;
    Some(u16::from_le_bytes([slice[0], slice[1]]))
}

fn le32(bytes: &[u8], offset: usize) -> Option<u32> {
    let end = offset.checked_add(4)?;
    let slice = bytes.get(offset..end)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn slice(bytes: &[u8], start: usize, len: usize) -> Result<&[u8], Diagnostic> {
    let end = checked_add(start, len)?;
    bytes
        .get(start..end)
        .ok_or_else(|| unreadable("field extends past the end of the archive"))
}

fn checked_add(a: usize, b: usize) -> Result<usize, Diagnostic> {
    a.checked_add(b)
        .ok_or_else(|| unreadable("offset overflow"))
}

fn unreadable(message: impl Into<String>) -> Diagnostic {
    Diagnostic::new("E500", None, message)
}

fn zip64() -> Diagnostic {
    Diagnostic::new("E503", None, "zip64 structures are not supported in v0.1")
}

fn report(diagnostic: Diagnostic) -> Report {
    Report {
        errors: vec![diagnostic],
        warnings: Vec::new(),
    }
}
