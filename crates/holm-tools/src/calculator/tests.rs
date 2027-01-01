//! Tests of `tools.md` *Tests*, rows TLA-013, TLA-014 and TLA-015.

use super::*;
use std::f64::consts::{E, PI};

fn near(input: &str, want: f64) {
    let got = calc(input).unwrap_or_else(|| panic!("{input:?} has no result"));
    assert!((got - want).abs() <= 1e-9, "{input:?}: {got} != {want}");
}

#[test]
fn typed_table_of_tla_013() {
    for (i, v) in [
        ("1+2", 3.0),
        ("2+3*4", 14.0),
        ("(2+3)*4", 20.0),
        ("10/4", 2.5),
        ("2^10", 1024.0),
        ("2^3^2", 512.0),
        ("-2^2", -4.0),
        ("(-2)^2", 4.0),
        ("--3", 3.0),
        ("2pi", 2.0 * PI),
        ("ln(e)", 1.0),
        ("sin(pi)", 0.0),
        ("50 + 15%", 57.5),
        ("80 - 25%", 60.0),
        ("12,5 × 4 + 15%", 57.5),
        ("50 + 2*15%", 50.3),
        ("50 + (15%)", 50.15),
        ("15%", 0.15),
        ("50 + 10%^2", 50.01),
        ("200*15%", 30.0),
        ("1,5 × 2", 3.0),
        ("9 ÷ 3", 3.0),
        ("7 − 2", 5.0),
        ("2(3+4)", 14.0),
        ("sqrt(16)+1", 5.0),
        ("sqrt 2 ^ 2", 2.0),
        ("abs(-3)", 3.0),
        ("log(1000)", 3.0),
        ("1 000 000 / 4", 250_000.0),
        ("1e3+1", 1001.0),
        ("3 * 4 =", 12.0),
        (".5+.25", 0.75),
        ("5!", 120.0),
        ("0!", 1.0),
        ("3!+1", 7.0),
        ("-3!", -6.0),
        ("3!!", 720.0),
    ] {
        near(i, v);
    }
}

#[test]
fn rows_that_follow_from_the_grammar() {
    for (i, v) in [
        ("6/2(1+2)", 9.0),
        ("100+10%+10%", 121.0),
        ("50 + -15%", 42.5),
        ("100 + (10+5)%", 115.0),
        ("2e", 2.0 * E),
        ("2e3", 2000.0),
        ("2e-1", 0.2),
        ("50 + 2*(15%)", 50.3),
        ("50 + 2*(1+15%)", 52.3),
        ("ln(e)^2", 1.0),
        ("sqrt(16)!", 24.0),
        ("sqrt(16)%", 0.04),
        ("50 + sqrt(16)%", 52.0),
        ("50 + 15 %", 57.5),
        ("50 + 5!%", 110.0),
        ("50 + 10%%", 50.05),
        ("pi e", PI * E),
        ("1.000", 1.0),
        ("2 3", 23.0),
        ("Wurzel(9)", 3.0),
    ] {
        near(i, v);
    }
}

#[test]
fn refusals() {
    for i in [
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
        "2 x 3",
        "pie",
        "pi2",
        "(2)3",
        "1.000,5",
    ] {
        assert_eq!(calc(i), None, "{i:?}");
    }
    // Over 300 UTF-16 code units, counted as typed, before cleaning.
    let long = format!("1{}", "+0".repeat(150));
    assert_eq!(calc(&long), None);
    assert_eq!(calc(&long[..299]), Some(1.0));
}

