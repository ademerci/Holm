//! The keypad machine of TLA-014 and the scientific keys of TLA-015 (`tools.md` E2, E3).

use super::{factorial, show};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Func {
    Square,
    Cube,
    Reciprocal,
    Sqrt,
    Factorial,
    Sin,
    Cos,
    Tan,
    Ln,
    Log,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeypadKey {
    Digit(u8),
    Dot,
    Op(Op),
    Equals,
    Percent,
    Sign,
    Clear,
    Open,
    Close,
    Pi,
    E,
    Func(Func),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Token {
    Value(f64),
    Op(Op),
    Open,
}

/// Longest typed number, in digits.
const MAX_DIGITS: usize = 12;

#[derive(Clone, Debug, PartialEq)]
pub struct Keypad {
    pub shown: f64,
    pub typed: Option<String>,
    /// The shown number counts as entered (TLA-014).
    pub counts: bool,
    /// `(` after the shown number means `× (` (E3).
    pub joins_bracket: bool,
    pub waiting: Vec<Token>,
    pub last: Option<(Op, f64)>,
    pub error: bool,
    pub lit: Option<Op>,
}

impl Default for Keypad {
    fn default() -> Self {
        Keypad {
            shown: 0.0,
            typed: None,
            counts: true,
            joins_bracket: false,
            waiting: Vec::new(),
            last: None,
            error: false,
            lit: None,
        }
    }
}

fn apply(a: f64, op: Op, b: f64) -> f64 {
    match op {
        Op::Add => a + b,
        Op::Sub => a - b,
        Op::Mul => a * b,
        Op::Div => a / b,
        Op::Pow => a.powf(b),
    }
}

/// Works out a token list; open brackets close at the end. Ranks of TLA-013.
fn eval(t: &[Token]) -> f64 {
    fn expr(t: &[Token], i: &mut usize) -> f64 {
        let mut acc = term(t, i);
        while let Some(Token::Op(op @ (Op::Add | Op::Sub))) = t.get(*i) {
            *i += 1;
            acc = apply(acc, *op, term(t, i));
        }
        acc
    }
    fn term(t: &[Token], i: &mut usize) -> f64 {
        let mut acc = pow(t, i);
        while let Some(Token::Op(op @ (Op::Mul | Op::Div))) = t.get(*i) {
            *i += 1;
            acc = apply(acc, *op, pow(t, i));
        }
        acc
    }
    fn pow(t: &[Token], i: &mut usize) -> f64 {
        let base = atom(t, i);
        if let Some(Token::Op(Op::Pow)) = t.get(*i) {
            *i += 1;
            return base.powf(pow(t, i));
        }
        base
    }
    fn atom(t: &[Token], i: &mut usize) -> f64 {
        match t.get(*i) {
            Some(Token::Value(v)) => {
                *i += 1;
                *v
            }
            Some(Token::Open) => {
                *i += 1;
                expr(t, i)
            }
            _ => f64::NAN,
        }
    }
    let mut i = 0;
    expr(t, &mut i)
}

impl Keypad {
    /// The number as shown, with the typographic minus, or "Error".
    pub fn display(&self) -> String {
        if self.error {
            return "Error".into();
        }
        self.plain().replace('-', "−")
    }

    /// What a click on the number copies, with `-`; nothing after an error.
    pub fn copy_text(&self) -> Option<String> {
        (!self.error).then(|| self.plain())
    }

    fn plain(&self) -> String {
        self.typed.clone().unwrap_or_else(|| show(self.shown))
    }

    /// The clear key reads "C" while a number is typed, else "AC".
    pub fn clear_is_c(&self) -> bool {
        self.typed.is_some()
    }

    fn open_at(&self) -> usize {
        self.waiting
            .iter()
            .rposition(|t| *t == Token::Open)
            .map_or(0, |p| p + 1)
    }

    fn fail(&mut self) {
        *self = Keypad {
            error: true,
            counts: false,
            ..Keypad::default()
        };
    }

    /// Sets a worked-out value that counts as entered; "Error" if it is not finite.
    fn result(&mut self, v: f64, joins: bool) {
        if !v.is_finite() {
            return self.fail();
        }
        self.shown = v;
        self.typed = None;
        self.counts = true;
        self.joins_bracket = joins;
        self.lit = None;
    }

    fn fresh(&self) -> bool {
        self.waiting.is_empty() && self.typed.is_none() && self.shown == 0.0 && !self.joins_bracket
    }

    pub fn key(&mut self, k: KeypadKey) {
        if self.error && !matches!(k, KeypadKey::Digit(_) | KeypadKey::Dot | KeypadKey::Clear) {
            return;
        }
        match k {
            KeypadKey::Digit(d) => self.type_char(char::from(b'0' + d.min(9))),
            KeypadKey::Dot => self.type_char('.'),
            KeypadKey::Sign => self.sign(),
            KeypadKey::Op(op) => self.op(op),
            KeypadKey::Equals => self.equals(),
            KeypadKey::Percent => self.percent(),
            KeypadKey::Clear => self.clear(),
            KeypadKey::Open => self.open(),
            KeypadKey::Close => self.close(),
            KeypadKey::Pi => self.result(std::f64::consts::PI, !self.waiting.is_empty()),
            KeypadKey::E => self.result(std::f64::consts::E, !self.waiting.is_empty()),
            KeypadKey::Func(f) => self.func(f),
        }
    }

    fn type_char(&mut self, c: char) {
        if self.error {
            *self = Keypad::default();
        }
        let mut t = match self.typed.take() {
            Some(t) => t,
            None if c == '.' => {
                self.typed = Some("0.".into());
                return self.typed_done();
            }
            None => String::new(),
        };
        if c == '.' {
            if !t.contains('.') {
                t.push('.');
            }
        } else if t.chars().filter(char::is_ascii_digit).count() < MAX_DIGITS {
            if t == "0" || t == "-0" {
                t.pop();
            }
            t.push(c);
        }
        self.typed = Some(t);
        self.typed_done();
    }

    fn typed_done(&mut self) {
        self.shown = self
            .typed
            .as_deref()
            .and_then(|t| t.parse().ok())
            .unwrap_or(0.0);
        self.counts = true;
        self.joins_bracket = true;
        self.lit = None;
    }

    fn sign(&mut self) {
        let after_op = self.typed.is_none() && !self.counts;
        if after_op || self.fresh() {
            self.typed = Some("-0".into());
            self.shown = -0.0;
            self.counts = true;
            self.joins_bracket = true;
        } else if let Some(t) = &mut self.typed {
            if let Some(rest) = t.strip_prefix('-') {
                *t = rest.to_owned();
            } else {
                t.insert(0, '-');
            }
            self.shown = -self.shown;
        } else {
            self.shown = -self.shown;
        }
    }

    fn op(&mut self, op: Op) {
        self.lit = Some(op);
        if !self.counts {
            match self.waiting.last_mut() {
                Some(Token::Op(o)) => *o = op,
                Some(Token::Open) => self.lit = None,
                _ => {}
            }
            return;
        }
        self.waiting.push(Token::Value(self.shown));
        self.waiting.push(Token::Op(op));
        self.typed = None;
        self.counts = false;
        let body = &self.waiting[self.open_at()..self.waiting.len() - 1];
        let certain = match op {
            Op::Add | Op::Sub => Some(eval(body)),
            Op::Mul | Op::Div => {
                let from = body
                    .iter()
                    .rposition(|t| matches!(t, Token::Op(Op::Add | Op::Sub)))
                    .map_or(0, |p| p + 1);
                Some(eval(&body[from..]))
            }
            Op::Pow => None,
        };
        if let Some(v) = certain {
            if !v.is_finite() {
                return self.fail();
            }
            self.shown = v;
        }
    }

    fn equals(&mut self) {
        if self.waiting.is_empty() {
            if let Some((op, n)) = self.last {
                let v = apply(self.shown, op, n);
                self.result(v, false);
            }
            return;
        }
        let operand = self.shown;
        self.last = match self.waiting.last() {
            Some(Token::Op(op)) => Some((*op, operand)),
            _ => None,
        };
        let mut all = std::mem::take(&mut self.waiting);
        all.push(Token::Value(operand));
        let v = eval(&all);
        self.result(v, false);
    }

    fn percent(&mut self) {
        let v = match self.waiting.last() {
            Some(Token::Op(Op::Add | Op::Sub)) => {
                let body = &self.waiting[self.open_at()..self.waiting.len() - 1];
                eval(body) * self.shown / 100.0
            }
            _ => self.shown / 100.0,
        };
        self.result(v, !self.waiting.is_empty());
    }

    fn func(&mut self, f: Func) {
        let x = self.shown;
        let v = match f {
            Func::Square => x * x,
            Func::Cube => x * x * x,
            Func::Reciprocal => 1.0 / x,
            Func::Sqrt => x.sqrt(),
            Func::Factorial => factorial(x).unwrap_or(f64::NAN),
            Func::Sin => x.sin(),
            Func::Cos => x.cos(),
            Func::Tan => x.tan(),
            Func::Ln => x.ln(),
            Func::Log => x.log10(),
        };
        self.result(v, !self.waiting.is_empty());
    }

    fn clear(&mut self) {
        if self.typed.is_none() {
            *self = Keypad::default();
            return;
        }
        self.typed = None;
        self.shown = 0.0;
        self.counts = self.waiting.is_empty();
        self.joins_bracket = false;
        self.lit = match self.waiting.last() {
            Some(Token::Op(op)) => Some(*op),
            _ => None,
        };
    }

    fn open(&mut self) {
        if self.counts && self.joins_bracket {
            self.waiting.push(Token::Value(self.shown));
            self.waiting.push(Token::Op(Op::Mul));
        }
        self.waiting.push(Token::Open);
        self.typed = None;
        self.counts = false;
        self.lit = None;
    }

    fn close(&mut self) {
        let Some(p) = self.waiting.iter().rposition(|t| *t == Token::Open) else {
            return;
        };
        let mut body = self.waiting.split_off(p + 1);
        self.waiting.pop();
        body.push(Token::Value(self.shown));
        let v = eval(&body);
        self.result(v, true);
    }
}
