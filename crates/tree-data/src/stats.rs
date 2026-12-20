//! Node stat lines -> (template, value) pairs.
//!
//! GGG ships stats as display text (markup already stripped by the loader), so
//! the template is the text with its first number replaced by `#`:
//! `"15% increased Projectile Damage"` -> (`"#% increased Projectile Damage"`, 15).
//!
//! SEAM: [`StatKey`] is the identity used to sum stats. Today it is the text
//! template; once RePoE numeric stat ids are wired per node, produce those
//! instead and keep the template only as the display string.

/// Identity of a stat for summing (currently the text template).
pub type StatKey = String;

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedStat {
    pub key: StatKey,
    /// `None` for lines with no single summable number (kept verbatim).
    pub value: Option<f64>,
}

/// Split a stat line at its first number. A line with no number, or with a
/// range (`5 to 10`), is returned verbatim with no value so it is never lost.
pub fn parse_stat(line: &str) -> ParsedStat {
    let verbatim = || ParsedStat {
        key: line.to_owned(),
        value: None,
    };
    let b = line.as_bytes();
    let Some(start) = b.iter().position(u8::is_ascii_digit) else {
        return verbatim();
    };
    let mut end = start;
    while end < b.len()
        && (b[end].is_ascii_digit()
            || (b[end] == b'.' && end + 1 < b.len() && b[end + 1].is_ascii_digit()))
    {
        end += 1;
    }
    let Ok(mut value) = line[start..end].parse::<f64>() else {
        return verbatim();
    };
    // Numbers glued to letters (e.g. "Minion2") are not values.
    if start > 0 && b[start - 1].is_ascii_alphabetic() {
        return verbatim();
    }
    // Range "# to #": not summable as one number.
    if line[end..].trim_start().starts_with("to ")
        && line[end..].trim_start()[3..].starts_with(|c: char| c.is_ascii_digit())
    {
        return verbatim();
    }
    // A leading '-' is part of the value; '+' stays in the template ("+#").
    let mut from = start;
    if from > 0 && b[from - 1] == b'-' {
        value = -value;
        from -= 1;
    }
    let mut key = String::with_capacity(line.len());
    key.push_str(&line[..from]);
    key.push('#');
    key.push_str(&line[end..]);
    ParsedStat {
        key,
        value: Some(value),
    }
}

/// Format a summed value for display with its template.
pub fn format_stat(key: &str, value: f64) -> String {
    let v = if (value - value.round()).abs() < 1e-9 {
        format!("{}", value.round() as i64)
    } else {
        format!("{value:.1}")
    };
    key.replacen('#', &v, 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_real_shaped_lines() {
        let p = parse_stat("15% increased Projectile Damage");
        assert_eq!(
            (p.key.as_str(), p.value),
            ("#% increased Projectile Damage", Some(15.0))
        );
        let p = parse_stat("+5 to any Attributes");
        assert_eq!(
            (p.key.as_str(), p.value),
            ("+# to any Attributes", Some(5.0))
        );
        let p = parse_stat("6% reduced Movement Speed Penalty");
        assert_eq!(p.key, "#% reduced Movement Speed Penalty");
        // later numbers stay in the template, so conditions never merge
        let p = parse_stat("15% increased Melee Damage on targets within 2 metres");
        assert_eq!(
            p.key,
            "#% increased Melee Damage on targets within 2 metres"
        );
        // ranges and number-free lines are kept verbatim
        assert_eq!(parse_stat("Adds 5 to 10 Fire Damage").value, None);
        assert_eq!(parse_stat("Cannot be Frozen").value, None);
        assert_eq!(format_stat("#% increased Life", 30.0), "30% increased Life");
    }
}