#[test]
fn shown_values() {
    for (v, s) in [
        (42.0, "42"),
        (2.5, "2.5"),
        (1.0 / 3.0, "0.333333333333"),
        (0.1 + 0.2, "0.3"),
        (-0.0, "0"),
        (1e-17, "0"),
        (123_456_789_012_345.0, "1.23456789012E+14"),
        (57.5, "57.5"),
        (-4.0, "-4"),
        // Around both switch points (the vectors of ci.md win where they differ).
        (999_999_999_999.0, "999999999999"),
        (1e12, "1E+12"),
        (999_999_999_999.5, "1E+12"),
        (0.0001, "0.0001"),
        (0.00001, "1E-05"),
        (0.000_099_999_999_999_99, "0.0001"),
        (-1.5e-7, "-1.5E-07"),
        (2.0 * PI, "6.28318530718"),
    ] {
        assert_eq!(show(v), s, "{v:e}");
    }
    // Enter copies the value without "= ".
    assert_eq!(show(calc("12,5 × 4 + 15%").unwrap()), "57.5");
}

fn press(keys: &str) -> Keypad {
    let mut k = Keypad::default();
    for w in keys.split(' ') {
        let key = match w {
            "+" => KeypadKey::Op(Op::Add),
            "-" => KeypadKey::Op(Op::Sub),
            "×" => KeypadKey::Op(Op::Mul),
            "÷" => KeypadKey::Op(Op::Div),
            "xʸ" => KeypadKey::Op(Op::Pow),
            "=" => KeypadKey::Equals,
            "%" => KeypadKey::Percent,
            "±" => KeypadKey::Sign,
            "C" | "AC" => KeypadKey::Clear,
            "." => KeypadKey::Dot,
            "(" => KeypadKey::Open,
            ")" => KeypadKey::Close,
            "π" => KeypadKey::Pi,
            "e" => KeypadKey::E,
            "√" => KeypadKey::Func(Func::Sqrt),
            "x²" => KeypadKey::Func(Func::Square),
            "x³" => KeypadKey::Func(Func::Cube),
            "1/x" => KeypadKey::Func(Func::Reciprocal),
            "n!" => KeypadKey::Func(Func::Factorial),
            "sin" => KeypadKey::Func(Func::Sin),
            "cos" => KeypadKey::Func(Func::Cos),
            "tan" => KeypadKey::Func(Func::Tan),
            "ln" => KeypadKey::Func(Func::Ln),
            "log" => KeypadKey::Func(Func::Log),
            d => KeypadKey::Digit(d.parse().unwrap_or_else(|_| panic!("key {d}"))),
        };
        k.key(key);
    }
    k
}

fn shows(keys: &str, want: &str) {
    assert_eq!(press(keys).display(), want.replace('-', "−"), "{keys}");
}

#[test]
fn keypad_table_of_tla_014() {
    for (k, s) in [
        ("1 2 + 3 =", "15"),
        ("2 + 3 × 4 =", "14"),
        ("2 × 3 + 4 =", "10"),
        ("1 0 - 4 ÷ 2 =", "8"),
        ("2 xʸ 1 0 =", "1024"),
        ("2 + 3 xʸ 2 =", "11"),
        ("3 + × 2 =", "6"),
        ("0 0 1 . 5", "1.5"),
        (". 5", "0.5"),
        ("1 . . 2", "1.2"),
        ("5 ± × 3 =", "-15"),
        ("2 + 3 + ×", "5"),
        ("1 0 - ± 3 =", "13"),
        ("2 × 3 +", "6"),
        ("2 + 3 ×", "3"),
        ("2 + 3 × 4 -", "14"),
        ("2 + 3 × 4 ×", "12"),
        ("2 + 3 = =", "8"),
        ("2 + 3 = = =", "11"),
        ("2 + 3 × 4 = =", "56"),
        ("5 - 2 = = =", "-1"),
        ("2 + =", "4"),
        ("5 × ± 3 =", "-15"),
        ("2 + 3 + × =", "17"),
        ("2 + 3 = 1 0 =", "13"),
        ("5 0 + 1 0 %", "5"),
        ("5 0 + 1 0 % =", "55"),
        ("8 0 - 2 5 % =", "60"),
        ("2 0 0 × 1 5 % =", "30"),
        ("1 5 %", "0.15"),
        ("1 2 3 4 5 6 7 8 9 0 1 2 3 4", "123456789012"),
        ("± 5", "-5"),
        ("1 ÷ 3 = × 3 =", "1"),
        ("2 ± xʸ 2 =", "4"),
        ("2 + 3 × -", "3"),
        ("5 × ( 3 = =", "15"),
        ("± 0", "-0"),
    ] {
        shows(k, s);
    }
}

