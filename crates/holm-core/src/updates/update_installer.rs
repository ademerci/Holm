use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::security::SecurityGuards;
use crate::updates::pe_check::{self, VersionTuple};
use crate::updates::update_service::UpdateError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct InstallPlan {
    pub target_path: String,
    pub source_path: String,
    pub target_hash: String,
    pub source_hash: String,
    pub expected_version: String,
    pub pending_path: String,
    pub backup_path: String,
    pub failed_path: String,
    pub parent_id: u32,
    pub parent_start_ticks: i64,
    pub work_directory: String,
    pub download_cleanup_root: Option<String>,
    pub show_errors: bool,
    pub exit_timeout_seconds: i32,
    pub startup_grace_seconds: i32,
    #[serde(default)]
    pub ready_path: String,
    #[serde(default)]
    pub cancel_path: String,
    #[serde(default)]
    pub error_path: String,
}

impl InstallPlan {
    /// Recomputes `ready_path`, `cancel_path`, and `error_path` from `work_directory`.
    pub fn sync_work_paths(&mut self) {
        let work = Path::new(&self.work_directory);
        self.ready_path = work.join("ready").to_string_lossy().into_owned();
        self.cancel_path = work.join("cancel").to_string_lossy().into_owned();
        self.error_path = work.join("error.txt").to_string_lossy().into_owned();
    }

    /// Updates `work_directory` and keeps `ready_path`, `cancel_path`, and `error_path` in sync.
    pub fn set_work_directory(&mut self, work_directory: &Path) {
        self.work_directory = work_directory.to_string_lossy().into_owned();
        self.sync_work_paths();
    }
}

/// Stages and executes safe self-replacement of the Windows single-file executable.
pub struct UpdateInstaller;

