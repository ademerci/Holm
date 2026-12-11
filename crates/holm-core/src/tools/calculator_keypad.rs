use std::f64::consts::{E, PI};

use super::calculator::Calculator;

/// The calculator as a keypad, the way a phone calculator works: keys in, one number out.
/// `2 + 3 × 4 =` is `14` (`×` before `+`), `=` again repeats the last step (`× 4`),
/// `50 + 10 %` adds 10 % of 50, and scientific keys work on the number shown.
#[derive(Debug, Clone)]
pub struct CalculatorKeypad {
    expr: String,
    repeat: Option<String>,
    given: bool,
    typing: bool,
    display: String,
    error: bool,
}

impl Default for CalculatorKeypad {
    fn default() -> Self {
        Self::new()
    }
}

impl CalculatorKeypad {
    const MAX_DIGITS: usize = 12;

    pub fn new() -> Self {
        Self {
            expr: String::new(),
            repeat: None,
            given: true,
            typing: false,
            display: "0".to_string(),
            error: false,
        }
    }

    pub fn display(&self) -> &str {
        &self.display
    }

    pub fn error(&self) -> bool {
        self.error
    }

    /// The operator key to light up: it was the last key, so the next number goes with it.
    pub fn active_operator(&self) -> Option<char> {
        if !self.given
            && let Some(last) = self.expr.chars().last()
            && is_operator(last)
        {
            Some(last)
        } else {
            None
        }
    }

    /// The clear key says `"AC"` (everything) unless a number is being typed, then `"C"` (just that number).
    pub fn clears_all(&self) -> bool {
        !self.typing
    }

    /// Presses one key: `"0"`–`"9"`, `"."`, `"+"`, `"-"`, `"*"`, `"/"`, `"^"`, `"="`, `"%"`,
    /// `"±"`, `"C"`, `"("`, `")"`, `"π"`, `"e"`, `"√"`, `"x²"`, `"x³"`, `"1/x"`, `"sin"`, `"cos"`,
    /// `"tan"`, `"ln"`, `"log"`, `"n!"`.
    pub fn press(&mut self, key: &str) {
        if key == "C" {
            self.clear();
            return;
        }
        if key.len() == 1 {
            let b = key.as_bytes()[0];
            if b.is_ascii_digit() || b == b'.' {
                self.type_char(b as char);
                return;
            }
        }
        if self.error {
            return;
        }
        match key {
            "+" | "-" | "*" | "/" | "^" => self.operator(key.as_bytes()[0] as char),
            "=" => self.equals(),
            "%" => self.percent(),
            "±" => self.negate(),
            "(" => self.open(),
            ")" => self.close(),
            "π" => self.take(Some(PI)),
            "e" => self.take(Some(E)),
            _ => {
                let sum = match key {
                    "√" => Some(format!("sqrt({})", self.display)),
                    "x²" => Some(format!("({})^2", self.display)),
                    "x³" => Some(format!("({})^3", self.display)),
                    "1/x" => Some(format!("1/({})", self.display)),
                    "sin" | "cos" | "tan" | "ln" | "log" => {
                        Some(format!("{key}({})", self.display))
                    }
                    "n!" => Some(format!("({})!", self.display)),
                    _ => None,
                };
                if let Some(s) = sum {
                    self.take(Calculator::evaluate(Some(&s)));
                }
            }
        }
    }

    fn type_char(&mut self, c: char) {
        if self.error {
            self.reset();
        }
        if !self.typing {
            self.display = if c == '.' {
                "0.".to_string()
            } else {
                c.to_string()
            };
            self.typing = true;
            self.given = true;
            return;
        }
        if c == '.' {
            if !self.display.contains('.') {
                self.display.push('.');
            }
            return;
        }
        let digit_count = self
            .display
            .chars()
            .filter(|&ch| ch != '-' && ch != '.')
            .count();
        if digit_count >= Self::MAX_DIGITS {
            return;
        }
        match self.display.as_str() {
            "0" => self.display = c.to_string(),
            "-0" => self.display = format!("-{c}"),
            _ => self.display.push(c),
        }
    }

