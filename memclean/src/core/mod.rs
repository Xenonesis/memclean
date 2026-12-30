pub mod memory;
pub mod combine;
pub mod ntdll;
pub mod privileges;
pub mod process;
pub mod timer_res;
pub mod disk;
pub mod updater;
pub mod network;
pub mod vram;
pub mod cpu;
pub mod telemetry;

/// Zero-allocation case-insensitive comparison between a UTF-16 slice (without NUL)
/// and a UTF-8 string (trimmed). Fast-paths ASCII without any heap allocation.
#[inline]
pub(crate) fn utf16_eq_ignore_ascii_case(wide: &[u16], target: &str) -> bool {
    let trimmed = target.trim();
    if trimmed.is_ascii() {
        let bytes = trimmed.as_bytes();
        if wide.len() != bytes.len() {
            return false;
        }
        for (&w, &b) in wide.iter().zip(bytes.iter()) {
            if w > 0x7F || (w as u8).to_ascii_lowercase() != b.to_ascii_lowercase() {
                return false;
            }
        }
        true
    } else {
        let mut wide_iter = wide.iter().copied();
        for u in trimmed.encode_utf16() {
            let Some(w) = wide_iter.next() else {
                return false;
            };
            if w <= 0x7F && u <= 0x7F {
                if (w as u8).to_ascii_lowercase() != (u as u8).to_ascii_lowercase() {
                    return false;
                }
            } else if w != u {
                return false;
            }
        }
        wide_iter.next().is_none()
    }
}

/// Zero-allocation check whether a UTF-16 slice matches an exact ASCII literal.
#[inline]
pub(crate) fn utf16_eq_ascii(wide: &[u16], ascii: &str) -> bool {
    let bytes = ascii.as_bytes();
    if wide.len() != bytes.len() {
        return false;
    }
    wide.iter()
        .zip(bytes.iter())
        .all(|(&w, &b)| w == b as u16)
}

/// Zero-allocation check whether a UTF-16 process name matches any entry in `exclusions`.
#[inline]
pub(crate) fn utf16_matches_any_exclusion(wide: &[u16], exclusions: &[String]) -> bool {
    exclusions
        .iter()
        .any(|ex| utf16_eq_ignore_ascii_case(wide, ex))
}