impl UpdateInstaller {
    pub fn unavailable_reason() -> Option<&'static str> {
        #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
        {
            let exe = std::env::current_exe().ok();
            let is_exe = exe
                .as_ref()
                .and_then(|p| p.extension())
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("exe"));
            if !is_exe {
                return Some("Run the published Holm executable to install updates automatically.");
            }
            let ps = Self::powershell_path();
            if !ps.exists() {
                return Some(
                    "Windows PowerShell is unavailable. Download the update from the release page.",
                );
            }
            None
        }
        #[cfg(not(all(target_os = "windows", target_arch = "x86_64")))]
        {
            Some("Automatic updates are available for the Windows x64 version.")
        }
    }

    pub fn powershell_path() -> PathBuf {
        let sys_root = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        sys_root
            .join("System32")
            .join("WindowsPowerShell")
            .join("v1.0")
            .join("powershell.exe")
    }

    pub fn hash_file(path: &Path) -> io::Result<String> {
        let mut f = File::open(path)?;
        let mut hasher = Sha256::new();
        let mut buf = [0u8; 64 * 1024];
        loop {
            let n = f.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
        Ok(hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect())
    }

    pub fn executable_version(path: &Path) -> Result<VersionTuple, UpdateError> {
        let info = pe_check::inspect_pe_bytes(&fs::read(path)?)?;
        Ok(info.file_version)
    }

    /// Only returns `Some(root)` when `source` matches the exact generated download layout
    /// `<temp_dir>/Holm-update-<32hex>/<32hex>/Holm.exe`.
    pub fn download_cleanup_root(source: &Path) -> Option<PathBuf> {
        Self::download_cleanup_root_in(source, &std::env::temp_dir())
    }

    pub fn download_cleanup_root_in(source: &Path, temp_dir: &Path) -> Option<PathBuf> {
        if source.as_os_str().is_empty() || temp_dir.as_os_str().is_empty() {
            return None;
        }
        let source = normalize_lexical_abs(source).ok()?;
        let temp_dir = normalize_lexical_abs(temp_dir).ok()?;
        let file_name = source.file_name()?.to_str()?;
        if !file_name.eq_ignore_ascii_case("Holm.exe") {
            return None;
        }
        let op_dir = source.parent()?;
        let op_name = op_dir.file_name()?.to_str()?;
        if !is_32_hex(op_name) {
            return None;
        }
        let root = op_dir.parent()?;
        let root_name = root.file_name()?.to_str()?;
        let rest = root_name.strip_prefix("Holm-update-")?;
        if !is_32_hex(rest) {
            return None;
        }
        let parent = root.parent()?;
        if paths_equal(parent, &temp_dir) {
            Some(root.to_path_buf())
        } else {
            None
        }
    }

    pub fn create_plan(
        target: &Path,
        staged_executable: &Path,
        expected_version: &VersionTuple,
        parent_id: u32,
        parent_start_ticks: i64,
        work_directory: &Path,
        show_errors: bool,
    ) -> Result<InstallPlan, UpdateError> {
        if target.as_os_str().is_empty() || staged_executable.as_os_str().is_empty() {
            return Err(UpdateError::Io(io::Error::new(
                io::ErrorKind::NotFound,
                "The app or downloaded update is missing.",
            )));
        }
        let target = normalize_lexical_abs(target)?;
        let staged_executable = normalize_lexical_abs(staged_executable)?;
        let work_directory = normalize_lexical_abs(work_directory)?;

        if paths_equal(&target, &staged_executable) {
            return Err(UpdateError::InvalidData(
                "The downloaded update must be separate from the running app.".to_string(),
            ));
        }
        let target_meta = fs::symlink_metadata(&target).map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    "The app or downloaded update is missing.",
                )
            } else {
                e
            }
        })?;
        let source_meta = fs::symlink_metadata(&staged_executable).map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    "The app or downloaded update is missing.",
                )
            } else {
                e
            }
        })?;

        if is_symlink_or_reparse(&target_meta) || is_symlink_or_reparse(&source_meta) {
            return Err(UpdateError::InvalidData(
                "Automatic updates cannot replace a linked executable.".to_string(),
            ));
        }

        let actual_ver = Self::executable_version(&staged_executable)?;
        if actual_ver != *expected_version {
            return Err(UpdateError::InvalidData(
                "The downloaded executable does not match the release version.".to_string(),
            ));
        }

        let directory = target.parent().ok_or_else(|| {
            UpdateError::Io(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Target path has no parent directory.",
            ))
        })?;
        if SecurityGuards::is_link(directory) {
            return Err(UpdateError::InvalidData(
                "Automatic updates cannot replace an executable inside a linked directory."
                    .to_string(),
            ));
        }

        let probe = directory.join(format!(".winnotch-write-{:032x}", rand::random::<u128>()));
        let probe_res = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&probe);
        match probe_res {
            Ok(f) => {
                drop(f);
                let _ = fs::remove_file(&probe);
            }
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                return Err(UpdateError::Io(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "Holm cannot update this folder. Move the app to a folder you can write to, then try again.",
                )));
            }
            Err(e) => return Err(UpdateError::Io(e)),
        }

        let suffix = format!("{:032x}", rand::random::<u128>());
        let mut plan = InstallPlan {
            target_path: target.to_string_lossy().into_owned(),
            source_path: staged_executable.to_string_lossy().into_owned(),
            target_hash: Self::hash_file(&target)?,
            source_hash: Self::hash_file(&staged_executable)?,
            expected_version: expected_version.to_string(),
            pending_path: directory
                .join(format!(".winnotch-update-{suffix}.tmp"))
                .to_string_lossy()
                .into_owned(),
            backup_path: directory
                .join(format!(".winnotch-previous-{suffix}.exe"))
                .to_string_lossy()
                .into_owned(),
            failed_path: directory
                .join(format!(".winnotch-failed-{suffix}.exe"))
                .to_string_lossy()
                .into_owned(),
            parent_id,
            parent_start_ticks,
            work_directory: work_directory.to_string_lossy().into_owned(),
            download_cleanup_root: Self::download_cleanup_root(&staged_executable)
                .map(|p| p.to_string_lossy().into_owned()),
            show_errors,
            exit_timeout_seconds: 90,
            startup_grace_seconds: 5,
            ready_path: String::new(),
            cancel_path: String::new(),
            error_path: String::new(),
        };
        plan.sync_work_paths();
        Ok(plan)
    }

    #[cfg(windows)]
    pub async fn begin_install_async(
        staged_executable: &Path,
        expected_version: &VersionTuple,
        current_version: &VersionTuple,
    ) -> Result<(), UpdateError> {
        use base64::Engine as _;
        if let Some(reason) = Self::unavailable_reason() {
            return Err(UpdateError::InvalidData(reason.to_string()));
        }
        if expected_version <= current_version {
            return Err(UpdateError::InvalidData(
                "The update must be newer than the running version.".to_string(),
            ));
        }
        let target = std::env::current_exe()?;
        let work = SecurityGuards::get_private_temp_directory("Updates")?
            .join(format!("{:032x}", rand::random::<u128>()));
        SecurityGuards::ensure_private_directory(&work)?;
        let parent_id = std::process::id();
        let parent_ticks = windows_process_start_ticks().unwrap_or(0);
        let mut plan = match Self::create_plan(
            &target,
            staged_executable,
            expected_version,
            parent_id,
            parent_ticks,
            &work,
            true,
        ) {
            Ok(p) => p,
            Err(e) => {
                let _ = fs::remove_dir(&work);
                return Err(e);
            }
        };
        plan.sync_work_paths();

        SecurityGuards::ensure_private_directory(Path::new(&plan.work_directory))?;
        let script_path = Path::new(&plan.work_directory).join("install.ps1");
        {
            use std::io::Write as _;
            let mut script = SecurityGuards::open_new_private_file(&script_path)?;
            script.write_all(Self::HELPER_SCRIPT.as_bytes())?;
        }
        let json = serde_json::to_vec(&plan)
            .map_err(|e| UpdateError::InvalidData(e.to_string()))?;
        let payload = base64::engine::general_purpose::STANDARD.encode(json);

        let mut child = std::process::Command::new(Self::powershell_path())
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-WindowStyle",
                "Hidden",
                "-File",
            ])
            .arg(&script_path)
            .args(["-PlanBase64", &payload])
            .current_dir(&work)
            .spawn()
            .inspect_err(|_| {
                let _ = fs::remove_file(&script_path);
                let _ = fs::remove_dir(&work);
            })?;

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while std::time::Instant::now() < deadline {
            if Path::new(&plan.error_path).exists() {
                let msg = fs::read_to_string(&plan.error_path).unwrap_or_default();
                return Err(UpdateError::Io(io::Error::other(msg)));
            }
            if Path::new(&plan.ready_path).exists() {
                return Ok(());
            }
            if let Ok(Some(_)) = child.try_wait() {
                return Err(UpdateError::Io(io::Error::other(
                    "The update helper stopped before it was ready. Holm is still running.",
                )));
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        let _ = fs::write(&plan.cancel_path, "cancel");
        Err(UpdateError::Io(io::Error::other(
            "The update helper did not become ready in time. Holm is still running.",
        )))
    }

    pub const HELPER_SCRIPT: &'static str = r#"param([Parameter(Mandatory=$true)][string]$PlanBase64)
$ErrorActionPreference = 'Stop'
$plan = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($PlanBase64)) | ConvertFrom-Json
$replaced = $false
$pendingCreated = $false
$ready = $false
$success = $false

