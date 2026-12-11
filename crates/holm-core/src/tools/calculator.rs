use std::f64::consts::{E, PI};

/// A small calculator for the open notch: `+ - * / ^ %`, brackets, decimal point or comma,
/// and `sqrt`/`wurzel`, `sin`, `cos`, `tan`, `ln`, `log`, `abs` with `pi`/`π` and `e`.
/// Uses a recursive-descent parser so nothing typed is ever executed as code.
pub struct Calculator;

impl Calculator {
    pub const MAX_INPUT_LEN: usize = 300;

    /// Returns the result, or `None` when the input isn't a complete calculation
    /// (or divides by zero / overflows to non-finite).
    pub fn evaluate(input: Option<&str>) -> Option<f64> {
        let input = input?;
        if input.trim().is_empty() || input.encode_utf16().count() > Self::MAX_INPUT_LEN {
            return None;
        }
        let normalized = Self::normalize(input);
        let mut parser = Parser::new(&normalized);
        let value = parser.expression().ok()?;
        if !parser.at_end() || !value.is_finite() {
            return None;
        }
        Some(value)
    }

    /// Replaces user-typed symbols (`×`, `·`, `÷`, `−`, `–`, `:`, `,`, `'`) and trims trailing `=`.
    fn normalize(input: &str) -> String {
        let mut out = String::with_capacity(input.len());
        for c in input.chars() {
            match c {
                '×' | '·' => out.push('*'),
                '÷' | ':' => out.push('/'),
                '−' | '–' => out.push('-'),
                ',' => out.push('.'),
                '\'' => out.push(' '),
                _ => out.push(c),
            }
        }
        out.trim().trim_end_matches('=').trim().to_string()
    }

    /// Formats a value matching `.NET` `ToString("G12", CultureInfo.InvariantCulture)` with
    /// `|value| < 1e-12` normalized to `"0"`.
    pub fn format(mut value: f64) -> String {
        if !value.is_finite() {
            return value.to_string();
        }
        if value.abs() < 1e-12 {
            value = 0.0;
        }
        if value == 0.0 {
            return "0".to_string();
        }

        let negative = value.is_sign_negative();
        let abs_val = value.abs();

        // Format with 12 significant digits (1 integer + 11 fractional) in scientific notation.
        let sci = format!("{abs_val:.11e}");
        let (mantissa, exp_str) = sci.split_once('e').expect("scientific format contains 'e'");
        let exp: i32 = exp_str.parse().expect("valid exponent");

        let mut sig = String::with_capacity(12);
        for b in mantissa.bytes() {
            if b != b'.' {
                sig.push(b as char);
            }
        }
        while sig.len() > 1 && sig.ends_with('0') {
            sig.pop();
        }

        let mut out = String::new();
        if negative {
            out.push('-');
        }

        if (-4..12).contains(&exp) {
            if exp >= 0 {
                let int_digits = (exp + 1) as usize;
                if sig.len() <= int_digits {
                    out.push_str(&sig);
                    for _ in 0..(int_digits - sig.len()) {
                        out.push('0');
                    }
                } else {
                    out.push_str(&sig[..int_digits]);
                    out.push('.');
                    out.push_str(&sig[int_digits..]);
                }
            } else {
                out.push_str("0.");
                for _ in 0..((-exp - 1) as usize) {
                    out.push('0');
                }
                out.push_str(&sig);
            }
        } else {
            let mut chars = sig.chars();
            if let Some(first) = chars.next() {
                out.push(first);
                let rest = chars.as_str();
                if !rest.is_empty() {
                    out.push('.');
                    out.push_str(rest);
                }
            }
            out.push('E');
            if exp >= 0 {
                out.push('+');
                out.push_str(&format!("{exp:02}"));
            } else {
                out.push('-');
                out.push_str(&format!("{:02}", -exp));
            }
        }

        out
    }
}

struct Parser {
    chars: Vec<char>,
    i: usize,
    percent: bool,
    term_percent: bool,
}

impl Parser {
    fn new(s: &str) -> Self {
        Self {
            chars: s.chars().collect(),
            i: 0,
            percent: false,
            term_percent: false,
        }
    }

    fn at_end(&mut self) -> bool {
        self.skip();
        self.i >= self.chars.len()
    }

    fn skip(&mut self) {
        while self.i < self.chars.len() && self.chars[self.i].is_whitespace() {
            self.i += 1;
        }
    }

    fn take(&mut self, c: char) -> bool {
        self.skip();
        if self.i < self.chars.len() && self.chars[self.i] == c {
            self.i += 1;
            true
        } else {
            false
        }
    }

    // expression := term (('+' | '-') term)*
    fn expression(&mut self) -> Result<f64, ()> {
        let mut value = self.term()?;
        loop {
            if self.take('+') {
                let t = self.term()?;
                value += if self.term_percent { value * t } else { t };
            } else if self.take('-') {
                let t = self.term()?;
                value -= if self.term_percent { value * t } else { t };
            } else {
                return Ok(value);
            }
        }
    }

