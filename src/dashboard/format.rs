//! Text formatting, matching what the dashboard has always displayed.

pub fn number(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn latency(ms: f64) -> String {
    if ms <= 0.0 {
        "-".into()
    } else if ms < 1.0 {
        format!("{}\u{b5}s", (ms * 1000.0).round())
    } else if ms < 1000.0 {
        format!("{ms:.1}ms")
    } else {
        format!("{:.2}s", ms / 1000.0)
    }
}

pub fn uptime(secs: u64) -> String {
    let (d, h, m) = (secs / 86400, secs % 86400 / 3600, secs % 3600 / 60);
    if d > 0 {
        format!("{d}d {h}h {m}m")
    } else if h > 0 {
        format!("{h}h {m}m")
    } else {
        format!("{m}m")
    }
}

pub fn truncate(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((end, _)) => format!("{}\u{2026}", &s[..end]),
        None => s.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_like_the_previous_dashboard() {
        assert_eq!(number(0), "0");
        assert_eq!(number(1234567), "1,234,567");
        assert_eq!(latency(0.0), "-");
        assert_eq!(latency(0.25), "250\u{b5}s");
        assert_eq!(latency(12.34), "12.3ms");
        assert_eq!(latency(1500.0), "1.50s");
        assert_eq!(uptime(59), "0m");
        assert_eq!(uptime(3660), "1h 1m");
        assert_eq!(uptime(90061), "1d 1h 1m");
        assert_eq!(truncate("abcdef", 3), "abc\u{2026}");
        assert_eq!(truncate("abc", 3), "abc");
    }
}
