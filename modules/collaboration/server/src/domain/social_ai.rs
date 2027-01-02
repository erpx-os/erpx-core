use crate::domain::beta_reads::AiDraftKind;

/// TS `AiDraftKind` wire value.
pub fn kind_str(kind: AiDraftKind) -> &'static str {
    match kind {
        AiDraftKind::Summary => "summary",
        AiDraftKind::Task => "task",
    }
}

/// TS `z.iso.datetime({ offset: true })`: `YYYY-MM-DDTHH:mm:ss` with an
/// optional fraction and a `Z` or `±HH:mm` offset, real calendar dates only.
pub fn valid_iso_datetime_offset(value: &str) -> bool {
    let bytes = value.as_bytes();
    let digit = |at: usize| bytes.get(at).is_some_and(|byte| byte.is_ascii_digit());
    if bytes.len() < 20
        || !(0..4).all(digit)
        || bytes[4] != b'-'
        || !digit(5)
        || !digit(6)
        || bytes[7] != b'-'
        || !digit(8)
        || !digit(9)
        || bytes[10] != b'T'
        || !digit(11)
        || !digit(12)
        || bytes[13] != b':'
        || !digit(14)
        || !digit(15)
        || bytes[16] != b':'
        || !digit(17)
        || !digit(18)
    {
        return false;
    }
    let num = |from: usize, len: usize| value[from..from + len].parse::<i64>().unwrap_or(-1);
    let (year, month, day) = (num(0, 4), num(5, 2), num(8, 2));
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    if day < 1 || day > days || num(11, 2) > 23 || num(14, 2) > 59 || num(17, 2) > 59 {
        return false;
    }
    let mut rest = &value[19..];
    if let Some(frac) = rest.strip_prefix('.') {
        let digits = frac.len() - frac.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        if digits == 0 {
            return false;
        }
        rest = &frac[digits..];
    }
    if rest == "Z" {
        return true;
    }
    let Some(offset) = rest.strip_prefix(['+', '-']) else {
        return false;
    };
    offset.len() == 5
        && offset.as_bytes()[2] == b':'
        && offset[..2].bytes().all(|byte| byte.is_ascii_digit())
        && offset[3..].bytes().all(|byte| byte.is_ascii_digit())
        && offset[..2].parse::<i64>().unwrap_or(99) <= 23
        && offset[3..].parse::<i64>().unwrap_or(99) <= 59
}