    // term := unary (('*' | '/' | implicit) unary)*
    fn term(&mut self) -> Result<f64, ()> {
        self.percent = false;
        let mut value = self.unary()?;
        self.term_percent = self.percent;
        loop {
            if self.take('*') {
                self.term_percent = false;
                value *= self.unary()?;
            } else if self.take('/') {
                self.term_percent = false;
                let by = self.unary()?;
                if by == 0.0 {
                    return Err(());
                }
                value /= by;
            } else if self.starts_factor() {
                self.term_percent = false;
                value *= self.unary()?;
            } else {
                return Ok(value);
            }
        }
    }

    fn starts_factor(&mut self) -> bool {
        self.skip();
        self.i < self.chars.len()
            && (self.chars[self.i] == '(' || self.chars[self.i].is_alphabetic())
    }

    // unary := ('-' | '+') unary | power
    fn unary(&mut self) -> Result<f64, ()> {
        if self.take('-') {
            return Ok(-self.unary()?);
        }
        if self.take('+') {
            return self.unary();
        }
        self.power()
    }

    // power := postfix ('^' unary)?
    fn power(&mut self) -> Result<f64, ()> {
        let mut value = self.postfix()?;
        if !self.take('^') {
            return Ok(value);
        }
        let rhs = self.unary()?;
        value = value.powf(rhs);
        self.percent = false;
        Ok(value)
    }

    // postfix := primary '!'* '%'*
    fn postfix(&mut self) -> Result<f64, ()> {
        let mut value = self.primary()?;
        while self.take('!') {
            value = factorial(value)?;
        }
        self.percent = false;
        while self.take('%') {
            value /= 100.0;
            self.percent = true;
        }
        Ok(value)
    }

    fn primary(&mut self) -> Result<f64, ()> {
        self.skip();
        if self.take('(') {
            let inner = self.expression()?;
            if !self.take(')') {
                return Err(());
            }
            return Ok(inner);
        }
        if self.i < self.chars.len()
            && (self.chars[self.i].is_ascii_digit() || self.chars[self.i] == '.')
        {
            return self.number();
        }
        if self.i < self.chars.len() && self.chars[self.i].is_alphabetic() {
            return self.name();
        }
        Err(())
    }

    fn number(&mut self) -> Result<f64, ()> {
        let start = self.i;
        while self.i < self.chars.len()
            && (self.chars[self.i].is_ascii_digit()
                || self.chars[self.i] == '.'
                || (self.chars[self.i] == ' '
                    && self.i > start
                    && self.i + 1 < self.chars.len()
                    && self.chars[self.i - 1].is_ascii_digit()
                    && self.chars[self.i + 1].is_ascii_digit()))
        {
            self.i += 1;
        }

        if self.i < self.chars.len()
            && matches!(self.chars[self.i], 'e' | 'E')
            && self.i + 1 < self.chars.len()
            && (self.chars[self.i + 1].is_ascii_digit()
                || matches!(self.chars[self.i + 1], '-' | '+'))
        {
            self.i += 2;
            while self.i < self.chars.len() && self.chars[self.i].is_ascii_digit() {
                self.i += 1;
            }
        }

        let text: String = self.chars[start..self.i]
            .iter()
            .copied()
            .filter(|&c| c != ' ')
            .collect();
        text.parse::<f64>().map_err(|_| ())
    }

    fn name(&mut self) -> Result<f64, ()> {
        let start = self.i;
        while self.i < self.chars.len() && self.chars[self.i].is_alphabetic() {
            self.i += 1;
        }
        let name: String = self.chars[start..self.i].iter().collect::<String>().to_lowercase();
        match name.as_str() {
            "pi" | "π" => return Ok(PI),
            "e" => return Ok(E),
            _ => {}
        }

        let func: fn(f64) -> f64 = match name.as_str() {
            "sqrt" | "wurzel" => f64::sqrt,
            "sin" => f64::sin,
            "cos" => f64::cos,
            "tan" => f64::tan,
            "ln" => f64::ln,
            "log" => f64::log10,
            "abs" => f64::abs,
            _ => return Err(()),
        };
        let arg = self.unary()?;
        Ok(func(arg))
    }
}