#[test]
fn keypad_errors_and_recovery() {
    for k in ["9 ÷ 0 =", "9 ÷ 0 +", "1 0 xʸ 4 0 0 ="] {
        let mut p = press(k);
        assert_eq!(p.display(), "Error", "{k}");
        assert_eq!(p.copy_text(), None);
        for key in [
            KeypadKey::Op(Op::Add),
            KeypadKey::Func(Func::Sqrt),
            KeypadKey::Equals,
        ] {
            p.key(key);
            assert_eq!(p.display(), "Error");
        }
        for key in [
            KeypadKey::Digit(5),
            KeypadKey::Op(Op::Add),
            KeypadKey::Digit(1),
            KeypadKey::Equals,
        ] {
            p.key(key);
        }
        assert_eq!(p.display(), "6");
    }
    let mut p = press("9 ÷ 0 =");
    p.key(KeypadKey::Clear);
    assert_eq!(p.display(), "0");
}

#[test]
fn clear_then_all_clear_and_the_lit_operator() {
    let mut p = press("5 + 3");
    assert!(p.clear_is_c());
    p.key(KeypadKey::Clear);
    assert_eq!(p.display(), "0");
    assert_eq!(p.lit, Some(Op::Add));
    p.key(KeypadKey::Digit(4));
    p.key(KeypadKey::Equals);
    assert_eq!(p.display(), "9");
    assert!(!p.clear_is_c());
    p.key(KeypadKey::Clear);
    p.key(KeypadKey::Equals);
    assert_eq!(p.display(), "0");

    let mut p = press("3 ×");
    assert_eq!(p.lit, Some(Op::Mul));
    p.key(KeypadKey::Op(Op::Sub));
    assert_eq!(p.lit, Some(Op::Sub));
    p.key(KeypadKey::Digit(2));
    assert_eq!(p.lit, None);
    // The copy uses '-'.
    assert_eq!(press("± 5").copy_text().as_deref(), Some("-5"));
}

#[test]
fn scientific_keys_of_tla_015() {
    for (k, s) in [
        ("1 6 √", "4"),
        ("3 x²", "9"),
        ("2 x³", "8"),
        ("3 ± x²", "9"),
        ("4 1/x", "0.25"),
        ("5 n!", "120"),
        ("0 n!", "1"),
        ("e ln", "1"),
        ("1 0 0 0 log", "3"),
        ("1 ln", "0"),
        ("0 cos", "1"),
        ("0 sin", "0"),
        ("0 tan", "0"),
        ("2 + 9 √ =", "5"),
        ("2 × π =", "6.28318530718"),
        ("π ( 2 ) =", "2"),
        ("2 × ( 3 + 4 ) =", "14"),
        ("( 1 + 2 ) × 3 =", "9"),
        ("2 ( 3 + 4 ) =", "14"),
        ("2 × ( 3 + 4 =", "14"),
        ("( ( 1 + 2 ) × ( 3 + 1 ) ) ÷ 4 =", "3"),
        ("2 × ( 3 + 4 )", "7"),
        ("( 1 + 2 ) ( 3 + 1 ) =", "12"),
        ("9 √ ( 2 ) =", "2"),
    ] {
        shows(k, s);
    }
    for k in ["4 ± √", "0 1/x", "0 ln", "3 ± n!", "2 . 5 n!", "1 7 1 n!"] {
        assert_eq!(press(k).display(), "Error", "{k}");
    }
    // `)` without an open bracket does nothing; an operator right after `(` is ignored.
    shows("5 )", "5");
    shows("( + 2 ) =", "2");
}
