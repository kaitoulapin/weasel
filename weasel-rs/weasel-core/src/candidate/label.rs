#![forbid(unsafe_code)]
//! The bounded single-wide-string format accepted by Weasel label settings.
//! Invalid/overflowing printf strings produce no label instead of calling
//! a variadic formatter with missing or wrongly typed arguments.
const MAX_LABEL_UNITS: usize = 127;
const SPACE: u16 = b' ' as u16;
fn terminated(input: &[u16]) -> &[u16] {
    &input[..input.iter().position(|u| *u == 0).unwrap_or(input.len())]
}
fn digits(input: &[u16], i: &mut usize) -> Option<usize> {
    let mut value = 0usize;
    while let Some(d) = input.get(*i).copied().filter(|u| (48..=57).contains(u)) {
        value = value.checked_mul(10)?.checked_add((d - 48) as usize)?;
        *i += 1;
    }
    Some(value)
}
fn format_impl(label: &[u16], format: &[u16]) -> Option<Vec<u16>> {
    let label = terminated(label);
    let format = terminated(format);
    let mut output = Vec::with_capacity(MAX_LABEL_UNITS.min(format.len() + label.len()));
    let mut i = 0;
    let mut substituted = false;
    while i < format.len() {
        let unit = format[i];
        i += 1;
        if unit != u16::from(b'%') {
            output.push(unit);
        } else if format.get(i) == Some(&u16::from(b'%')) {
            i += 1;
            output.push(u16::from(b'%'));
        } else {
            if substituted {
                return None;
            }
            substituted = true;
            let mut left = false;
            let mut zero = false;
            while let Some(&flag) = format.get(i) {
                match flag {
                    45 => left = true,
                    48 => zero = true,
                    43 | 32 | 35 => {}
                    _ => break,
                }
                i += 1;
            }
            let width = digits(format, &mut i)?;
            let precision = if format.get(i) == Some(&u16::from(b'.')) {
                i += 1;
                Some(digits(format, &mut i)?)
            } else {
                None
            };
            let wide = matches!(format.get(i), Some(108 | 119));
            if wide {
                i += 1;
            }
            let conversion = *format.get(i)?;
            // MSVC wide printf: %s / %ls / %ws and %lS / %wS take wide strings.
            // Narrow-string, pointer, numeric and additional argument
            // conversions do not have valid arguments in this call site.
            if conversion != u16::from(b's') && !(wide && conversion == u16::from(b'S')) {
                return None;
            }
            i += 1;
            let len = precision.unwrap_or(label.len()).min(label.len());
            let padding = width.saturating_sub(len);
            if output.len().saturating_add(len).saturating_add(padding) > MAX_LABEL_UNITS {
                return None;
            }
            if !left {
                output.extend(std::iter::repeat_n(
                    if zero { u16::from(b'0') } else { SPACE },
                    padding,
                ));
            }
            output.extend_from_slice(&label[..len]);
            if left {
                output.extend(std::iter::repeat_n(SPACE, padding));
            }
        }
        if output.len() > MAX_LABEL_UNITS {
            return None;
        }
    }
    Some(output)
}
/// Fallible form for protocol assembly, which must distinguish an invalid
/// format from a valid empty label.
pub fn try_format_candidate_label(label: &[u16], format: &[u16]) -> Option<Vec<u16>> {
    format_impl(label, format)
}

pub fn format_candidate_label(label: &[u16], format: &[u16]) -> Vec<u16> {
    try_format_candidate_label(label, format).unwrap_or_default()
}
#[cfg(test)]
mod tests {
    use super::*;
    fn f(label: &str, format: &str) -> String {
        String::from_utf16_lossy(&format_candidate_label(
            &label.encode_utf16().collect::<Vec<_>>(),
            &format.encode_utf16().collect::<Vec<_>>(),
        ))
    }
    #[test]
    fn compatible_string_formats() {
        assert_eq!(f("1", "[%s] %%"), "[1] %");
        assert_eq!(f("abc", "%5.2ls"), "   ab");
        assert_eq!(f("abc", "%-5.2s"), "ab   ");
        assert_eq!(f("abc", "%05s"), "00abc");
        assert_eq!(f("", "%s."), ".");
        assert_eq!(f("a", "literal"), "literal");
        assert_eq!(f("中文", "%s"), "中文");
    }
    #[test]
    fn rejects_missing_arguments_and_legacy_overflow() {
        for format in ["%s%s", "%n", "%d", "%*s", "%", "%999s", "%hs"] {
            assert!(f("1", format).is_empty());
        }
        assert_eq!(f("x", "%127s").len(), 127);
        assert!(f("x", "%128s").is_empty());
        assert_eq!(
            format_candidate_label(&[0xd800, 0, 65], &[37, 115]),
            [0xd800]
        );
    }
}
