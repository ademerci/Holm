//! The calculator (`tools.md` E1 to E3, TLA-013 to TLA-015): the typed evaluator, the shown value and the keypad.

mod keypad;

pub use keypad::{Func, Keypad, KeypadKey, Op};

use crate::common::units;

/// Longest typed field, in UTF-16 code units, counted as typed.
pub const MAX_INPUT: usize = 300;

/// Step 1 of TLA-013.
fn clean(text: &str) -> String {
    let mut s = String::with_capacity(text.len());
    for c in text.chars() {
        s.push(match c {
            '×' | '·' => '*',
            '÷' | ':' => '/',
            '−' | '–' => '-',
            ',' => '.',
            '\'' => ' ',
            c => c,
        });
    }
    s.trim().trim_end_matches('=').trim().to_owned()
}

/// Evaluates a typed sum; `None` is "…" (TLA-013). Typed text is only ever calculated.
pub fn calc(text: &str) -> Option<f64> {
    if units(text) > MAX_INPUT {
        return None;
    }
    let cleaned = clean(text);
    if cleaned.is_empty() {
        return None;
    }
    let mut p = Parser {
        s: cleaned.chars().collect(),
        i: 0,
    };
    let v = p.expression()?;
    p.ws();
    (p.i == p.s.len() && v.is_finite()).then_some(v)
}

/// Fails on a value that is not finite, so no sum goes on with one.
fn fin(v: f64) -> Option<f64> {
    v.is_finite().then_some(v)
}

pub(crate) fn factorial(n: f64) -> Option<f64> {
    if n < 0.0 || n.fract() != 0.0 || n > 170.0 {
        return None;
    }
    Some((2..=n as u32).fold(1.0, |a, k| a * f64::from(k)))
}

struct Parser {
    s: Vec<char>,
    i: usize,
}

/// A term's value, and whether the whole term is only a percentage (the percent rule).
struct Term(f64, bool);

impl Parser {
    fn ws(&mut self) {
        while self.s.get(self.i).is_some_and(|c| c.is_whitespace()) {
            self.i += 1;
        }
    }

    fn peek(&mut self) -> Option<char> {
        self.ws();
        self.s.get(self.i).copied()
    }

    fn expression(&mut self) -> Option<f64> {
        let mut acc = self.term()?.0;
        while let Some(c @ ('+' | '-')) = self.peek() {
            self.i += 1;
            let Term(v, share) = self.term()?;
            let v = if share { acc * v } else { v };
            acc = fin(if c == '+' { acc + v } else { acc - v })?;
        }
        Some(acc)
    }

    fn term(&mut self) -> Option<Term> {
        let Term(mut acc, mut share) = self.unary()?;
        loop {
            match self.peek() {
                Some(c @ ('*' | '/')) => {
                    self.i += 1;
                    let v = self.unary()?.0;
                    acc = if c == '*' {
                        fin(acc * v)?
                    } else if v == 0.0 {
                        return None;
                    } else {
                        fin(acc / v)?
                    };
                }
                Some(c) if c == '(' || c.is_alphabetic() => acc = fin(acc * self.unary()?.0)?,
                _ => return Some(Term(acc, share)),
            }
            share = false;
        }
    }

    fn unary(&mut self) -> Option<Term> {
        match self.peek() {
            Some('-') => {
                self.i += 1;
                let Term(v, s) = self.unary()?;
                Some(Term(-v, s))
            }
            Some('+') => {
                self.i += 1;
                self.unary()
            }
            _ => self.power(),
        }
    }

    fn power(&mut self) -> Option<Term> {
        let Term(base, share) = self.postfix()?;
        if self.peek() == Some('^') {
            self.i += 1;
            let e = self.unary()?.0;
            return Some(Term(fin(base.powf(e))?, false));
        }
        Some(Term(base, share))
    }

    fn postfix(&mut self) -> Option<Term> {
        let mut v = self.primary()?;
        while self.peek() == Some('!') {
            self.i += 1;
            v = factorial(v)?;
        }
        let mut share = false;
        while self.peek() == Some('%') {
            self.i += 1;
            v /= 100.0;
            share = true;
        }
        Some(Term(v, share))
    }