/// Computes `n!` for whole numbers 0..=170 (`171!` overflows `f64`).
fn factorial(n: f64) -> Result<f64, ()> {
    if !n.is_finite() || n < 0.0 || n > 170.0 || n != n.floor() {
        return Err(());
    }
    let mut value = 1.0_f64;
    let limit = n as u32;
    for i in 2..=limit {
        value *= i as f64;
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::AppSettings;

    fn assert_close(actual: f64, expected: f64, decimals: i32) {
        let tol = 0.5 * 10f64.powi(-decimals);
        assert!(
            (actual - expected).abs() <= tol,
            "expected {expected} (±{tol}), got {actual}"
        );
    }

    #[test]
    fn calculates() {
        let cases = [
            ("1+2", 3.0),
            ("2+3*4", 14.0),
            ("(2+3)*4", 20.0),
            ("10/4", 2.5),
            ("2^10", 1024.0),
            ("2^3^2", 512.0),
            ("-2^2", -4.0),
            ("(-2)^2", 4.0),
            ("--3", 3.0),
            ("200*15%", 30.0),
            ("50 + 15%", 57.5),
            ("80 - 25%", 60.0),
            ("12,5 × 4 + 15%", 57.5),
            ("50 + 2*15%", 50.3),
            ("50 + (15%)", 50.15),
            ("15%", 0.15),
            ("50 + 10%^2", 50.01),
            ("1,5 × 2", 3.0),
            ("9 ÷ 3", 3.0),
            ("7 − 2", 5.0),
            ("2(3+4)", 14.0),
            ("sqrt(16)+1", 5.0),
            ("sqrt 2 ^ 2", 2.0),
            ("abs(-3)", 3.0),
            ("log(1000)", 3.0),
            ("1 000 000 / 4", 250000.0),
            ("1e3+1", 1001.0),
            ("3 * 4 =", 12.0),
            (".5+.25", 0.75),
            ("5!", 120.0),
            ("0!", 1.0),
            ("3!+1", 7.0),
            ("-3!", -6.0),
            ("3!!", 720.0),
        ];
        for (input, expected) in cases {
            let result = Calculator::evaluate(Some(input));
            assert!(result.is_some(), "expected Some for {input:?}");
            assert_close(result.unwrap(), expected, 9);
        }
    }

    #[test]
    fn knows_pi_and_e() {
        assert_close(Calculator::evaluate(Some("2pi")).unwrap(), PI * 2.0, 12);
        assert_close(Calculator::evaluate(Some("ln(e)")).unwrap(), 1.0, 12);
        assert_close(Calculator::evaluate(Some("sin(pi)")).unwrap(), 0.0, 12);
    }

    #[test]
    fn refuses_what_isnt_a_complete_calculation() {
        let cases = [
            "",
            "   ",
            "1+",
            "(1+2",
            "1/0",
            "2*/3",
            "hello",
            "Process.Start(\"calc\")",
            "sqrt(-1)",
            "10^400",
            "(-1)!",
            "2.5!",
            "171!",
            "1e300!",
        ];
        for input in cases {
            assert_eq!(Calculator::evaluate(Some(input)), None, "input={input:?}");
        }
        assert_eq!(Calculator::evaluate(None), None);
    }

    #[test]
    fn formats_without_noise() {
        let cases = [
            (42.0, "42"),
            (2.5, "2.5"),
            (1.0 / 3.0, "0.333333333333"),
            (0.1 + 0.2, "0.3"),
            (-0.0, "0"),
            (1e-17, "0"),
            (123456789012345.0, "1.23456789012E+14"),
        ];
        for (value, expected) in cases {
            assert_eq!(Calculator::format(value), expected);
        }
    }

    #[test]
    fn settings_from_before_the_calculator_still_load() {
        let old: AppSettings =
            serde_json::from_str(r#"{"Animations":false,"Notes":false}"#).unwrap();
        assert!(!old.notes);
        assert!(old.calculator);
    }

    #[test]
    fn edge_cases_and_german_aliases_and_limits() {
        assert_close(Calculator::evaluate(Some("wurzel(16)")).unwrap(), 4.0, 12);
        assert_close(Calculator::evaluate(Some("50 + -15%")).unwrap(), 42.5, 12);
        assert_close(
            Calculator::evaluate(Some("50 + 15% + 10%")).unwrap(),
            63.25,
            12,
        );
        assert_close(Calculator::evaluate(Some("100%%")).unwrap(), 0.01, 12);
        assert_close(Calculator::evaluate(Some("2e")).unwrap(), 2.0 * E, 12);
        assert_close(Calculator::evaluate(Some("2π")).unwrap(), 2.0 * PI, 12);
        assert_eq!(Calculator::evaluate(Some("2e+")), None);

        let too_long = "1+".repeat(150) + "1";
        assert!(too_long.len() > Calculator::MAX_INPUT_LEN);
        assert_eq!(Calculator::evaluate(Some(&too_long)), None);

        let exact_max = "1".repeat(Calculator::MAX_INPUT_LEN);
        assert!(Calculator::evaluate(Some(&exact_max)).is_some());

        assert_eq!(Calculator::format(1e-12), "1E-12");
        assert_eq!(Calculator::format(9e-13), "0");
        assert_eq!(Calculator::format(1e-5), "1E-05");
        assert_eq!(Calculator::format(1e-4), "0.0001");
        assert_eq!(Calculator::format(999_999_999_999.0), "999999999999");
        assert_eq!(Calculator::format(1_000_000_000_000.0), "1E+12");
    }
}