function Assert-FileHash([string]$path, [string]$expected) {
    if (-not [IO.File]::Exists($path)) {
        throw 'An update file changed unexpectedly. Nothing else will be replaced.'
    }
    $stream = [IO.File]::OpenRead($path)
    $sha = [Security.Cryptography.SHA256]::Create()
    try { $hash = [BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-', '') }
    finally { $sha.Dispose(); $stream.Dispose() }
    if ($hash -ne $expected) { throw 'An update file changed unexpectedly. Nothing else will be replaced.' }
}
function Parent-IsRunning {
    try { $parent = [Diagnostics.Process]::GetProcessById([int]$plan.ParentId) } catch { return $false }
    try { return -not $parent.HasExited -and $parent.StartTime.ToUniversalTime().Ticks -eq [long]$plan.ParentStartTicks }
    finally { $parent.Dispose() }
}
function Check-Cancel {
    if ([IO.File]::Exists($plan.CancelPath)) { throw 'The update was cancelled. The original app was kept.' }
}
function Assert-NotLink([string]$path) {
    if ([IO.File]::Exists($path) -or [IO.Directory]::Exists($path)) {
        if (([IO.File]::GetAttributes($path) -band [IO.FileAttributes]::ReparsePoint) -ne 0) {
            throw 'The update paths are not safe to use.'
        }
    }
}
function Start-App {
    $start = New-Object Diagnostics.ProcessStartInfo
    $start.FileName = $plan.TargetPath
    $start.WorkingDirectory = [IO.Path]::GetDirectoryName($plan.TargetPath)
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    return [Diagnostics.Process]::Start($start)
}
try {
    $targetDirectory = [IO.Path]::GetDirectoryName([IO.Path]::GetFullPath($plan.TargetPath))
    Assert-NotLink $targetDirectory
    Assert-NotLink $plan.TargetPath
    Assert-NotLink $plan.SourcePath
    foreach ($path in @($plan.PendingPath, $plan.BackupPath, $plan.FailedPath)) {
        Assert-NotLink $path
        if ([IO.Path]::GetDirectoryName([IO.Path]::GetFullPath($path)) -ne $targetDirectory -or [IO.File]::Exists($path)) {
            throw 'The update paths are not safe to use.'
        }
    }
    if (-not (Parent-IsRunning)) { throw 'Holm closed before the update was ready.' }
    Check-Cancel
    Assert-FileHash $plan.TargetPath $plan.TargetHash
    Assert-FileHash $plan.SourcePath $plan.SourceHash
    $info = [Diagnostics.FileVersionInfo]::GetVersionInfo($plan.SourcePath)
    $actualVersion = '{0}.{1}.{2}.{3}' -f $info.FileMajorPart, $info.FileMinorPart, $info.FileBuildPart, $info.FilePrivatePart
    if ($actualVersion -ne $plan.ExpectedVersion) { throw 'The downloaded executable has the wrong version.' }
    $sourceStream = [IO.File]::OpenRead($plan.SourcePath)
    $pendingStream = $null
    try {
        $pendingStream = [IO.File]::Open($plan.PendingPath, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write, [IO.FileShare]::None)
        $pendingCreated = $true
        $sourceStream.CopyTo($pendingStream)
        $pendingStream.Flush($true)
    } finally {
        if ($null -ne $pendingStream) { $pendingStream.Dispose() }
        $sourceStream.Dispose()
    }
    Assert-FileHash $plan.PendingPath $plan.SourceHash
    Check-Cancel
    [IO.File]::WriteAllText($plan.ReadyPath, 'ready')
    $ready = $true

    $wait = [Diagnostics.Stopwatch]::StartNew()
    while (Parent-IsRunning) {
        Check-Cancel
        if ($wait.Elapsed.TotalSeconds -ge $plan.ExitTimeoutSeconds) { throw 'Holm did not close in time. The original app was kept.' }
        Start-Sleep -Milliseconds 100
    }
    Check-Cancel
    Assert-FileHash $plan.TargetPath $plan.TargetHash
    Assert-FileHash $plan.PendingPath $plan.SourceHash
    $retry = [Diagnostics.Stopwatch]::StartNew()
    while (-not $replaced) {
        Check-Cancel
        Assert-NotLink $targetDirectory
        Assert-NotLink $plan.TargetPath
        Assert-NotLink $plan.PendingPath
        Assert-NotLink $plan.BackupPath
        try {
            [IO.File]::Replace($plan.PendingPath, $plan.TargetPath, $plan.BackupPath, $true)
            $replaced = $true
        } catch [IO.IOException] {
            if ($retry.Elapsed.TotalSeconds -ge 10) { throw }
            Start-Sleep -Milliseconds 250
            Assert-FileHash $plan.TargetPath $plan.TargetHash
        }
    }
    Assert-FileHash $plan.TargetPath $plan.SourceHash
    $newApp = Start-App
    if ($null -eq $newApp) { throw 'The new version could not be started.' }
    try {
        if ($newApp.WaitForExit([int]($plan.StartupGraceSeconds * 1000))) { throw 'The new version closed during startup.' }
    } finally { $newApp.Dispose() }
    $success = $true
    try { [IO.File]::Delete($plan.BackupPath) } catch { }
} catch {
    $message = $_.Exception.Message
    if ($replaced -and [IO.File]::Exists($plan.BackupPath)) {
        try {
            Assert-NotLink $plan.TargetPath
            Assert-NotLink $plan.BackupPath
            Assert-NotLink $plan.FailedPath
            [IO.File]::Replace($plan.BackupPath, $plan.TargetPath, $plan.FailedPath, $true)
            $replaced = $false
            $message += ' The previous version was restored.'
            try {
                $oldApp = Start-App
                if ($null -ne $oldApp) { $oldApp.Dispose() }
            } catch { $message += ' Please start Holm again from its usual location.' }
            try { [IO.File]::Delete($plan.FailedPath) } catch { }
        } catch {
            $message += ' The previous version is available at: ' + $plan.BackupPath
        }
    } elseif ($ready -and -not (Parent-IsRunning) -and [IO.File]::Exists($plan.TargetPath)) {
        try {
            Assert-FileHash $plan.TargetPath $plan.TargetHash
            $oldApp = Start-App
            if ($null -ne $oldApp) { $oldApp.Dispose() }
        } catch { }
    }
    try { [IO.File]::WriteAllText($plan.ErrorPath, $message) } catch { }
    if ($plan.ShowErrors -and $ready -and -not (Parent-IsRunning)) {
        try {
            Add-Type -AssemblyName PresentationFramework
            [void][Windows.MessageBox]::Show($message, 'Holm update', 'OK', 'Error')
        } catch { }
    }
} finally {
    if ($pendingCreated -and -not $replaced -and [IO.File]::Exists($plan.PendingPath)) {
        try { [IO.File]::Delete($plan.PendingPath) } catch { }
    }
    if ($plan.DownloadCleanupRoot) {
        try {
            $sourceDirectory = [IO.Path]::GetDirectoryName([IO.Path]::GetFullPath($plan.SourcePath))
            $cleanupRoot = [IO.Path]::GetFullPath($plan.DownloadCleanupRoot)
            $tempRoot = [IO.Path]::GetFullPath([IO.Path]::GetTempPath()).TrimEnd([IO.Path]::DirectorySeparatorChar)
            if ([IO.Path]::GetDirectoryName($sourceDirectory) -eq $cleanupRoot -and
                [IO.Path]::GetDirectoryName($cleanupRoot) -eq $tempRoot -and
                [IO.Path]::GetFileName($cleanupRoot) -cmatch '^Holm-update-[0-9a-f]{32}$' -and
                [IO.Path]::GetFileName($sourceDirectory) -cmatch '^[0-9a-f]{32}$' -and
                [IO.Path]::GetFileName($plan.SourcePath) -eq 'Holm.exe') {
                Assert-FileHash $plan.SourcePath $plan.SourceHash
                [IO.File]::Delete($plan.SourcePath)
                try { [IO.Directory]::Delete($sourceDirectory, $false) } catch { }
                try { [IO.Directory]::Delete($cleanupRoot, $false) } catch { }
            }
        } catch { }
    }
    if ($success) {
        foreach ($name in @('ready', 'cancel', 'install.ps1')) {
            try { [IO.File]::Delete([IO.Path]::Combine($plan.WorkDirectory, $name)) } catch { }
        }
        try { [IO.Directory]::Delete($plan.WorkDirectory, $false) } catch { }
    }
}"#;
}

const DOTNET_FILETIME_OFFSET_100NS: i64 = 504_911_232_000_000_000;

/// Converts a Windows `FILETIME` (100-nanosecond intervals since 1601-01-01 UTC)
/// to .NET `DateTime.Ticks` (100-nanosecond intervals since 0001-01-01 UTC).
pub fn filetime_to_dotnet_ticks(filetime_100ns: u64) -> i64 {
    i64::try_from(filetime_100ns)
        .map_or(i64::MAX, |v| v.saturating_add(DOTNET_FILETIME_OFFSET_100NS))
}

#[cfg(windows)]
fn windows_process_start_ticks() -> Option<i64> {
    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct FileTime {
        dw_low_date_time: u32,
        dw_high_date_time: u32,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut core::ffi::c_void;
        fn GetProcessTimes(
            h_process: *mut core::ffi::c_void,
            lp_creation_time: *mut FileTime,
            lp_exit_time: *mut FileTime,
            lp_kernel_time: *mut FileTime,
            lp_user_time: *mut FileTime,
        ) -> i32;
    }

    let mut creation = FileTime::default();
    let mut exit = FileTime::default();
    let mut kernel = FileTime::default();
    let mut user = FileTime::default();
    // SAFETY: `GetCurrentProcess` returns a pseudo-handle to the current process, and all four
    // `FILETIME` out-pointers point to initialized stack variables.
    let ok = unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut creation,
            &mut exit,
            &mut kernel,
            &mut user,
        )
    };
    if ok == 0 {
        return None;
    }
    let ft_100ns =
        ((creation.dw_high_date_time as u64) << 32) | (creation.dw_low_date_time as u64);
    Some(filetime_to_dotnet_ticks(ft_100ns))
}