    fn bracket(&mut self) -> Option<f64> {
        self.i += 1; // '('
        let v = self.expression()?;
        if self.peek() != Some(')') {
            return None;
        }
        self.i += 1;
        Some(v)
    }

    fn primary(&mut self) -> Option<f64> {
        match self.peek()? {
            '(' => self.bracket(),
            c if c.is_ascii_digit() || c == '.' => self.number(),
            c if c.is_alphabetic() => {
                let start = self.i;
                while self.s.get(self.i).is_some_and(|c| c.is_alphabetic()) {
                    self.i += 1;
                }
                let name: String = self.s[start..self.i]
                    .iter()
                    .collect::<String>()
                    .to_lowercase();
                let f: fn(f64) -> f64 = match name.as_str() {
                    "pi" | "π" => return Some(std::f64::consts::PI),
                    "e" => return Some(std::f64::consts::E),
                    "sqrt" | "wurzel" => f64::sqrt,
                    "sin" => f64::sin,
                    "cos" => f64::cos,
                    "tan" => f64::tan,
                    "ln" => f64::ln,
                    "log" => f64::log10,
                    "abs" => f64::abs,
                    _ => return None,
                };
                let arg = if self.peek() == Some('(') {
                    self.bracket()?
                } else {
                    self.unary()?.0
                };
                fin(f(arg))
            }
            _ => None,
        }
    }

    fn number(&mut self) -> Option<f64> {
        let digit = |p: &Self, i: usize| p.s.get(i).is_some_and(|c| c.is_ascii_digit());
        let mut text = String::new();
        while let Some(&c) = self.s.get(self.i) {
            if c.is_ascii_digit() || c == '.' {
                text.push(c);
            } else if !(c == ' '
                && self.i > 0
                && digit(self, self.i - 1)
                && digit(self, self.i + 1))
            {
                break;
            }
            self.i += 1;
        }
        if matches!(self.s.get(self.i), Some('e' | 'E'))
            && self
                .s
                .get(self.i + 1)
                .is_some_and(|c| c.is_ascii_digit() || *c == '+' || *c == '-')
        {
            text.push('e');
            text.push(self.s[self.i + 1]);
            self.i += 2;
            while digit(self, self.i) {
                text.push(self.s[self.i]);
                self.i += 1;
            }
        }
        // Rust's reader also takes "inf" and "nan", which cannot reach here: only digits, '.', 'e' and a sign.
        text.parse::<f64>().ok().and_then(fin)
    }
}

/// The shown value of TLA-013 step 3, with `-` and `.`.
pub fn show(v: f64) -> String {
    if v.abs() < 1e-12 {
        return "0".into();
    }
    // Rust rounds the exact binary value, ties to even.
    let sci = format!("{v:.11e}");
    let (mant, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let x: i32 = exp.parse().unwrap_or(0);
    let neg = mant.starts_with('-');
    let digits: String = mant.chars().filter(char::is_ascii_digit).collect();
    let digits = digits.trim_end_matches('0');
    let digits = if digits.is_empty() { "0" } else { digits };
    let sign = if neg { "-" } else { "" };
    if -5 < x && x < 12 {
        let n = digits.len() as i32;
        let body = if x < 0 {
            format!("0.{}{digits}", "0".repeat((-x - 1) as usize))
        } else if x + 1 >= n {
            format!("{digits}{}", "0".repeat((x + 1 - n) as usize))
        } else {
            let (a, b) = digits.split_at(x as usize + 1);
            format!("{a}.{b}")
        };
        format!("{sign}{body}")
    } else {
        let (a, b) = digits.split_at(1);
        let m = if b.is_empty() {
            a.to_owned()
        } else {
            format!("{a}.{b}")
        };
        format!("{sign}{m}E{}{:02}", if x < 0 { '-' } else { '+' }, x.abs())
    }
}

#[cfg(test)]
mod tests;
