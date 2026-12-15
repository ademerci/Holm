use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::security::SecurityGuards;
use crate::sharing::peer_guard::SharingGuards;

/// Packs folders dropped onto a Beam target into a temporary ZIP. Links inside (or at) the folder aren't
/// followed, and depth, file count, and byte totals are strictly bounded.
pub struct FolderPack;

impl FolderPack {
    pub const MAX_DEPTH: usize = 32;
    pub const MAX_FILES: usize = 10_000;
    pub const MAX_TOTAL_BYTES: u64 = 10 * 1024 * 1024 * 1024;

    pub fn temp_folder() -> io::Result<PathBuf> {
        SecurityGuards::get_private_temp_directory("Beam")
    }

    /// `"Holiday photos.zip"` for `C:\...\Holiday photos`, `"E.zip"` for a drive; `"(2)"` and on if taken.
    pub fn zip_path_for(folder: &Path, temp_folder: &Path) -> io::Result<PathBuf> {
        let raw = folder.to_string_lossy();
        let trimmed = raw.trim_end_matches(['\\', '/']);
        let base = match trimmed.rfind(['\\', '/']) {
            Some(pos) => &trimmed[pos + 1..],
            None => trimmed,
        };
        let mut name = if base.is_empty() {
            trimmed.trim_end_matches(':').to_string()
        } else if base.len() == 2 && base.ends_with(':') {
            base[..1].to_string()
        } else {
            base.to_string()
        };
        const INVALID: &[char] = &['\\', '/', ':', '*', '?', '"', '<', '>', '|', '\0'];
        name = name
            .chars()
            .map(|c| if c.is_control() || INVALID.contains(&c) { '_' } else { c })
            .collect();
        name = SharingGuards::strip_unsafe_text(Some(&name), false, false);
        name = name.trim().trim_end_matches(['.', ' ']).to_string();
        if name.is_empty() || name.chars().all(|c| c == '.') {
            name = "Folder".to_string();
        }

        let mut candidate = temp_folder.join(format!("{name}.zip"));
        let mut n = 2usize;
        while candidate.exists() || SecurityGuards::is_link(&candidate) {
            if n > 10_000 {
                return Err(io::Error::other("Couldn't pick a unique archive path."));
            }
            candidate = temp_folder.join(format!("{name} ({n}).zip"));
            n += 1;
        }
        Ok(candidate)
    }

