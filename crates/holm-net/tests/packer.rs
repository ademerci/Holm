//! The Packer (`transfer.md` P, R.8; tests BEA-015, BEA-016, BEA-031).

use holm_net::packer::{
    PackEnd, PackError, check, clean_partial, empty_folder, list, pack, plan_folder, write_text,
    zip_names,
};
use std::fs;
use std::path::{Path, PathBuf};

fn temp(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("holm-packer-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

fn names(f: &Path, top: &str) -> Vec<String> {
    let mut v: Vec<String> = plan_folder(f, top)
        .unwrap()
        .items
        .into_iter()
        .map(|i| i.name)
        .collect();
    v.sort();
    v
}

#[test]
fn trip_with_a_link_left_out() {
    let t = temp("trip");
    let trip = t.join("Trip");
    fs::create_dir_all(trip.join("a")).unwrap();
    fs::create_dir_all(trip.join("empty")).unwrap();
    fs::write(trip.join("a/b.jpg"), b"jpeg bytes").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(trip.join("a/b.jpg"), trip.join("link.jpg")).unwrap();
    let p = plan_folder(&trip, "Trip").unwrap();
    assert_eq!((p.left_out, p.total), (0, 10));
    assert_eq!(
        names(&trip, "Trip"),
        ["Trip/", "Trip/a/", "Trip/a/b.jpg", "Trip/empty/"]
    );
    fs::remove_dir_all(&t).unwrap();
}

#[test]
fn cleaned_names_that_collide() {
    let t = temp("names");
    let f = t.join("F");
    fs::create_dir_all(&f).unwrap();
    fs::write(f.join("a.txt"), b"1").unwrap();
    fs::write(f.join("a\u{202E}.txt"), b"2").unwrap();
    #[cfg(unix)]
    fs::write(f.join("x\\y"), b"3").unwrap();
    let n = names(&f, "F");
    assert!(
        n.contains(&"F/a.txt".to_owned()) && n.contains(&"F/a (1).txt".to_owned()),
        "{n:?}"
    );
    #[cfg(unix)]
    assert!(n.contains(&"F/x_y".to_owned()), "{n:?}");
    fs::remove_dir_all(&t).unwrap();
}

#[test]
fn thirty_two_levels_exactly() {
    let t = temp("levels");
    let f = t.join("F");
    let mut deep = f.clone();
    for i in 0..32 {
        deep = deep.join(i.to_string());
    }
    fs::create_dir_all(&deep).unwrap();
    fs::write(deep.join("x"), b"x").unwrap();
    plan_folder(&f, "F").unwrap();
    fs::create_dir(deep.join("33")).unwrap();
    assert_eq!(plan_folder(&f, "F"), Err(PackError::Levels));
    fs::remove_dir_all(&t).unwrap();
}

#[test]
fn ten_thousand_files_exactly() {
    let t = temp("files");
    let f = t.join("F");
    fs::create_dir_all(&f).unwrap();
    for i in 0..10_000 {
        fs::write(f.join(i.to_string()), b"").unwrap();
    }
    plan_folder(&f, "F").unwrap();
    fs::write(f.join("one more"), b"").unwrap();
    assert_eq!(plan_folder(&f, "F"), Err(PackError::Files));
    fs::remove_dir_all(&t).unwrap();
}

#[test]
fn zip_names_of_p3() {
    let v = zip_names(
        &[
            "/x/Trip".into(),
            "/y/Trip".into(),
            "/z/Trip".into(),
            "/..".into(),
        ],
        false,
    );
    assert_eq!(
        v,
        ["Trip.zip", "Trip (2).zip", "Trip (3).zip", "Folder.zip"]
    );
    let long = "é".repeat(200);
    let v = zip_names(
        &[
            PathBuf::from(format!("/x/{long}")),
            PathBuf::from(format!("/y/{long}")),
        ],
        true,
    );
    assert!(v.iter().all(|n| n.len() <= 255), "{v:?}");
    assert!(v[0].ends_with(".zip") && v[1].ends_with(" (2).zip"));
    #[cfg(windows)]
    assert_eq!(zip_names(&["E:\\".into()], false), ["E.zip"]);
}

#[test]
fn list_files_first_and_folders_off() {
    let t = temp("list");
    fs::create_dir_all(t.join("dir")).unwrap();
    fs::write(t.join("f.txt"), b"x").unwrap();
    let paths = vec![t.join("dir"), t.join("f.txt"), t.join("gone")];
    let l = list(&paths, true);
    assert_eq!(
        (l.files, l.folders, l.left_out),
        (vec![t.join("f.txt")], vec![t.join("dir")], 1)
    );
    let l = list(&paths, false);
    assert!(l.folders_off && l.folders.is_empty() && l.left_out == 2);
    fs::remove_dir_all(&t).unwrap();
}

#[test]
fn text_file_and_start_clean_up() {
    let t = temp("text");
    let text = "hello Grüße 👋\r\nand LF\n";
    let p = write_text(&t, text).unwrap();
    let n = p.file_name().unwrap().to_str().unwrap();
    assert!(n.starts_with("beam-") && n.ends_with(".txt"));
    assert_eq!(fs::read(&p).unwrap(), text.as_bytes());
    let outside = temp("outside");
    fs::write(outside.join("keep"), b"k").unwrap();
    fs::create_dir(t.join("sub")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, t.join("link")).unwrap();
    empty_folder(&t);
    assert_eq!(fs::read_dir(&t).unwrap().count(), 0);
    assert!(outside.join("keep").exists(), "links are not followed");
    fs::remove_dir_all(&t).unwrap();
    fs::remove_dir_all(&outside).unwrap();
}

#[test]
fn dangerous_check() {
    let t = temp("check");
    let w = |n: &str, b: &[u8]| {
        fs::write(t.join(n), b).unwrap();
        t.join(n)
    };
    let files = [
        w("setup.exe", b"x"),
        w("README", b"text"),
        w("photo.jpg", b"MZ\x90\x00"),
        w("notes.txt", b"plain"),
        t.join("deleted.txt"),
    ];
    assert_eq!(check(&files), [true, true, true, false, true]);
    let rev: Vec<PathBuf> = files.iter().rev().cloned().collect();
    assert_eq!(check(&rev), [true, false, true, true, true]);
    fs::remove_dir_all(&t).unwrap();
}

#[test]
fn clean_partial_deletes_only_its_helpers() {
    let t = temp("partial");
    for n in [
        "a.jpg.0123456789ab.tmp",
        "b.0123456789ab.tmp",
        "a.jpg",
        "c.0123456789ac.tmp",
        ".0123456789ab.tmp",
    ] {
        fs::write(t.join(n), b"x").unwrap();
    }
    fs::create_dir(t.join("d.0123456789ab.tmp")).unwrap();
    clean_partial(&t, "0123456789AB");
    clean_partial(&t, "../x");
    assert!(t.join("a.jpg.0123456789ab.tmp").exists());
    clean_partial(&t, "0123456789ab");
    let mut left: Vec<String> = fs::read_dir(&t)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    left.sort();
    assert_eq!(left, ["a.jpg", "c.0123456789ac.tmp", "d.0123456789ab.tmp"]);
    let _ = fs::remove_dir_all(&t);
}

/// P.2 writing: every planned entry with its bytes, empty folders kept, a file gone before packing left out whole,
/// a date before 1980 becomes now, progress reaches the total.
#[test]
fn pack_writes_the_planned_zip() {
    use std::io::Read;
    use std::sync::atomic::AtomicBool;
    let t = temp("pack");
    let trip = t.join("Trip");
    fs::create_dir_all(trip.join("a")).unwrap();
    fs::create_dir_all(trip.join("empty")).unwrap();
    fs::write(trip.join("a/b.jpg"), b"jpeg bytes").unwrap();
    fs::write(trip.join("c.txt"), vec![b'c'; 200_000]).unwrap();
    fs::write(trip.join("gone.txt"), b"x").unwrap();
    let old = fs::File::options()
        .write(true)
        .open(trip.join("c.txt"))
        .unwrap();
    old.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(86_400))
        .unwrap();
    drop(old);
    let plan = plan_folder(&trip, "Trip").unwrap();
    fs::remove_file(trip.join("gone.txt")).unwrap();
    let out = t.join("Trip.zip");
    let mut last = (0, 0);
    let end = pack(&plan, &out, &AtomicBool::new(false), &|_| 0, &mut |d, n| {
        last = (d, n)
    });
    assert!(matches!(end, PackEnd::Done { left_out: 1 }), "{end:?}");
    assert_eq!(last, (200_010, 200_011), "bytes read of the planned total");
    let mut z = zip::ZipArchive::new(fs::File::open(&out).unwrap()).unwrap();
    let mut got: Vec<String> = z.file_names().map(|n| n.unwrap().into_owned()).collect();
    got.sort();
    assert_eq!(
        got,
        [
            "Trip/",
            "Trip/a/",
            "Trip/a/b.jpg",
            "Trip/c.txt",
            "Trip/empty/"
        ]
    );
    let mut s = Vec::new();
    z.by_name("Trip/a/b.jpg")
        .unwrap()
        .read_to_end(&mut s)
        .unwrap();
    assert_eq!(s, b"jpeg bytes");
    let c = z.by_name("Trip/c.txt").unwrap();
    assert_eq!(c.compression(), zip::CompressionMethod::Deflated);
    assert!(c.compressed_size() < 200_000);
    assert!(
        c.last_modified().unwrap().year() >= 2026,
        "1970 becomes now"
    );
}

/// *Cancel* while packing deletes the partial ZIP; an existing ZIP of the same name is never overwritten.
#[test]
fn pack_cancel_deletes_the_partial_zip() {
    use std::sync::atomic::AtomicBool;
    let t = temp("cancel");
    let f = t.join("F");
    fs::create_dir_all(&f).unwrap();
    fs::write(f.join("big.bin"), vec![1u8; 300_000]).unwrap();
    let plan = plan_folder(&f, "F").unwrap();
    let out = t.join("F.zip");
    let cancel = AtomicBool::new(false);
    let end = pack(&plan, &out, &cancel, &|_| 0, &mut |_, _| {
        cancel.store(true, std::sync::atomic::Ordering::SeqCst)
    });
    assert!(matches!(end, PackEnd::Cancelled));
    assert!(!out.exists());
    fs::write(&out, b"mine").unwrap();
    let end = pack(&plan, &out, &AtomicBool::new(false), &|_| 0, &mut |_, _| {});
    assert!(matches!(end, PackEnd::Failed(_)));
    assert_eq!(fs::read(&out).unwrap(), b"mine");
}