fn is_32_hex(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn is_symlink_or_reparse(meta: &fs::Metadata) -> bool {
    crate::security::SecurityGuards::is_reparse_or_symlink(meta)
}

fn normalize_lexical_abs(path: &Path) -> io::Result<PathBuf> {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    let mut out = PathBuf::new();
    let mut has_root = false;
    let mut normal_depth = 0usize;
    for comp in abs.components() {
        match comp {
            Component::Prefix(p) => out.push(p.as_os_str()),
            Component::RootDir => {
                out.push(Component::RootDir.as_os_str());
                has_root = true;
            }
            Component::CurDir => {}
            Component::ParentDir => {
                if normal_depth > 0 {
                    out.pop();
                    normal_depth -= 1;
                } else if !has_root {
                    out.push(Component::ParentDir.as_os_str());
                }
            }
            Component::Normal(seg) => {
                out.push(seg);
                normal_depth += 1;
            }
        }
    }
    Ok(out)
}

fn paths_equal(a: &Path, b: &Path) -> bool {
    let na = normalize_lexical_abs(a).unwrap_or_else(|_| a.to_path_buf());
    let nb = normalize_lexical_abs(b).unwrap_or_else(|_| b.to_path_buf());
    #[cfg(windows)]
    {
        na.to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .eq_ignore_ascii_case(nb.to_string_lossy().trim_end_matches(['\\', '/']))
    }
    #[cfg(not(windows))]
    {
        na == nb
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::updates::pe_check::test_helpers::build_synthetic_pe;

    #[test]
    fn filetime_to_dotnet_ticks_converts_unix_epoch_and_later_timestamp() {
        // 1970-01-01T00:00:00Z
        assert_eq!(
            filetime_to_dotnet_ticks(116_444_736_000_000_000),
            621_355_968_000_000_000
        );
        // 2026-11-29T20:00:00Z (1_795_982_400 seconds after Unix epoch)
        let ts: jiff::Timestamp = "2026-11-29T20:00:00Z".parse().unwrap();
        assert_eq!(ts.as_second(), 1_795_982_400);
        let ft = 116_444_736_000_000_000u64 + (ts.as_second() as u64) * 10_000_000;
        assert_eq!(ft, 134_404_560_000_000_000);
        assert_eq!(filetime_to_dotnet_ticks(ft), 639_315_792_000_000_000);
    }

    #[test]
    fn unavailable_reason_on_linux_and_cleanup_root_validation() {
        #[cfg(not(all(target_os = "windows", target_arch = "x86_64")))]
        assert_eq!(
            UpdateInstaller::unavailable_reason(),
            Some("Automatic updates are available for the Windows x64 version.")
        );

        let tmp = std::env::temp_dir();
        let good = tmp
            .join("Holm-update-0123456789abcdef0123456789abcdef")
            .join("fedcba9876543210fedcba9876543210")
            .join("Holm.exe");
        assert_eq!(
            UpdateInstaller::download_cleanup_root(&good),
            Some(
                normalize_lexical_abs(&tmp)
                    .unwrap()
                    .join("Holm-update-0123456789abcdef0123456789abcdef")
            )
        );

        // Lexical `..` staying inside the generated layout normalizes cleanly
        let dotdot_inside = tmp
            .join("Holm-update-0123456789abcdef0123456789abcdef")
            .join("fedcba9876543210fedcba9876543210")
            .join("..")
            .join("fedcba9876543210fedcba9876543210")
            .join("Holm.exe");
        assert_eq!(
            UpdateInstaller::download_cleanup_root_in(&dotdot_inside, &tmp),
            Some(
                normalize_lexical_abs(&tmp)
                    .unwrap()
                    .join("Holm-update-0123456789abcdef0123456789abcdef")
            )
        );

        // `temp_dir` with `..` also normalizes safely
        let temp_with_dotdot = tmp.join("sub").join("..");
        assert_eq!(
            UpdateInstaller::download_cleanup_root_in(&good, &temp_with_dotdot),
            Some(
                normalize_lexical_abs(&tmp)
                    .unwrap()
                    .join("Holm-update-0123456789abcdef0123456789abcdef")
            )
        );

        // Escaping `..` outside temp_dir or generated root is rejected
        let escaped = tmp
            .join("Holm-update-0123456789abcdef0123456789abcdef")
            .join("fedcba9876543210fedcba9876543210")
            .join("..")
            .join("..")
            .join("outside")
            .join("Holm.exe");
        assert_eq!(UpdateInstaller::download_cleanup_root_in(&escaped, &tmp), None);

        // Non-matching paths return None
        let bad1 = tmp
            .join("Holm-update-important")
            .join("fedcba9876543210fedcba9876543210")
            .join("Holm.exe");
        assert_eq!(UpdateInstaller::download_cleanup_root(&bad1), None);

        let bad2 = tmp
            .join("Holm-update-0123456789abcdef0123456789abcdef")
            .join("user files")
            .join("Holm.exe");
        assert_eq!(UpdateInstaller::download_cleanup_root(&bad2), None);
    }

    #[test]
    fn create_plan_validates_version_self_reparse_and_permissions() {
        let dir = std::env::temp_dir().join(format!(
            "holm-inst-test-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        let app_dir = dir.join("app");
        let work_dir = dir.join("work");
        fs::create_dir_all(&app_dir).unwrap();
        fs::create_dir_all(&work_dir).unwrap();

        let v1 = VersionTuple::new(2, 4, 2, 0);
        let v2 = VersionTuple::new(2, 5, 0, 0);
        let target = app_dir.join("Holm.exe");
        let staged_root = std::env::temp_dir()
            .join(format!("Holm-update-{:032x}", rand::random::<u128>()));
        let staged_op = staged_root.join(format!("{:032x}", rand::random::<u128>()));
        fs::create_dir_all(&staged_op).unwrap();
        let staged = staged_op.join("Holm.exe");

        fs::write(&target, build_synthetic_pe(0x8664, 0x0022, 0x020B, 2, v1, "Holm")).unwrap();
        fs::write(&staged, build_synthetic_pe(0x8664, 0x0022, 0x020B, 2, v2, "Holm")).unwrap();

        let plan = UpdateInstaller::create_plan(
            &target,
            &staged,
            &v2,
            std::process::id(),
            12345,
            &work_dir,
            false,
        )
        .unwrap();
        assert_eq!(plan.expected_version, "2.5.0.0");
        assert_eq!(plan.target_hash, UpdateInstaller::hash_file(&target).unwrap());
        assert_eq!(plan.source_hash, UpdateInstaller::hash_file(&staged).unwrap());
        assert_eq!(
            plan.download_cleanup_root.as_deref(),
            Some(
                normalize_lexical_abs(&staged_root)
                    .unwrap()
                    .to_string_lossy()
                    .as_ref()
            )
        );

        // Version mismatch
        assert!(matches!(
            UpdateInstaller::create_plan(
                &target,
                &staged,
                &VersionTuple::new(99, 0, 0, 0),
                1,
                1,
                &work_dir,
                false
            ),
            Err(UpdateError::InvalidData(_))
        ));

        // Self-overwrite rejected (direct and via `..` lexical alias)
        assert!(matches!(
            UpdateInstaller::create_plan(&target, &target, &v1, 1, 1, &work_dir, false),
            Err(UpdateError::InvalidData(_))
        ));
        let target_alias = app_dir.join("..").join("app").join("Holm.exe");
        assert!(matches!(
            UpdateInstaller::create_plan(&target, &target_alias, &v1, 1, 1, &work_dir, false),
            Err(UpdateError::InvalidData(_))
        ));

        // Paths stored in InstallPlan are lexically normalized (no `..`)
        let work_alias = dir.join("app").join("..").join("work");
        let staged_alias = staged_op.join("..").join(staged_op.file_name().unwrap()).join("Holm.exe");
        let norm_plan = UpdateInstaller::create_plan(
            &target,
            &staged_alias,
            &v2,
            1,
            1,
            &work_alias,
            false,
        )
        .unwrap();
        assert!(!norm_plan.source_path.contains(".."));
        assert!(!norm_plan.work_directory.contains(".."));
        assert_eq!(
            norm_plan.work_directory,
            normalize_lexical_abs(&work_dir).unwrap().to_string_lossy()
        );

        // Missing target / missing source returns NotFound
        let missing = dir.join("missing.exe");
        assert!(matches!(
            UpdateInstaller::create_plan(&missing, &staged, &v2, 1, 1, &work_dir, false),
            Err(UpdateError::Io(e)) if e.kind() == io::ErrorKind::NotFound
        ));
        assert!(matches!(
            UpdateInstaller::create_plan(&target, &missing, &v2, 1, 1, &work_dir, false),
            Err(UpdateError::Io(e)) if e.kind() == io::ErrorKind::NotFound
        ));

        // Symlink rejected
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let link_target = dir.join("link.exe");
            symlink(&target, &link_target).unwrap();
            assert!(matches!(
                UpdateInstaller::create_plan(&link_target, &staged, &v2, 1, 1, &work_dir, false),
                Err(UpdateError::InvalidData(_))
            ));
        }

        // Unwritable target directory (0555) returns PermissionDenied and leaves zero .winnotch-* files
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let ro_dir = dir.join("readonly_app");
            fs::create_dir_all(&ro_dir).unwrap();
            let ro_target = ro_dir.join("Holm.exe");
            fs::copy(&target, &ro_target).unwrap();
            fs::set_permissions(&ro_dir, fs::Permissions::from_mode(0o555)).unwrap();
            let res = UpdateInstaller::create_plan(&ro_target, &staged, &v2, 1, 1, &work_dir, false);
            assert!(
                matches!(res, Err(UpdateError::Io(ref e)) if e.kind() == io::ErrorKind::PermissionDenied),
                "expected PermissionDenied, got {res:?}"
            );
            let leftover: Vec<_> = fs::read_dir(&ro_dir)
                .unwrap()
                .filter_map(|e| e.ok())
                .filter(|e| e.file_name().to_string_lossy().starts_with(".winnotch-"))
                .collect();
            assert!(leftover.is_empty());
            fs::set_permissions(&ro_dir, fs::Permissions::from_mode(0o755)).unwrap();
        }

        // Zero .winnotch-* probe files left behind
        let leftover_probes: Vec<_> = fs::read_dir(&app_dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().starts_with(".winnotch-"))
            .collect();
        assert!(leftover_probes.is_empty());

        let _ = fs::remove_dir_all(&staged_root);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn install_plan_serializes_every_property_referenced_by_helper_script() {
        use std::collections::BTreeSet;

        let dir = std::env::temp_dir().join(format!(
            "holm-plan-json-test-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        let app_dir = dir.join("app");
        let work_dir = dir.join("work");
        fs::create_dir_all(&app_dir).unwrap();
        fs::create_dir_all(&work_dir).unwrap();

        let v1 = VersionTuple::new(2, 4, 2, 0);
        let v2 = VersionTuple::new(2, 5, 0, 0);
        let target = app_dir.join("Holm.exe");
        let staged_root = std::env::temp_dir()
            .join(format!("Holm-update-{:032x}", rand::random::<u128>()));
        let staged_op = staged_root.join(format!("{:032x}", rand::random::<u128>()));
        fs::create_dir_all(&staged_op).unwrap();
        let staged = staged_op.join("Holm.exe");
        fs::write(&target, build_synthetic_pe(0x8664, 0x0022, 0x020B, 2, v1, "Holm")).unwrap();
        fs::write(&staged, build_synthetic_pe(0x8664, 0x0022, 0x020B, 2, v2, "Holm")).unwrap();

        let mut plan = UpdateInstaller::create_plan(
            &target,
            &staged,
            &v2,
            std::process::id(),
            12345,
            &work_dir,
            true,
        )
        .unwrap();

        let serialized = serde_json::to_value(&plan).unwrap();
        let obj = serialized.as_object().unwrap();

        // Extract every `$plan.<Prop>` reference in HELPER_SCRIPT and verify it exists in JSON.
        let mut referenced = BTreeSet::new();
        let bytes = UpdateInstaller::HELPER_SCRIPT.as_bytes();
        let needle = b"$plan.";
        let mut i = 0;
        while i + needle.len() < bytes.len() {
            if &bytes[i..i + needle.len()] == needle {
                let start = i + needle.len();
                let mut end = start;
                while end < bytes.len()
                    && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_')
                {
                    end += 1;
                }
                if end > start {
                    referenced.insert(
                        std::str::from_utf8(&bytes[start..end])
                            .unwrap()
                            .to_string(),
                    );
                }
                i = end;
            } else {
                i += 1;
            }
        }

        assert!(referenced.contains("ReadyPath"));
        assert!(referenced.contains("CancelPath"));
        assert!(referenced.contains("ErrorPath"));
        assert!(referenced.contains("DownloadCleanupRoot"));
        assert_eq!(referenced.len(), 18, "unexpected $plan.* keys: {referenced:?}");

        for prop in &referenced {
            assert!(
                obj.contains_key(prop),
                "InstallPlan JSON missing `$plan.{prop}` referenced by HELPER_SCRIPT"
            );
            assert!(
                !obj[prop].is_null(),
                "InstallPlan JSON property `{prop}` unexpectedly null"
            );
        }

        assert_eq!(
            obj["ReadyPath"].as_str().unwrap(),
            work_dir.join("ready").to_string_lossy()
        );
        assert_eq!(
            obj["CancelPath"].as_str().unwrap(),
            work_dir.join("cancel").to_string_lossy()
        );
        assert_eq!(
            obj["ErrorPath"].as_str().unwrap(),
            work_dir.join("error.txt").to_string_lossy()
        );

        let new_work = dir.join("work2");
        plan.set_work_directory(&new_work);
        assert_eq!(plan.ready_path, new_work.join("ready").to_string_lossy());
        assert_eq!(plan.cancel_path, new_work.join("cancel").to_string_lossy());
        assert_eq!(plan.error_path, new_work.join("error.txt").to_string_lossy());

        let _ = fs::remove_dir_all(&staged_root);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn helper_script_enforces_reparse_point_checks_before_replace() {
        let script = UpdateInstaller::HELPER_SCRIPT;
        assert!(script.contains("Assert-NotLink $plan.TargetPath"));
        assert!(script.contains("Assert-NotLink $plan.BackupPath"));
        assert!(script.contains("Assert-NotLink $plan.PendingPath"));

        // Every swap is preceded by its checks, not only the first one.
        let swap = script.find("[IO.File]::Replace($plan.PendingPath").unwrap();
        let restore = script.find("[IO.File]::Replace($plan.BackupPath").unwrap();
        let before = |end: usize, needle: &str| script[..end].rfind(needle).unwrap();
        assert!(before(swap, "Assert-NotLink $plan.BackupPath") > before(swap, "while (-not $replaced)"));
        assert!(before(restore, "Assert-NotLink $plan.FailedPath") > swap);
    }

    #[cfg(unix)]
    #[test]
    fn create_plan_refuses_an_app_inside_a_linked_directory() {
        let dir = std::env::temp_dir().join(format!(
            "holm-plan-link-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        let real = dir.join("real");
        let staged_dir = dir.join("staged");
        fs::create_dir_all(&real).unwrap();
        fs::create_dir_all(&staged_dir).unwrap();
        let linked = dir.join("linked");
        std::os::unix::fs::symlink(&real, &linked).unwrap();

        let v1 = VersionTuple::new(2, 4, 2, 0);
        let v2 = VersionTuple::new(2, 5, 0, 0);
        fs::write(real.join("Holm.exe"), build_synthetic_pe(0x8664, 0x0022, 0x020B, 2, v1, "Holm")).unwrap();
        let staged = staged_dir.join("Holm.exe");
        fs::write(&staged, build_synthetic_pe(0x8664, 0x0022, 0x020B, 2, v2, "Holm")).unwrap();

        let err = UpdateInstaller::create_plan(&linked.join("Holm.exe"), &staged, &v2, 1, 0, &dir.join("work"), false)
            .unwrap_err();
        assert!(matches!(err, UpdateError::InvalidData(ref m) if m.contains("linked directory")), "{err:?}");
        assert_eq!(fs::read_dir(&real).unwrap().count(), 1, "no probe file was left");
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn powershell_parses_and_executes_helper_script_with_install_plan() {
        use base64::Engine as _;

        let dir = std::env::temp_dir().join(format!(
            "holm-ps-test-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        let app_dir = dir.join("app");
        let staged_dir = dir.join("staged");
        let work_dir = dir.join("work");
        fs::create_dir_all(&app_dir).unwrap();
        fs::create_dir_all(&staged_dir).unwrap();
        fs::create_dir_all(&work_dir).unwrap();

        let v1 = VersionTuple::new(2, 4, 2, 0);
        let v2 = VersionTuple::new(2, 5, 0, 0);
        let target = app_dir.join("Holm.exe");
        let staged = staged_dir.join("Holm.exe");
        fs::write(&target, build_synthetic_pe(0x8664, 0x0022, 0x020B, 2, v1, "Holm")).unwrap();
        fs::write(&staged, build_synthetic_pe(0x8664, 0x0022, 0x020B, 2, v2, "Holm")).unwrap();

        let parent_ticks = windows_process_start_ticks().unwrap();
        let plan = UpdateInstaller::create_plan(
            &target,
            &staged,
            &v2,
            std::process::id(),
            parent_ticks,
            &work_dir,
            false,
        )
        .unwrap();

        let script_path = work_dir.join("install.ps1");
        fs::write(&script_path, UpdateInstaller::HELPER_SCRIPT).unwrap();

        // 1. Validate AST parsing with Windows PowerShell (and pwsh if available).
        let parse_check = format!(
            "$tokens = $null; $errors = $null; \
             [void][System.Management.Automation.Language.Parser]::ParseFile('{}', [ref]$tokens, [ref]$errors); \
             if ($errors.Count -gt 0) {{ $errors | ForEach-Object {{ Write-Error $_.Message }}; exit 1 }}",
            script_path.to_string_lossy().replace('\'', "''")
        );
        let ps_exe = UpdateInstaller::powershell_path();
        let parse_out = std::process::Command::new(&ps_exe)
            .args(["-NoProfile", "-NonInteractive", "-Command", &parse_check])
            .output()
            .unwrap();
        assert!(
            parse_out.status.success(),
            "powershell.exe parse failed: {}",
            String::from_utf8_lossy(&parse_out.stderr)
        );
        if let Ok(pwsh_out) = std::process::Command::new("pwsh")
            .args(["-NoProfile", "-NonInteractive", "-Command", &parse_check])
            .output()
        {
            assert!(
                pwsh_out.status.success(),
                "pwsh parse failed: {}",
                String::from_utf8_lossy(&pwsh_out.stderr)
            );
        }

        // 2. Execute helper with pre-created CancelPath so it validates plan JSON, parent process,
        //    and cancel path without replacing executables, writing ErrorPath cleanly.
        fs::write(&plan.cancel_path, "cancel").unwrap();
        let json = serde_json::to_vec(&plan).unwrap();
        let payload = base64::engine::general_purpose::STANDARD.encode(json);
        let run_out = std::process::Command::new(&ps_exe)
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ])
            .arg(&script_path)
            .args(["-PlanBase64", &payload])
            .current_dir(&work_dir)
            .output()
            .unwrap();
        assert!(
            run_out.status.success(),
            "helper execution failed: {}",
            String::from_utf8_lossy(&run_out.stderr)
        );
        let err_text = fs::read_to_string(&plan.error_path).unwrap();
        assert!(
            err_text.contains("cancelled"),
            "expected cancellation message in error_path, got: {err_text:?}"
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