    fn operator(&mut self, op: char) {
        if !self.given {
            if let Some(last) = self.expr.chars().last()
                && is_operator(last)
            {
                self.expr.pop();
                self.expr.push(op);
            }
            return;
        }
        self.expr.push_str(&self.display);
        self.expr.push(op);
        self.given = false;
        self.typing = false;
        if op == '^' {
            return;
        }
        let body = &self.expr[..self.expr.len() - 1];
        let start = body.rfind('(').map_or(0, |p| p + 1);
        let mut level = &body[start..];
        if matches!(op, '*' | '/')
            && let Some(pos) = last_plus_or_minus(level)
        {
            level = &level[pos + 1..];
        }
        self.show(Calculator::evaluate(Some(level)));
    }

    fn equals(&mut self) {
        let sum = if self.expr.is_empty() {
            let Some(ref repeat) = self.repeat else {
                self.typing = false;
                return;
            };
            format!("{}{}", self.display, repeat)
        } else {
            self.repeat = self
                .expr
                .chars()
                .last()
                .filter(|&c| is_operator(c))
                .map(|c| format!("{c}{}", self.display));
            let open_count = self.expr.bytes().filter(|&b| b == b'(').count();
            let mut s = String::with_capacity(self.expr.len() + self.display.len() + open_count);
            s.push_str(&self.expr);
            s.push_str(&self.display);
            for _ in 0..open_count {
                s.push(')');
            }
            s
        };
        self.expr.clear();
        self.take(Calculator::evaluate(Some(&sum)));
    }

    fn percent(&mut self) {
        let Some(value) = Calculator::evaluate(Some(&self.display)) else {
            return;
        };
        let mut share = value / 100.0;
        if self.expr.ends_with('+') || self.expr.ends_with('-') {
            let body = &self.expr[..self.expr.len() - 1];
            let start = body.rfind('(').map_or(0, |p| p + 1);
            if let Some(of) = Calculator::evaluate(Some(&body[start..])) {
                share *= of;
            }
        }
        self.take(Some(share));
    }

    fn negate(&mut self) {
        if !self.given {
            self.display = "-0".to_string();
            self.typing = true;
            self.given = true;
            return;
        }
        if let Some(stripped) = self.display.strip_prefix('-') {
            self.display = stripped.to_string();
        } else {
            self.display.insert(0, '-');
        }
    }

    fn open(&mut self) {
        if self.given && (self.typing || !self.expr.is_empty()) {
            self.expr.push_str(&self.display);
            self.expr.push('*');
        }
        self.expr.push('(');
        self.display = "0".to_string();
        self.given = false;
        self.typing = false;
    }

    fn close(&mut self) {
        let Some(open) = self.expr.rfind('(') else {
            return;
        };
        let inner = format!("{}{}", &self.expr[open + 1..], self.display);
        self.expr.truncate(open);
        self.take(Calculator::evaluate(Some(&inner)));
    }

    fn clear(&mut self) {
        if self.clears_all() {
            self.reset();
            return;
        }
        self.display = "0".to_string();
        self.typing = false;
        self.given = self.expr.is_empty();
    }

    fn reset(&mut self) {
        self.expr.clear();
        self.repeat = None;
        self.given = true;
        self.typing = false;
        self.error = false;
        self.display = "0".to_string();
    }

    fn take(&mut self, value: Option<f64>) {
        self.given = true;
        self.typing = false;
        self.show(value);
    }

    fn show(&mut self, value: Option<f64>) {
        let Some(number) = value else {
            self.reset();
            self.error = true;
            self.display = "Error".to_string();
            return;
        };
        self.display = Calculator::format(number);
    }
}

fn is_operator(c: char) -> bool {
    matches!(c, '+' | '-' | '*' | '/' | '^')
}

