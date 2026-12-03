use crate::{Error, Result};

const TWO: &[u8] = include_bytes!("../../../resources/gb18030-two-byte-v1.bin");
const FOUR: &[u8] = include_bytes!("../../../resources/gb18030-ranges-v1.bin");
fn word(data: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]])
}
pub(crate) fn decode_gb(data: &[u8]) -> Result<String> {
    let invalid = || Error::new("TABLE_ENCODING");
    let mut result = String::with_capacity(data.len());
    let mut i = 0;
    while i < data.len() {
        let a = data[i];
        i += 1;
        if a < 128 {
            result.push(char::from(a));
            continue;
        }
        if !(0x81..=0xfe).contains(&a) {
            return Err(invalid());
        }
        let b = *data.get(i).ok_or_else(invalid)?;
        i += 1;
        let code = if b.is_ascii_digit() {
            let c = *data.get(i).ok_or_else(invalid)?;
            let d = *data.get(i + 1).ok_or_else(invalid)?;
            i += 2;
            if !(0x81..=0xfe).contains(&c) || !d.is_ascii_digit() {
                return Err(invalid());
            }
            let ptr =
                ((u32::from(a - 0x81) * 10 + u32::from(b - b'0')) * 126 + u32::from(c - 0x81)) * 10
                    + u32::from(d - b'0');
            let mut low = 0;
            let mut high = FOUR.len() / 12;
            while low < high {
                let mid = (low + high) / 2;
                if word(FOUR, mid * 12) <= ptr {
                    low = mid + 1
                } else {
                    high = mid
                }
            }
            let j = low.checked_sub(1).ok_or_else(invalid)? * 12;
            let delta = ptr - word(FOUR, j);
            if delta >= word(FOUR, j + 8) {
                return Err(invalid());
            }
            word(FOUR, j + 4) + delta
        } else {
            if !(0x40..=0xfe).contains(&b) || b == 0x7f {
                return Err(invalid());
            }
            let at = usize::from(a - 0x81) * 190 + usize::from(b - 0x40 - u8::from(b > 0x7f));
            word(TWO, at * 4)
        };
        if code == 0 {
            return Err(invalid());
        }
        result.push(char::from_u32(code).ok_or_else(invalid)?);
    }
    Ok(result)
}
