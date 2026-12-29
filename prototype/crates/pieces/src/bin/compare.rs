//! `compare <a.png> <b.png> [report-a.txt [report-b.txt]]`: the picture rule of ci.md Steps P3 and the
//! text exception of P5 (prototype.md part A). Exit 0 passed, 1 failed, 3 passed only by the text
//! exception ("owner looks").
// shortcut: no amplified difference picture is written; the 8 worst 40 x 40 squares are logged instead.
use std::process::exit;

type Img = (u32, u32, Vec<[u8; 4]>);

fn load(path: &str) -> Result<Img, String> {
    let dec = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).map_err(|e| format!("{path}: {e}"))?));
    let mut r = dec.read_info().map_err(|e| format!("{path}: {e}"))?;
    let mut buf = vec![0; r.output_buffer_size().ok_or("too big")?];
    let info = r.next_frame(&mut buf).map_err(|e| format!("{path}: {e}"))?;
    if info.bit_depth != png::BitDepth::Eight {
        return Err(format!("{path}: only 8-bit pictures"));
    }
    let n = info.color_type.samples();
    // Red, green and blue laid over opaque black; transparency kept.
    let px = buf[..info.buffer_size()]
        .chunks(n)
        .map(|p| {
            let a = if n == 4 || n == 2 { p[n - 1] } else { 255 };
            let k = |v: u8| ((v as u32 * a as u32 + 127) / 255) as u8;
            if n >= 3 { [k(p[0]), k(p[1]), k(p[2]), a] } else { [k(p[0]), k(p[0]), k(p[0]), a] }
        })
        .collect();
    Ok((info.width, info.height, px))
}

fn differs(a: [u8; 4], b: [u8; 4]) -> bool {
    (0..4).map(|i| a[i].abs_diff(b[i])).max().unwrap() >= 24
}

/// `text: <file> x y w h` lines of a report for this picture's file name.
fn boxes(report: &str, file: &str) -> Vec<(u32, u32, u32, u32)> {
    report
        .lines()
        .filter_map(|l| {
            let v: Vec<&str> = l.strip_prefix("text: ")?.split(' ').collect();
            let n: Vec<u32> = v.get(1..5)?.iter().filter_map(|s| s.parse::<f32>().ok().map(|f| f.max(0.0) as u32)).collect();
            (v[0] == file && n.len() == 4).then(|| (n[0], n[1], n[2], n[3]))
        })
        .collect()
}

/// Ink box (left, top, width, height) and mean brightness of a box (ci.md P5 (b)).
fn ink(img: &Img, (x, y, w, h): (u32, u32, u32, u32)) -> Option<(i64, i64, i64, i64, f64)> {
    let (iw, ih, px) = img;
    let (x1, y1) = ((x + w).min(*iw), (y + h).min(*ih));
    let mut counts = std::collections::HashMap::new();
    let mut sum = 0.0;
    for yy in y..y1 {
        for xx in x..x1 {
            let p = px[(yy * iw + xx) as usize];
            *counts.entry(p).or_insert(0) += 1;
            sum += (p[0] as f64 + p[1] as f64 + p[2] as f64) / 3.0;
        }
    }
    let bg = *counts.iter().max_by_key(|e| e.1)?.0;
    let (mut l, mut t, mut r, mut b) = (i64::MAX, i64::MAX, i64::MIN, i64::MIN);
    for yy in y..y1 {
        for xx in x..x1 {
            if differs(px[(yy * iw + xx) as usize], bg) {
                (l, t, r, b) = (l.min(xx as i64), t.min(yy as i64), r.max(xx as i64), b.max(yy as i64));
            }
        }
    }
    let n = ((x1 - x) * (y1 - y)).max(1) as f64;
    Some(if l == i64::MAX { (0, 0, 0, 0, sum / n) } else { (l, t, r - l + 1, b - t + 1, sum / n) })
}

