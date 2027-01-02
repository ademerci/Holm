//! Walk vectors GF1 to GF6 of `formats-neighbours.md` 8.2 and the other walk cases of `chat.md` (CHT-023).

use holm_wire::chat::gif_walk;

const GF1: &str = "47494638396101000100800000000000FFFFFF2C00000000010001000002024401003B";
/// GF1's picture block.
const PIC: &str = "2C0000000001000100000202440100";

mod hex {
    pub fn decode(s: &str) -> Option<Vec<u8>> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
            .collect()
    }
}

fn gf1() -> Vec<u8> {
    hex::decode(GF1).unwrap()
}

#[test]
fn gf1_used_as_is() {
    let w = gif_walk(&gf1()).unwrap();
    assert_eq!((w.width, w.height, w.pictures), (1, 1, 1));
    assert_eq!(w.bytes, gf1());
}

#[test]
fn gf2_cut_end_gets_its_trailer() {
    let b = gf1();
    let w = gif_walk(&b[..b.len() - 1]).unwrap();
    assert_eq!((w.pictures, w.bytes.len()), (1, 35));
    assert_eq!(w.bytes, b);
}

#[test]
fn gf3_1025_wide_refused() {
    let mut b = gf1();
    b[6..8].copy_from_slice(&[0x01, 0x04]);
    assert_eq!(gif_walk(&b), None);
}

#[test]
fn gf4_canvas_zero() {
    let mut b = gf1();
    b[6..10].fill(0);
    let w = gif_walk(&b).unwrap();
    assert_eq!((w.width, w.height), (1, 1));
}

#[test]
fn gf5_two_pictures() {
    let mut b = gf1();
    b.pop();
    b.extend(hex::decode(PIC).unwrap());
    b.push(0x3B);
    let w = gif_walk(&b).unwrap();
    assert_eq!(w.pictures, 2);
    assert_eq!(w.bytes, b);
}

#[test]
fn gf6_code_size_12_refused() {
    let b = hex::decode("474946383961010001000000002C0000000001000100000C024401003B").unwrap();
    assert_eq!(gif_walk(&b), None);
}

#[test]
fn sixty_full_pictures_claiming_size_zero_stop_at_38() {
    let mut b = hex::decode("47494638396100000000000000").unwrap();
    for _ in 0..60 {
        b.extend(hex::decode("2C0000000000040004000202440100").unwrap());
    }
    b.push(0x3B);
    let w = gif_walk(&b).unwrap();
    assert_eq!((w.width, w.height, w.pictures), (1024, 1024, 38));
    assert_eq!(*w.bytes.last().unwrap(), 0x3B);
    assert!(w.bytes.len() < b.len());
}

#[test]
fn cut_inside_second_picture_keeps_the_first() {
    let mut b = gf1();
    b.pop();
    b.extend(&hex::decode(PIC).unwrap()[..12]);
    assert_eq!(gif_walk(&b).unwrap().bytes, gf1());
}

#[test]
fn not_gif8_refused() {
    let mut b = gf1();
    b[0] = b'X';
    assert_eq!(gif_walk(&b), None);
    assert_eq!(gif_walk(&b[..12]), None);
}
