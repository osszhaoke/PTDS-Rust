use crate::{Error, Result};
use serde::de::{DeserializeSeed, MapAccess, SeqAccess, Visitor};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fmt;
struct Seed(usize);
impl<'de> DeserializeSeed<'de> for Seed {
    type Value = Value;
    fn deserialize<D: serde::Deserializer<'de>>(
        self,
        d: D,
    ) -> std::result::Result<Value, D::Error> {
        if self.0 > 16 {
            return Err(serde::de::Error::custom("DEPTH"));
        }
        d.deserialize_any(self)
    }
}
impl<'de> Visitor<'de> for Seed {
    type Value = Value;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("PTDS-C14N/1 value")
    }
    fn visit_bool<E: serde::de::Error>(self, v: bool) -> std::result::Result<Value, E> {
        Ok(Value::Bool(v))
    }
    fn visit_unit<E: serde::de::Error>(self) -> std::result::Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_str<E: serde::de::Error>(self, v: &str) -> std::result::Result<Value, E> {
        Ok(Value::String(v.into()))
    }
    fn visit_string<E: serde::de::Error>(self, v: String) -> std::result::Result<Value, E> {
        Ok(Value::String(v))
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> std::result::Result<Value, A::Error> {
        let mut v = Vec::new();
        while let Some(x) = seq.next_element_seed(Seed(self.0 + 1))? {
            v.push(x)
        }
        Ok(Value::Array(v))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> std::result::Result<Value, A::Error> {
        let mut out = serde_json::Map::new();
        while let Some(key) = map.next_key::<String>()? {
            if !key.is_ascii() || out.contains_key(&key) {
                return Err(serde::de::Error::custom("KEY"));
            }
            let v = map.next_value_seed(Seed(self.0 + 1))?;
            out.insert(key, v);
        }
        Ok(Value::Object(out))
    }
}
pub fn parse(bytes: &[u8]) -> Result<Value> {
    let mut d = serde_json::Deserializer::from_slice(bytes);
    let v = Seed(0)
        .deserialize(&mut d)
        .map_err(|_| Error::new("INVALID_JSON"))?;
    d.end().map_err(|_| Error::new("INVALID_JSON"))?;
    Ok(v)
}
/// The byte stream also feeds the length limit and SHA-256 without allocating a second full document.
fn string(s: &str, emit: &mut impl FnMut(&[u8])) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    emit(b"\"");
    let raw = s.as_bytes();
    let mut from = 0;
    for (i, &c) in raw.iter().enumerate() {
        if c >= 32 && c != b'"' && c != b'\\' { continue; }
        if from < i { emit(&raw[from..i]); }
        match c {
            b'"' => emit(b"\\\""),
            b'\\' => emit(b"\\\\"),
            _ => emit(&[b'\\', b'u', b'0', b'0', HEX[(c >> 4) as usize], HEX[(c & 15) as usize]]),
        }
        from = i + 1;
    }
    if from < raw.len() { emit(&raw[from..]); }
    emit(b"\"");
}
fn encode(v: &Value, emit: &mut impl FnMut(&[u8]), depth: usize) -> Result<()> {
    if depth > 16 { return Err(Error::new("JSON_DEPTH")); }
    match v {
        Value::Null => emit(b"null"),
        Value::Bool(b) => emit(if *b { b"true" } else { b"false" }),
        Value::String(s) => string(s, emit),
        Value::Number(_) => return Err(Error::new("JSON_NUMBER_FORBIDDEN")),
        Value::Array(values) => {
            emit(b"[");
            for (i, value) in values.iter().enumerate() {
                if i > 0 { emit(b","); }
                encode(value, emit, depth + 1)?;
            }
            emit(b"]");
        }
        Value::Object(map) => {
            emit(b"{");
            let mut keys: Vec<_> = map.keys().collect();
            keys.sort_unstable();
            for (i,key) in keys.into_iter().enumerate() {
                if !key.is_ascii() { return Err(Error::new("JSON_KEY")); }
                if i > 0 { emit(b","); }
                string(key, emit);
                emit(b":");
                encode(&map[key], emit, depth + 1)?;
            }
            emit(b"}");
        }
    }
    Ok(())
}
pub fn bytes(v: &Value) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    encode(v, &mut |chunk| out.extend_from_slice(chunk), 0)?;
    Ok(out)
}
pub(crate) fn encoded_len(v: &Value) -> Result<usize> {
    let mut len = 0;
    encode(v, &mut |chunk| len += chunk.len(), 0)?;
    Ok(len)
}
pub fn value<T: serde::Serialize>(v: &T) -> Result<Value> {
    serde_json::to_value(v).map_err(|_| Error::new("SERIALIZATION"))
}
pub fn sha256(b: &[u8]) -> String {
    format!("{:x}", Sha256::digest(b))
}
pub fn digest(purpose: &str, v: &Value) -> Result<String> {
    if ![
        "preview/1",
        "command/1",
        "definition/1",
        "input/1",
        "export/1",
    ]
    .contains(&purpose)
    {
        return Err(Error::new("HASH_PURPOSE"));
    }
    use std::io::{BufWriter, Write};
    let mut hash = Sha256::new();
    hash.update(purpose.as_bytes());
    hash.update([0]);
    // Buffer the many punctuation and escaping fragments into contiguous hash updates.
    {
        let mut sink = BufWriter::with_capacity(32768, &mut hash);
        encode(v, &mut |chunk| sink.write_all(chunk).expect("SHA-256 is an infallible sink"), 0)?;
        sink.flush().expect("SHA-256 is an infallible sink");
    }
    Ok(format!("{:x}", hash.finalize()))
}
/// Bounded streaming integrity calculation for host-owned files.
pub fn reader_hash(
    reader: &mut dyn std::io::Read,
    limit: u64,
    cancel: &dyn Fn() -> bool,
) -> Result<(String, u64)> {
    let mut hash = Sha256::new();
    let mut size = 0u64;
    let mut buffer = [0u8; 65536];
    loop {
        if cancel() {
            return Err(Error::new("CANCELLED"));
        }
        let n = reader
            .read(&mut buffer)
            .map_err(|_| Error::new("INPUT_IO"))?;
        if n == 0 {
            break;
        }
        size = size
            .checked_add(n as u64)
            .ok_or_else(|| Error::new("OVERFLOW"))?;
        if size > limit {
            return Err(Error::new("LIMIT_EXCEEDED"));
        }
        hash.update(&buffer[..n]);
    }
    Ok((format!("{:x}", hash.finalize()), size))
}

pub fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for b in bytes.chunks(3) {
        let n = (u32::from(b[0]) << 16)
            | (u32::from(*b.get(1).unwrap_or(&0)) << 8)
            | u32::from(*b.get(2).unwrap_or(&0));
        out.push(T[((n >> 18) & 63) as usize] as char);
        out.push(T[((n >> 12) & 63) as usize] as char);
        out.push(if b.len() > 1 {
            T[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if b.len() > 2 {
            T[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}
