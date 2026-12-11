use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::security::SecurityGuards;

/// Packs folders dropped onto a Beam target into a temporary ZIP without following symlinks
/// or Windows reparse points.
pub struct FolderPack;

impl FolderPack {
    pub fn temp_folder() -> io::Result<PathBuf> {
        SecurityGuards::get_private_temp_directory("Beam")
    }

    /// `"Holiday photos.zip"` for `C:\...\Holiday photos`, `"E.zip"` for a drive; `"(2)"` and on if taken.
    pub fn zip_path_for(folder: &Path, temp_folder: &Path) -> PathBuf {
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
        if name.is_empty() {
            name = "Folder".to_string();
        }

        let mut candidate = temp_folder.join(format!("{name}.zip"));
        let mut n = 2usize;
        while candidate.exists() {
            candidate = temp_folder.join(format!("{name} ({n}).zip"));
            n += 1;
        }
        candidate
    }

    fn is_reparse_or_symlink(meta: &fs::Metadata) -> bool {
        if meta.file_type().is_symlink() {
            return true;
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
            if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
                return true;
            }
        }
        false
    }

    fn folder_top_name(folder: &Path) -> String {
        let raw = folder.to_string_lossy();
        let trimmed = raw.trim_end_matches([':', '\\', '/']);
        let name = match trimmed.rfind(['\\', '/']) {
            Some(pos) => &trimmed[pos + 1..],
            None => trimmed,
        };
        if name.is_empty() {
            "Folder".to_string()
        } else {
            name.to_string()
        }
    }

    /// Files inside `folder` without following symlinks or junctions, prefixed with the folder's own name.
    pub fn files_of(folder: &Path) -> Vec<(PathBuf, String)> {
        let top = Self::folder_top_name(folder);
        let mut files = Vec::new();
        if let Ok(meta) = fs::symlink_metadata(folder)
            && Self::is_reparse_or_symlink(&meta)
        {
            return files;
        }
        let mut pending = vec![(folder.to_path_buf(), top)];
        while let Some((dir, prefix)) = pending.pop() {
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
                let entry_name = format!("{prefix}/{child_name}");
                if meta.is_dir() {
                    subdirs.push((child_path, entry_name));
                } else if meta.is_file() {
                    files.push((child_path, entry_name));
                }
            }
            for sub in subdirs.into_iter().rev() {
                pending.push(sub);
            }
        }
        files
    }

    /// Packs `folder` into `temp_folder` and returns `(zip_path, skipped_count)`.
    /// Cancelling removes the partial ZIP and returns an `Interrupted` error.
    pub fn pack(
        folder: &Path,
        temp_folder: &Path,
        mut progress: Option<&mut dyn FnMut(f64)>,
        cancel: Option<&AtomicBool>,
    ) -> io::Result<(PathBuf, usize)> {
        SecurityGuards::ensure_private_directory(temp_folder)?;
        let zip_path = Self::zip_path_for(folder, temp_folder);
        let files = Self::files_of(folder);
        let total: u64 = files
            .iter()
            .map(|(p, _)| fs::symlink_metadata(p).map(|m| m.len()).unwrap_or(0))
            .sum::<u64>()
            .max(1);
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
                    match File::open(path) {
                        Ok(mut input) => {
                            let file_opts = file_options_with_mtime(options, path);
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
                                        writer.write_all(&buf[..n])?;
                                        done += n as u64;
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
        let mut p_str = path.to_string_lossy().to_lowercase();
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
                .file_name()
                .unwrap(),
            "Holiday photos.zip"
        );
        assert_eq!(
            FolderPack::zip_path_for(Path::new(r"C:\Users\me\Holiday photos\"), &root)
                .file_name()
                .unwrap(),
            "Holiday photos.zip"
        );
        assert_eq!(
            FolderPack::zip_path_for(Path::new(r"E:\"), &root)
                .file_name()
                .unwrap(),
            "E.zip"
        );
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
