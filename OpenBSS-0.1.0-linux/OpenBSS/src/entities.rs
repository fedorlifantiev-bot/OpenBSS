use std::{collections::HashMap, sync::OnceLock};

fn names() -> &'static HashMap<&'static str, String> {
    static TABLE: OnceLock<HashMap<&str, String>> = OnceLock::new();
    TABLE.get_or_init(|| {
        include_str!("entities.tsv")
            .lines()
            .map(|line| {
                let (key, points) = line.split_once('\t').unwrap();
                (
                    key,
                    points
                        .split(',')
                        .map(|n| char::from_u32(n.parse().unwrap()).unwrap())
                        .collect(),
                )
            })
            .collect()
    })
}

fn numeric(n: u32) -> char {
    // HTML's legacy Windows-1252 replacements for C1 references.
    const C1: &str = "€\u{81}‚ƒ„…†‡ˆ‰Š‹Œ\u{8d}Ž\u{8f}\u{90}‘’“”•–—˜™š›œ\u{9d}žŸ";
    match n {
        0 => '�',
        128..=159 => C1.chars().nth((n - 128) as usize).unwrap(),
        _ => char::from_u32(n).unwrap_or('�'),
    }
}

pub fn decode(mut s: &str, attr: bool) -> String {
    let mut out = String::with_capacity(s.len());
    while let Some((before, after)) = s.split_once('&') {
        out.push_str(before);
        s = after;
        if let Some(digits) = s.strip_prefix('#') {
            let (digits, radix) = digits
                .strip_prefix(['x', 'X'])
                .map_or((digits, 10), |v| (v, 16));
            let mut n = 0u32;
            let mut len = 0;
            for c in digits.chars() {
                let Some(d) = c.to_digit(radix) else { break };
                n = n.saturating_mul(radix).saturating_add(d);
                len += 1;
            }
            if len > 0 {
                out.push(numeric(n));
                s = &digits[len..];
                s = s.strip_prefix(';').unwrap_or(s);
                continue;
            }
        } else {
            let mut end = s
                .bytes()
                .take(32)
                .take_while(u8::is_ascii_alphanumeric)
                .count();
            if s[end..].starts_with(';') {
                end += 1;
            }
            if let Some((len, value)) = (1..=end)
                .rev()
                .find_map(|i| names().get(&s[..i]).map(|v| (i, v)))
            {
                let tail = &s[len..];
                let ambiguous = attr
                    && !s[..len].ends_with(';')
                    && tail.starts_with(|c: char| c == '=' || c.is_ascii_alphanumeric());
                if !ambiguous {
                    out.push_str(value);
                    s = tail;
                    continue;
                }
            }
        }
        out.push('&');
    }
    out.push_str(s);
    out
}