/// The last `+` or `-` between two numbers, not a sign (`"2*-3"`) or an exponent (`"1E-05"`).
fn last_plus_or_minus(s: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    for i in (1..bytes.len()).rev() {
        if matches!(bytes[i], b'+' | b'-') && (bytes[i - 1].is_ascii_digit() || bytes[i - 1] == b'.')
        {
            return Some(i);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(keys: &str) -> CalculatorKeypad {
        let mut keypad = CalculatorKeypad::new();
        for key in keys.split_whitespace() {
            keypad.press(key);
        }
        keypad
    }

    fn shows(keys: &str) -> String {
        press(keys).display().to_string()
    }

    #[test]
    fn works_like_a_phone_calculator() {
        let cases = [
            ("1 2 + 3 =", "15"),
            ("2 + 3 * 4 =", "14"),
            ("2 * 3 + 4 =", "10"),
            ("1 0 - 4 / 2 =", "8"),
            ("2 ^ 1 0 =", "1024"),
            ("2 + 3 ^ 2 =", "11"),
            ("3 + * 2 =", "6"),
            ("0 0 1 . 5", "1.5"),
            (". 5", "0.5"),
            ("1 . . 2", "1.2"),
            ("5 ± * 3 =", "-15"),
            ("5 * ± 3 =", "-15"),
            ("1 0 - ± 3 =", "13"),
        ];
        for (keys, expected) in cases {
            assert_eq!(shows(keys), expected, "keys={keys}");
        }
    }

    #[test]
    fn shows_what_can_be_worked_out_so_far() {
        let cases = [
            ("2 * 3 +", "6"),
            ("2 + 3 *", "3"),
            ("2 + 3 * 4 -", "14"),
            ("2 + 3 * 4 *", "12"),
        ];
        for (keys, expected) in cases {
            assert_eq!(shows(keys), expected, "keys={keys}");
        }
    }

    #[test]
    fn repeated_equals_repeats_the_last_step() {
        let cases = [
            ("2 + 3 = =", "8"),
            ("2 + 3 = = =", "11"),
            ("2 + 3 * 4 = =", "56"),
            ("5 - 2 = = =", "-1"),
            ("2 + =", "4"),
            ("2 + 3 = 1 0 =", "13"),
        ];
        for (keys, expected) in cases {
            assert_eq!(shows(keys), expected, "keys={keys}");
        }
    }

    #[test]
    fn brackets_and_percent_and_scientific_keys() {
        let cases = [
            ("2 * ( 3 + 4 ) =", "14"),
            ("( 1 + 2 ) * 3 =", "9"),
            ("2 ( 3 + 4 ) =", "14"),
            ("2 * ( 3 + 4 =", "14"),
            ("( ( 1 + 2 ) * ( 3 + 1 ) ) / 4 =", "3"),
            ("2 * ( 3 + 4 )", "7"),
            ("5 0 + 1 0 %", "5"),
            ("5 0 + 1 0 % =", "55"),
            ("8 0 - 2 5 % =", "60"),
            ("2 0 0 * 1 5 % =", "30"),
            ("1 5 %", "0.15"),
            ("1 6 √", "4"),
            ("3 x²", "9"),
            ("2 x³", "8"),
            ("3 ± x²", "9"),
            ("4 1/x", "0.25"),
            ("5 n!", "120"),
            ("0 n!", "1"),
            ("1 0 0 0 log", "3"),
            ("1 ln", "0"),
            ("0 cos", "1"),
            ("0 sin", "0"),
            ("0 tan", "0"),
            ("2 + 9 √ =", "5"),
            ("2 * π =", "6.28318530718"),
            ("e ln", "1"),
        ];
        for (keys, expected) in cases {
            assert_eq!(shows(keys), expected, "keys={keys}");
        }
    }

    #[test]
    fn errors_and_recovery_clear_active_operator_and_digit_limit() {
        for keys in [
            "9 / 0 =",
            "9 / 0 +",
            "4 ± √",
            "0 1/x",
            "0 ln",
            "3 ± n!",
            "2 . 5 n!",
            "1 7 1 n!",
            "1 0 ^ 4 0 0 =",
        ] {
            let kp = press(keys);
            assert!(kp.error(), "keys={keys}");
            assert_eq!(kp.display(), "Error", "keys={keys}");
        }

        let mut kp = press("9 / 0 = + √ =");
        assert!(kp.error());
        kp.press("5");
        assert!(!kp.error());
        assert_eq!(kp.display(), "5");
        kp.press("+");
        kp.press("1");
        kp.press("=");
        assert_eq!(kp.display(), "6");

        let mut ck = press("5 + 3");
        assert!(!ck.clears_all());
        ck.press("C");
        assert_eq!(ck.display(), "0");
        assert_eq!(ck.active_operator(), Some('+'));
        ck.press("4");
        ck.press("=");
        assert_eq!(ck.display(), "9");
        assert!(ck.clears_all());
        ck.press("C");
        ck.press("=");
        assert_eq!(ck.display(), "0");

        let mut op = press("3 *");
        assert_eq!(op.active_operator(), Some('*'));
        op.press("-");
        assert_eq!(op.active_operator(), Some('-'));
        op.press("2");
        assert_eq!(op.active_operator(), None);

        assert_eq!(shows("1 2 3 4 5 6 7 8 9 0 1 2 3 4"), "123456789012");
    }
}