    fn clean_segment(segment: &str) -> String {
        let cleaned =
            SharingGuards::strip_unsafe_text(Some(&segment.replace(['\\', '/'], "_")), false, false);
        if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
            return "_".to_string();
        }
        cleaned
    }

    fn is_reparse_or_symlink(meta: &fs::Metadata) -> bool {
        crate::security::SecurityGuards::is_reparse_or_symlink(meta)
    }

    fn folder_top_name(folder: &Path) -> String {
        let raw = folder.to_string_lossy();
        let trimmed = raw.trim_end_matches([':', '\\', '/']);
        let name = match trimmed.rfind(['\\', '/']) {
            Some(pos) => &trimmed[pos + 1..],
            None => trimmed,
        };
        Self::clean_segment(name)
    }

    /// Files inside `folder` without following symlinks or junctions, prefixed with the folder's own name.
    pub fn files_of(folder: &Path) -> io::Result<Vec<(PathBuf, String)>> {
        Self::files_of_with_limits(folder, Self::MAX_DEPTH, Self::MAX_FILES)
    }

    pub(crate) fn files_of_with_limits(
        folder: &Path,
        max_depth: usize,
        max_files: usize,
    ) -> io::Result<Vec<(PathBuf, String)>> {
        if SecurityGuards::is_link(folder) {
            return Err(io::Error::other("Refusing to pack a symlinked folder."));
        }
        if !fs::symlink_metadata(folder).is_ok_and(|m| m.is_dir() && !Self::is_reparse_or_symlink(&m)) {
            return Err(io::Error::other("Folder does not exist or is a link."));
        }
        let top = Self::folder_top_name(folder);
        let mut files = Vec::new();
        let canonical = |path: &Path| {
            let full = normalize_lexical_abs(path).unwrap_or_else(|_| path.to_path_buf());
            let text = full.to_string_lossy().into_owned();
            if cfg!(windows) { text.to_lowercase() } else { text }
        };
        let mut visited = std::collections::HashSet::from([canonical(folder)]);
        let mut pending = vec![(folder.to_path_buf(), top, 0usize)];
        while let Some((dir, prefix, depth)) = pending.pop() {
            let Ok(read_dir) = fs::read_dir(&dir) else {
                continue;
            };
            let mut children: Vec<(String, PathBuf, fs::Metadata)> = Vec::new();
            for entry in read_dir.flatten() {
                let child_path = entry.path();
                let Ok(meta) = fs::symlink_metadata(&child_path) else {
                    continue;
                };
                if Self::is_reparse_or_symlink(&meta) {
                    continue;
                }
                let child_name = entry.file_name().to_string_lossy().into_owned();
                children.push((child_name, child_path, meta));
            }
            children.sort_by_key(|a| a.0.to_lowercase());

            // Collect dirs to push in reverse so LIFO stack visits ascending order, matching DFS.
            let mut subdirs = Vec::new();
            for (child_name, child_path, meta) in children {
                let entry_name = format!("{prefix}/{}", Self::clean_segment(&child_name));
                if meta.is_dir() {
                    if depth + 1 > max_depth {
                        return Err(io::Error::other(format!(
                            "Folder nesting exceeds maximum depth ({max_depth})."
                        )));
                    }
                    if !visited.insert(canonical(&child_path)) {
                        continue; // loop protection
                    }
                    subdirs.push((child_path, entry_name, depth + 1));
                } else if meta.is_file() {
                    if files.len() >= max_files {
                        return Err(io::Error::other(format!(
                            "Folder contains more than {max_files} files."
                        )));
                    }
                    files.push((child_path, entry_name));
                }
            }
            for sub in subdirs.into_iter().rev() {
                pending.push(sub);
            }
        }
        Ok(files)
    }

    /// Packs `folder` into `temp_folder` and returns `(zip_path, skipped_count)`.
    /// Cancelling removes the partial ZIP and returns an `Interrupted` error.
    pub fn pack(
        folder: &Path,
        temp_folder: &Path,
        progress: Option<&mut dyn FnMut(f64)>,
        cancel: Option<&AtomicBool>,
    ) -> io::Result<(PathBuf, usize)> {
        Self::pack_with_limits(
            folder,
            temp_folder,
            progress,
            cancel,
            Self::MAX_DEPTH,
            Self::MAX_FILES,
            Self::MAX_TOTAL_BYTES,
        )
    }

    pub(crate) fn pack_with_limits(
        folder: &Path,
        temp_folder: &Path,
        mut progress: Option<&mut dyn FnMut(f64)>,
        cancel: Option<&AtomicBool>,
        max_depth: usize,
        max_files: usize,
        max_total_bytes: u64,
    ) -> io::Result<(PathBuf, usize)> {
        SecurityGuards::ensure_private_directory(temp_folder)?;
        if SecurityGuards::is_link(folder) {
            return Err(io::Error::other("Refusing to pack a symlinked folder."));
        }
        let zip_path = Self::zip_path_for(folder, temp_folder)?;
        let files = Self::files_of_with_limits(folder, max_depth, max_files)?;
        let total: u64 = files
            .iter()
            .map(|(p, _)| fs::symlink_metadata(p).map(|m| m.len()).unwrap_or(0))
            .sum::<u64>()
            .max(1);
        if total > max_total_bytes {
            return Err(io::Error::other("Folder exceeds maximum packing size."));
        }
        let mut done: u64 = 0;
        let mut skipped: usize = 0;

        let result = (|| -> io::Result<()> {
            let file = SecurityGuards::open_new_private_file(&zip_path)?;
            let mut writer = ZipWriter::new(file);
            let options = SimpleFileOptions::default()
                .compression_method(CompressionMethod::Deflated)
                .compression_level(Some(1));

            if files.is_empty() {
                let top = Self::folder_top_name(folder);
                writer
                    .add_directory(format!("{top}/"), options)
                    .map_err(io::Error::other)?;
            } else {
                let mut buf = vec![0u8; 64 * 1024];
                for (path, entry_name) in &files {
                    if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                        return Err(io::Error::new(
                            io::ErrorKind::Interrupted,
                            "Packing cancelled.",
                        ));
                    }
                    if SecurityGuards::is_link(path) {
                        skipped += 1;
                        continue;
                    }
                    match File::open(path) {
                        Ok(mut input) => {
                            // ZIP64 for a file of 4 GiB or more, or `zip` refuses to write it.
                            let large = input.metadata().is_ok_and(|m| m.len() >= u32::MAX as u64);
                            let file_opts = file_options_with_mtime(options, path).large_file(large);
                            writer
                                .start_file(entry_name, file_opts)
                                .map_err(io::Error::other)?;
                            let mut entry_failed = false;
                            loop {
                                if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                                    return Err(io::Error::new(
                                        io::ErrorKind::Interrupted,
                                        "Packing cancelled.",
                                    ));
                                }
                                match input.read(&mut buf) {
                                    Ok(0) => break,
                                    Ok(n) => {
                                        done += n as u64;
                                        if done > max_total_bytes {
                                            return Err(io::Error::other(
                                                "Folder exceeds maximum packing size.",
                                            ));
                                        }
                                        writer.write_all(&buf[..n])?;
                                    }
                                    Err(_) => {
                                        entry_failed = true;
                                        break;
                                    }
                                }
                            }
                            if entry_failed {
                                skipped += 1;
                            }
                        }
                        Err(_) => {
                            skipped += 1;
                        }
                    }
                    if let Some(cb) = progress.as_deref_mut() {
                        cb((done as f64 / total as f64).min(1.0));
                    }
                }
            }
            let finished = writer.finish().map_err(io::Error::other)?;
            finished.sync_all()?;
            Ok(())
        })();

        if let Err(err) = result {
            let _ = fs::remove_file(&zip_path);
            return Err(err);
        }
        Ok((zip_path, skipped))
    }

    /// Deletes packed ZIPs, strictly scoped to files inside `temp_folder`.
    pub fn forget(zips: &[PathBuf], temp_folder: &Path) {
        let Ok(root) = normalize_lexical_abs(temp_folder) else {
            return;
        };
        for zip in zips {
            let Ok(cand) = normalize_lexical_abs(zip) else {
                continue;
            };
            if is_strict_descendant(&cand, &root) {
                let _ = fs::remove_file(&cand);
            }
        }
    }
}

