//! Read bounded, single-disk OOXML ZIP members in memory. Paths are never extracted.
use crate::{Error, Result};
use std::{collections::BTreeMap, io::Read};

const LIMIT: usize = 6 * 1024 * 1024;
fn bad() -> Error {
    Error::new("CORRUPT_WORKBOOK")
}
fn short(b: &[u8], i: usize) -> Result<usize> {
    Ok(usize::from(u16::from_le_bytes(
        b.get(i..i + 2).ok_or_else(bad)?.try_into().unwrap(),
    )))
}
fn long(b: &[u8], i: usize) -> Result<usize> {
    Ok(u32::from_le_bytes(b.get(i..i + 4).ok_or_else(bad)?.try_into().unwrap()) as usize)
}
struct Member {
    start: usize,
    compressed: usize,
    size: usize,
    method: usize,
    crc: u32,
}
pub struct Package<'a> {
    bytes: &'a [u8],
    entries: BTreeMap<String, Member>,
}
impl<'a> Package<'a> {
    pub fn new(b: &'a [u8]) -> Result<Self> {
        if b.len() > crate::csv_input::MAX_BYTES {
            return Err(Error::new("FILE_SIZE_LIMIT"));
        }
        if b.starts_with(&[0xd0, 0xcf, 0x11, 0xe0]) {
            return Err(Error::new("ENCRYPTED_OR_LEGACY_CONTAINER"));
        }
        let from = b.len().saturating_sub(65557);
        let end = b[from..]
            .windows(4)
            .rposition(|x| x == b"PK\x05\x06")
            .map(|i| i + from)
            .ok_or_else(bad)?;
        if short(b, end + 4)? != 0
            || short(b, end + 6)? != 0
            || end + 22 + short(b, end + 20)? != b.len()
        {
            return Err(bad());
        }
        let count = short(b, end + 10)?;
        let start = long(b, end + 16)?;
        let mut p = start;
        if count == 0
            || count > 256
            || short(b, end + 8)? != count
            || start + long(b, end + 12)? != end
        {
            return Err(Error::new("WORKBOOK_PACKAGE_LIMIT"));
        }
        let mut entries = BTreeMap::new();
        let mut bounds = Vec::new();
        let mut expanded = 0;
        for _ in 0..count {
            if b.get(p..p + 4) != Some(b"PK\x01\x02") {
                return Err(bad());
            }
            let flags = short(b, p + 8)?;
            let method = short(b, p + 10)?;
            let crc = long(b, p + 16)? as u32;
            let compressed = long(b, p + 20)?;
            let size = long(b, p + 24)?;
            let name_len = short(b, p + 28)?;
            let name = std::str::from_utf8(b.get(p + 46..p + 46 + name_len).ok_or_else(bad)?)
                .map_err(|_| bad())?;
            if flags & 1 != 0 {
                return Err(Error::new("ENCRYPTED_WORKBOOK"));
            }
            if flags & !0x080e != 0 || !matches!(method, 0 | 8) || short(b, p + 34)? != 0 {
                return Err(bad());
            }
            if name.is_empty()
                || name.len() > 512
                || name.starts_with('/')
                || name.contains(['\\', ':'])
                || name.chars().any(char::is_control)
                || name.split('/').any(|s| s == "." || s == "..")
            {
                return Err(bad());
            }
            expanded += size;
            if size > LIMIT || expanded > 24 * 1024 * 1024 {
                return Err(Error::new("EXPANSION_LIMIT"));
            }
            let local = long(b, p + 42)?;
            if b.get(local..local + 4) != Some(b"PK\x03\x04")
                || short(b, local + 6)? != flags
                || short(b, local + 8)? != method as usize
            {
                return Err(bad());
            }
            if flags & 8 == 0
                && (long(b, local + 14)? as u32 != crc
                    || long(b, local + 18)? != compressed
                    || long(b, local + 22)? != size)
            {
                return Err(bad());
            }
            let l = short(b, local + 26)?;
            let data = local + 30 + l + short(b, local + 28)?;
            if b.get(local + 30..local + 30 + l) != Some(name.as_bytes())
                || data + compressed > start
            {
                return Err(bad());
            }
            bounds.push((local, data + compressed));
            p += 46 + name_len + short(b, p + 30)? + short(b, p + 32)?;
            if entries
                .insert(
                    name.to_owned(),
                    Member {
                        start: data,
                        compressed,
                        size,
                        method,
                        crc,
                    },
                )
                .is_some()
            {
                return Err(bad());
            }
        }
        bounds.sort_unstable();
        if p != end || bounds.windows(2).any(|w| w[0].1 > w[1].0) {
            return Err(bad());
        }
        Ok(Self { bytes: b, entries })
    }
    pub fn read(&self, key: &str) -> Result<Vec<u8>> {
        let m = self
            .entries
            .get(key)
            .ok_or(Error::new("WORKBOOK_PART_MISSING"))?;
        let raw = &self.bytes[m.start..m.start + m.compressed];
        let out = if m.method == 0 {
            if m.size != raw.len() {
                return Err(bad());
            }
            raw.to_vec()
        } else {
            let decoder = flate2::read::DeflateDecoder::new(raw);
            let mut bounded = decoder.take((m.size + 1) as u64);
            let mut output = Vec::with_capacity(m.size.min(8192));
            bounded.read_to_end(&mut output).map_err(|_| bad())?;
            if bounded.into_inner().total_in() != raw.len() as u64 {
                return Err(bad());
            }
            output
        };
        if out.len() != m.size || crc32fast::hash(&out) != m.crc {
            return Err(bad());
        }
        Ok(out)
    }
}
