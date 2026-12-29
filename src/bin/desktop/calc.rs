//! Local arithmetic and dimensional conversions. Never evaluates source code.
struct Parser<'a>(&'a [u8]);
impl Parser<'_> {
    fn take(&mut self, c: u8) -> bool {
        self.0 = self.0.trim_ascii_start();
        if self.0.first() == Some(&c) {
            self.0 = &self.0[1..];
            true
        } else {
            false
        }
    }
    fn expression(&mut self, min: u8, depth: u8) -> Option<f64> {
        if depth > 48 {
            return None;
        }
        let mut n = if self.take(b'(') {
            let v = self.expression(0, depth + 1)?;
            if !self.take(b')') {
                return None;
            }
            v
        } else if self.take(b'-') {
            -self.expression(3, depth + 1)?
        } else if self.take(b'+') {
            self.expression(3, depth + 1)?
        } else {
            let end = self
                .0
                .iter()
                .take_while(|c| c.is_ascii_digit() || **c == b'.')
                .count();
            let value = std::str::from_utf8(&self.0[..end])
                .ok()?
                .parse::<f64>()
                .ok()?;
            self.0 = &self.0[end..];
            value
        };
        loop {
            if self.take(b'%') {
                n /= 100.;
                continue;
            }
            let Some(&op) = self.0.first() else {
                break;
            };
            let p = match op {
                b'+' | b'-' => 1,
                b'*' | b'/' => 2,
                b'^' => 3,
                _ => break,
            };
            if p < min {
                break;
            }
            self.0 = &self.0[1..];
            let right = self.expression(p + u8::from(op != b'^'), depth + 1)?;
            n = match op {
                b'+' => n + right,
                b'-' => n - right,
                b'*' => n * right,
                b'/' => n / right,
                _ => n.powf(right),
            };
        }
        n.is_finite().then_some(n)
    }
}
fn unit(name: &str) -> Option<(u8, f64, f64)> {
    let (dim, factor) = match name {
        "mm" => (1, 0.001),
        "cm" => (1, 0.01),
        "m" | "meter" | "meters" => (1, 1.),
        "km" => (1, 1000.),
        "in" | "inch" | "inches" => (1, 0.0254),
        "ft" | "feet" => (1, 0.3048),
        "yd" => (1, 0.9144),
        "mi" | "miles" => (1, 1609.344),
        "g" => (2, 0.001),
        "kg" => (2, 1.),
        "lb" | "lbs" => (2, 0.45359237),
        "oz" => (2, 0.028349523125),
        "ms" => (3, 0.001),
        "s" | "sec" => (3, 1.),
        "min" | "minutes" => (3, 60.),
        "h" | "hr" | "hours" => (3, 3600.),
        "d" | "days" => (3, 86400.),
        "b" | "bytes" => (4, 1.),
        "kb" => (4, 1e3),
        "mb" => (4, 1e6),
        "gb" => (4, 1e9),
        "tb" => (4, 1e12),
        "kib" => (4, 1024.),
        "mib" => (4, 1048576.),
        "gib" => (4, 1073741824.),
        "tib" => (4, 1099511627776.),
        "c" | "°c" => (5, 1.),
        "f" | "°f" => return Some((5, 5. / 9., -32.)),
        "k" => return Some((5, 1., -273.15)),
        "ml" => (6, 0.001),
        "l" => (6, 1.),
        "gal" => (6, 3.785411784),
        "mph" => (7, 1.609344),
        "kph" | "km/h" => (7, 1.),
        "m/s" => (7, 3.6),
        _ => return None,
    };
    Some((dim, factor, 0.))
}
fn number(n: f64) -> Option<String> {
    if !n.is_finite() {
        return None;
    }
    if n == 0. {
        return Some("0".into());
    }
    if !(1e-9..1e14).contains(&n.abs()) {
        return Some(format!("{n:e}"));
    }
    Some(
        format!("{n:.10}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string(),
    )
}
pub fn evaluate(input: &str) -> Option<String> {
    let input = input.trim();
    let explicit = input.starts_with('=');
    let text = input
        .strip_prefix('=')
        .unwrap_or(input)
        .trim()
        .to_lowercase();
    if let Some((left, right)) = text.split_once(" to ").or_else(|| text.split_once(" in ")) {
        let pos = left.find(|c: char| c.is_alphabetic() || c == '°')?;
        let n = left[..pos].trim().parse::<f64>().ok()?;
        let (a, f, off) = unit(left[pos..].trim())?;
        let (b, g, sub) = unit(right.trim())?;
        if a != b {
            return None;
        }
        let unit = match right.trim() {
            "mib" => "MiB",
            "gib" => "GiB",
            "kib" => "KiB",
            "tib" => "TiB",
            "b" => "B",
            "kb" => "KB",
            "mb" => "MB",
            "gb" => "GB",
            "tb" => "TB",
            "c" | "°c" => "°C",
            "f" | "°f" => "°F",
            "k" => "K",
            s => s,
        };
        return Some(format!("{} {unit}", number((n + off) * f / g - sub)?));
    }
    if !explicit && !text.chars().skip(1).any(|c| "+-*/^%".contains(c)) {
        return None;
    }
    let mut parser = Parser(text.as_bytes());
    let n = parser.expression(0, 0)?;
    if !parser.0.is_empty() {
        return None;
    }
    number(n)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn arithmetic_and_units() {
        for (q, expected) in [
            ("=(2+3)*5", "25"),
            ("100*25%", "25"),
            ("2^3^2", "512"),
            ("-3^2", "-9"),
            ("10km to mi", "6.2137119224 mi"),
            ("32 f to c", "0 °C"),
            ("1 GiB in MiB", "1024 MiB"),
            ("5 ft to cm", "152.4 cm"),
        ] {
            assert_eq!(evaluate(q).as_deref(), Some(expected), "{q}");
        }
        for invalid in [
            "=1/0",
            "=1+",
            "=2^99999",
            "10 kg to m",
            "2026",
            "=a()",
            "my-app",
        ] {
            assert!(evaluate(invalid).is_none(), "{invalid}");
        }
        assert!(evaluate(&"(".repeat(1000)).is_none());
    }
}