fn file_options_with_mtime(base: SimpleFileOptions, path: &Path) -> SimpleFileOptions {
    if let Ok(meta) = fs::symlink_metadata(path)
        && let Ok(mtime) = meta.modified()
        && let Ok(ts) = jiff::Timestamp::try_from(mtime)
    {
        let dt = ts.to_zoned(jiff::tz::TimeZone::UTC).datetime();
        if (1980..=2107).contains(&dt.year())
            && let Ok(zdt) = zip::DateTime::from_date_and_time(
                dt.year() as u16,
                dt.month() as u8,
                dt.day() as u8,
                dt.hour() as u8,
                dt.minute() as u8,
                dt.second() as u8,
            )
        {
            return base.last_modified_time(zdt);
        }
    }
    base
}

fn normalize_lexical_abs(path: &Path) -> io::Result<PathBuf> {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    let mut out = PathBuf::new();
    for comp in abs.components() {
        match comp {
            Component::Prefix(p) => out.push(p.as_os_str()),
            Component::RootDir => out.push(Component::RootDir.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(seg) => out.push(seg),
        }
    }
    Ok(out)
}

fn is_strict_descendant(path: &Path, root: &Path) -> bool {
    #[cfg(windows)]
    {
        let p_str = path.to_string_lossy().to_lowercase();
        let mut r_str = root.to_string_lossy().to_lowercase();
        if !r_str.ends_with('\\') && !r_str.ends_with('/') {
            r_str.push(std::path::MAIN_SEPARATOR);
        }
        p_str.starts_with(&r_str) && p_str.len() > r_str.len()
    }
    #[cfg(not(windows))]
    {
        path.starts_with(root) && path != root
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zip::ZipArchive;

    fn make_temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "holm-pack-test-{name}-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn make_folder(root: &Path, name: &str) -> PathBuf {
        let folder = root.join(name);
        fs::create_dir_all(folder.join("sub").join("deeper")).unwrap();
        fs::write(folder.join("a.txt"), b"hello").unwrap();
        fs::write(folder.join("sub").join("b.txt"), b"world").unwrap();
        fs::write(folder.join("sub").join("deeper").join("c.bin"), [1u8, 2, 3]).unwrap();
        folder
    }

    #[test]
    fn packs_folder_under_its_own_name_and_avoids_collisions() {
        let root = make_temp("basic");
        let temp = root.join("temp");
        let folder = make_folder(&root, "Holiday photos");

        let (zip_path, skipped) = FolderPack::pack(&folder, &temp, None, None).unwrap();
        assert_eq!(skipped, 0);
        assert_eq!(zip_path.file_name().unwrap(), "Holiday photos.zip");

        let mut archive = ZipArchive::new(File::open(&zip_path).unwrap()).unwrap();
        let mut names: Vec<String> = (0..archive.len())
            .map(|i| archive.by_index(i).unwrap().name().unwrap().to_string())
            .collect();
        names.sort();
        assert_eq!(
            names,
            vec![
                "Holiday photos/a.txt",
                "Holiday photos/sub/b.txt",
                "Holiday photos/sub/deeper/c.bin",
            ]
        );
        let mut content = String::new();
        archive
            .by_name("Holiday photos/sub/b.txt")
            .unwrap()
            .read_to_string(&mut content)
            .unwrap();
        assert_eq!(content, "world");

        // Duplicate name gets (2).zip
        let one = make_folder(&root, "x/Docs");
        let two = make_folder(&root, "y/Docs");
        let (first, _) = FolderPack::pack(&one, &temp, None, None).unwrap();
        let (second, _) = FolderPack::pack(&two, &temp, None, None).unwrap();
        assert_eq!(first.file_name().unwrap(), "Docs.zip");
        assert_eq!(second.file_name().unwrap(), "Docs (2).zip");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn empty_folder_cancellation_progress_and_forget_safety() {
        let root = make_temp("edge");
        let temp = root.join("temp");
        let empty = root.join("Empty");
        fs::create_dir_all(&empty).unwrap();

        let (zip_empty, _) = FolderPack::pack(&empty, &temp, None, None).unwrap();
        let archive = ZipArchive::new(File::open(&zip_empty).unwrap()).unwrap();
        assert_eq!(archive.len(), 1);
        assert_eq!(archive.name_for_index(0).unwrap().unwrap(), "Empty/");

        // Progress reaches 1.0
        let prog_dir = make_folder(&root, "Progress");
        let mut last = -1.0;
        let (zip_prog, _) =
            FolderPack::pack(&prog_dir, &temp, Some(&mut |p| last = p), None).unwrap();
        assert!((last - 1.0).abs() < 1e-3);

        // Pre-cancelled pack deletes partial zip and leaves temp clean of it
        let cancel_dir = make_folder(&root, "Big");
        let cancel = AtomicBool::new(true);
        let err = FolderPack::pack(&cancel_dir, &temp, None, Some(&cancel)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Interrupted);
        assert!(!temp.join("Big.zip").exists());

        // Forget deletes inside temp only (blocks outside and ../ traversal)
        let outside = root.join("keep.zip");
        fs::write(&outside, b"not ours").unwrap();
        let traversal = temp.join("..").join("keep.zip");
        FolderPack::forget(&[zip_prog.clone(), outside.clone(), traversal], &temp);
        assert!(!zip_prog.exists());
        assert!(outside.exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn skips_symlinks_to_files_and_directories() {
        use std::os::unix::fs::symlink;

        let root = make_temp("symlink");
        let temp = root.join("temp");
        let outside = root.join("outside");
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("secret.txt"), b"secret").unwrap();

        let folder = root.join("Shared");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("ok.txt"), b"ok").unwrap();
        symlink(outside.join("secret.txt"), folder.join("link_file.txt")).unwrap();
        symlink(&outside, folder.join("link_dir")).unwrap();

        let (zip_path, _) = FolderPack::pack(&folder, &temp, None, None).unwrap();
        let archive = ZipArchive::new(File::open(&zip_path).unwrap()).unwrap();
        assert_eq!(archive.len(), 1);
        assert_eq!(archive.name_for_index(0).unwrap().unwrap(), "Shared/ok.txt");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn zip_path_for_handles_win_style_paths() {
        let root = make_temp("winpath");
        assert_eq!(
            FolderPack::zip_path_for(Path::new(r"C:\Users\me\Holiday photos"), &root)
                .unwrap()
                .file_name()
                .unwrap(),
            "Holiday photos.zip"
        );
        assert_eq!(
            FolderPack::zip_path_for(Path::new(r"C:\Users\me\Holiday photos\"), &root)
                .unwrap()
                .file_name()
                .unwrap(),
            "Holiday photos.zip"
        );
        assert_eq!(
            FolderPack::zip_path_for(Path::new(r"E:\"), &root)
                .unwrap()
                .file_name()
                .unwrap(),
            "E.zip"
        );
        let _ = fs::remove_dir_all(&root);
    }

    // C# SharingSecurityHardeningTests.FolderPack_enforces_depth_file_count_and_byte_limits (FolderPack part).
    #[test]
    fn enforces_depth_file_count_and_byte_limits() {
        let root = make_temp("limits");
        let temp = root.join("temp");
        let zips = |temp: &Path| fs::read_dir(temp).unwrap().count();

        let deep = root.join("deep");
        let mut cur = deep.clone();
        for i in 0..6 {
            cur = cur.join(format!("d{i}"));
        }
        fs::create_dir_all(&cur).unwrap();
        fs::write(cur.join("x.txt"), b"hi").unwrap();
        assert!(FolderPack::pack_with_limits(&deep, &temp, None, None, 3, 100, 1024 * 1024).is_err());
        assert_eq!(zips(&temp), 0);

        let many = root.join("many");
        fs::create_dir_all(&many).unwrap();
        for i in 0..5 {
            fs::write(many.join(format!("f{i}.txt")), b"a").unwrap();
        }
        assert!(FolderPack::pack_with_limits(&many, &temp, None, None, 10, 3, 1024 * 1024).is_err());
        assert_eq!(zips(&temp), 0);

        let heavy = root.join("heavy");
        fs::create_dir_all(&heavy).unwrap();
        fs::write(heavy.join("big.bin"), vec![0u8; 2048]).unwrap();
        assert!(FolderPack::pack_with_limits(&heavy, &temp, None, None, 10, 10, 1024).is_err());
        assert_eq!(zips(&temp), 0);

        // The same folders pack under the default limits.
        assert!(FolderPack::pack(&deep, &temp, None, None).is_ok());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn packs_a_file_dated_before_1980() {
        let root = make_temp("pre1980");
        let temp = root.join("temp");
        let folder = make_folder(&root, "Old files");
        let old_file = folder.join("a.txt");
        let pre1980 = std::time::UNIX_EPOCH + std::time::Duration::from_secs(365 * 24 * 3600); // 1971
        let f = File::options().write(true).open(&old_file).unwrap();
        f.set_modified(pre1980).unwrap();
        drop(f);

        let (zip_path, skipped) = FolderPack::pack(&folder, &temp, None, None).unwrap();
        assert_eq!(skipped, 0);
        let mut archive = ZipArchive::new(File::open(&zip_path).unwrap()).unwrap();
        assert!(archive.by_name("Old files/a.txt").is_ok());

        let _ = fs::remove_dir_all(&root);
    }
}