/// 0 passed, 1 failed, 3 owner looks. Lines go to `out`.
fn compare(a: &Img, b: &Img, text: &[(u32, u32, u32, u32)], out: &mut Vec<String>) -> i32 {
    if (a.0, a.1) != (b.0, b.1) {
        out.push(format!("sizes differ: {}x{} against {}x{}", a.0, a.1, b.0, b.1));
        return 1;
    }
    let w = a.0;
    let diff: Vec<bool> = a.2.iter().zip(&b.2).map(|(p, q)| differs(*p, *q)).collect();
    let share = |m: &dyn Fn(u32, u32) -> bool| {
        diff.iter().enumerate().filter(|(i, d)| **d && m(*i as u32 % w, *i as u32 / w)).count() as f64 * 100.0 / diff.len() as f64
    };
    let all = share(&|_, _| true);
    let mut squares = std::collections::HashMap::new();
    for (i, _) in diff.iter().enumerate().filter(|e| *e.1) {
        *squares.entry((i as u32 % w / 40, i as u32 / w / 40)).or_insert(0) += 1;
    }
    let mut sq: Vec<_> = squares.into_iter().collect();
    sq.sort_by(|x, y| y.1.cmp(&x.1));
    out.push(format!("differing pixels: {all:.3} % (limit 1 %)"));
    for ((sx, sy), n) in sq.iter().take(8) {
        out.push(format!("square {} {}: {n}", sx * 40, sy * 40));
    }
    if all <= 1.0 {
        return 0;
    }
    let inside = |x: u32, y: u32| text.iter().any(|&(bx, by, bw, bh)| x >= bx && x < bx + bw && y >= by && y < by + bh);
    let outside = share(&|x, y| !inside(x, y));
    out.push(format!("text exception: outside the {} text boxes {outside:.3} %", text.len()));
    let mut ok = !text.is_empty() && outside <= 1.0;
    for &bx in text {
        let (Some(p), Some(q)) = (ink(a, bx), ink(b, bx)) else { continue };
        let near = [p.0 - q.0, p.1 - q.1, p.2 - q.2, p.3 - q.3].iter().all(|d| d.abs() <= 2) && (p.4 - q.4).abs() <= 8.0;
        out.push(format!("box {bx:?}: ink {:?} against {:?}, brightness {:.1} against {:.1}: {}", &[p.0, p.1, p.2, p.3], &[q.0, q.1, q.2, q.3], p.4, q.4, if near { "agree" } else { "DIFFER" }));
        ok &= near;
    }
    if ok { 3 } else { 1 }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 2 {
        eprintln!("compare <a.png> <b.png> [report-a.txt [report-b.txt]]");
        exit(2);
    }
    let file = std::path::Path::new(&args[0]).file_name().and_then(|f| f.to_str()).unwrap_or("").to_string();
    let mut text = Vec::new();
    for r in args.iter().skip(2) {
        match std::fs::read_to_string(r) {
            Ok(s) => text.extend(boxes(&s, &file)),
            Err(e) => {
                eprintln!("{r}: {e}");
                exit(1);
            }
        }
    }
    let (a, b) = match (load(&args[0]), load(&args[1])) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(e), _) | (_, Err(e)) => {
            eprintln!("{e}");
            exit(1);
        }
    };
    let mut out = Vec::new();
    let code = compare(&a, &b, &text, &mut out);
    println!("{}\n{file}: {}", out.join("\n"), ["passed", "FAILED", "", "owner looks (text exception)"][code as usize]);
    exit(code);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn img(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Img {
        (w, h, (0..w * h).map(|i| f(i % w, i / w)).collect())
    }

    #[test]
    fn rule_and_text_exception() {
        let black = img(100, 100, |_, _| [0, 0, 0, 255]);
        let mut out = vec![];
        // 23 apart is the same pixel; 24 differs.
        assert_eq!(compare(&black, &img(100, 100, |_, _| [23, 0, 0, 255]), &[], &mut out), 0);
        assert_eq!(compare(&black, &img(100, 100, |x, _| if x < 2 { [24, 0, 0, 255] } else { [0, 0, 0, 255] }), &[], &mut out), 1);
        assert_eq!(compare(&black, &img(100, 100, |x, y| if x == 0 && y < 100 { [255; 4] } else { [0, 0, 0, 255] }), &[], &mut out), 0);
        assert_eq!(compare(&black, &img(99, 100, |_, _| [0, 0, 0, 255]), &[], &mut out), 1);
        // Text drawn 1 px apart inside its box: fails 1 %, passes the text exception.
        let text = |dx: u32| img(50, 50, move |x, y| if (20 + dx..40 + dx).contains(&x) && (10..30).contains(&y) { [255; 4] } else { [0, 0, 0, 255] });
        let b = [(5, 5, 42, 30)];
        assert_eq!(compare(&text(0), &text(1), &b, &mut out), 3);
        assert_eq!(compare(&text(0), &text(5), &b, &mut out), 1, "ink moved 5 px");
        assert_eq!(compare(&text(0), &text(1), &[], &mut out), 1, "no boxes");
        assert_eq!(boxes("text: p7.png 1 2 3.4 5\ntext: p5.png 0 0 1 1\n", "p7.png"), vec![(1, 2, 3, 5)]);
    }
}
