//! Text to the bytes of plain values: the other way round of the readers in the parent module.

use super::super::*;

pub(super) type R<T> = Result<T, String>;

/// An integer as the XML writes them: decimal (maybe negative) or `0x` hex.
pub(super) fn int(s: &str) -> R<i128> {
    let t = s.trim();
    let parsed = match t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        Some(hex) => i128::from_str_radix(hex, 16),
        None => t.parse::<i128>(),
    };
    parsed.map_err(|_| format!("\"{s}\" is not a number"))
}

pub(super) fn float(s: &str) -> R<f32> {
    s.trim().parse::<f32>().map_err(|_| format!("\"{s}\" is not a number"))
}

fn boolean(s: &str) -> R<u8> {
    match s.trim() {
        "true" | "True" | "1" => Ok(1),
        "false" | "False" | "0" => Ok(0),
        other => Err(format!("\"{other}\" is not true or false")),
    }
}

/// The half-precision float that reads back as `v` (the nearest one).
pub(super) fn f32_to_f16(v: f32) -> u16 {
    if v.is_nan() {
        return 0x7E00;
    }
    let sign = if v.is_sign_negative() { 0x8000u16 } else { 0 };
    let bits = v.abs().to_bits();
    let exp = (bits >> 23) as i32 - 127 + 15;
    let mant = bits & 0x7F_FFFF;
    if exp >= 31 {
        return sign | 0x7C00;
    }
    // Truncated; the neighbours are tried for the one that is nearest.
    let near = match exp {
        1.. => ((exp as u32) << 10 | mant >> 13) as u16,
        -10..=0 => ((mant | 0x80_0000) >> (14 - exp)) as u16,
        _ => 0,
    };
    let best = (near.saturating_sub(1)..=(near + 1).min(0x7C00)).min_by(|a, b| {
        let (da, db) = ((f16_to_f32(*a) - v.abs()).abs(), (f16_to_f32(*b) - v.abs()).abs());
        da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
    });
    sign | best.unwrap_or(near)
}

/// The `size` little-endian bytes of the integer in `text`, signed or unsigned.
pub(super) fn int_of_size(text: &str, size: usize) -> R<Vec<u8>> {
    let v = int(text)?;
    let bits = size * 8;
    if v < -(1i128 << (bits - 1)) || v >= 1i128 << bits {
        return Err(format!("{} does not fit {bits} bits", text.trim()));
    }
    Ok(v.to_le_bytes()[..size].to_vec())
}

/// The bytes of a plain number or boolean entry (see `number_text`); `None` for other kinds.
pub(super) fn number_bytes(kind: u8, text: &str) -> R<Option<Vec<u8>>> {
    let bytes = match kind {
        ty::BOOLEAN => boolean(text).map(|b| vec![b]),
        ty::HALF => float(text).map(|v| f32_to_f16(v).to_le_bytes().to_vec()),
        ty::FLOAT => float(text).map(|v| v.to_le_bytes().to_vec()),
        _ => match integer_size(kind) {
            Some(size) => int_of_size(text, size),
            None => return Ok(None),
        },
    };
    bytes.map(Some)
}

fn integer_size(kind: u8) -> Option<usize> {
    match kind {
        ty::BYTE_ENUM | ty::UBYTE | ty::SBYTE => Some(1),
        ty::SHORT_ENUM | ty::USHORT | ty::SSHORT => Some(2),
        ty::SINT | ty::UINT => Some(4),
        ty::ULONG | ty::ULONG2 => Some(8),
        _ => None,
    }
}

/// The numbers of a raw array: separated by white space or commas.
pub(super) fn tokens(text: &str) -> Vec<&str> {
    text.split(|c: char| c.is_whitespace() || c == ',').filter(|t| !t.is_empty()).collect()
}

/// `size` bytes holding these floats, the rest zero.
pub(super) fn float_bytes(values: &[f32], size: usize) -> R<Vec<u8>> {
    if values.len() * 4 > size {
        return Err(format!("{} numbers do not fit {size} bytes", values.len()));
    }
    let mut out: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
    out.resize(size, 0);
    Ok(out)
}

/// The 64-bit hash behind `hash_XXXXXXXX…` text; 0 when empty.
pub(super) fn hash64(text: &str) -> R<u64> {
    match text.trim().strip_prefix("hash_") {
        Some(h) => u64::from_str_radix(h, 16).map_err(|_| format!("\"{text}\" is not a hash")),
        None if text.trim().is_empty() => Ok(0),
        None => Err(format!("\"{text}\" is not a hash")),
    }
}

/// One item of a number array, as `array_items` writes it.
pub(super) fn item_bytes(kind: u8, size: usize, text: &str) -> R<Vec<u8>> {
    match kind {
        ty::BOOLEAN => Ok(vec![boolean(text)?]),
        ty::UINT | ty::USHORT | ty::UBYTE | ty::ULONG | ty::ULONG2 | ty::SINT | ty::SSHORT => {
            Ok(int_of_size(text, size)?)
        }
        ty::FLOAT | ty::FLOAT_XYZ | ty::FLOAT_XYZW | ty::VEC3_PADDED | ty::VEC3 | ty::VEC2 => {
            let floats: Vec<f32> = tokens(text).into_iter().map(float).collect::<R<_>>()?;
            float_bytes(&floats, size)
        }
        ty::HASH64 => Ok(hash64(text)?.to_le_bytes().to_vec()),
        ty::HASH | ty::HASH2 => Ok(names::parse_value(text.trim()).to_le_bytes().to_vec()),
        other => Err(format!("unexpected array item type {other:#04x}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halves_read_back() {
        for bits in (0..0x7C00u16).chain(0x8000..0xFC00) {
            assert_eq!(f32_to_f16(f16_to_f32(bits)), bits, "{bits:#06x}");
        }
        assert_eq!(f32_to_f16(1.0e9), 0x7C00);
    }

    #[test]
    fn numbers() {
        assert_eq!(number_bytes(ty::UINT, "0xFF000001").unwrap().unwrap(), 0xFF00_0001u32.to_le_bytes());
        assert_eq!(number_bytes(ty::SINT, "-2").unwrap().unwrap(), (-2i32).to_le_bytes());
        assert_eq!(number_bytes(ty::BOOLEAN, "true").unwrap().unwrap(), [1]);
        assert!(number_bytes(ty::BOOLEAN, "yes").is_err());
        assert!(number_bytes(ty::USHORT, "70000").is_err());
        assert!(number_bytes(ty::SBYTE, "-129").is_err());
        assert!(number_bytes(ty::HASH, "x").unwrap().is_none());
    }
}
