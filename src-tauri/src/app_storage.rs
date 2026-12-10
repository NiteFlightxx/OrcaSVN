//! Windows portable application storage and verified migration from the legacy profile.
use crate::workflows as w;
use std::path::PathBuf;
use tauri::Manager;

pub(crate) struct Storage {
    pub data: PathBuf,
    pub cache: PathBuf,
    pub profile: Option<PathBuf>,
}

impl Storage {
    pub(crate) fn profile_dir(&self) -> PathBuf {
        self.profile
            .clone()
            .unwrap_or_else(|| self.data.join("Profile"))
    }

    pub(crate) fn select(app: &tauri::AppHandle, migration_only: bool) -> w::Result<Self> {
        let legacy = Self {
            data: app
                .path()
                .app_local_data_dir()
                .map_err(|err| err.to_string())?,
            cache: app.path().app_cache_dir().map_err(|err| err.to_string())?,
            profile: None,
        };
        #[cfg(windows)]
        if migration_only
            || portable::existing_install()
            || (!cfg!(debug_assertions)
                && app.config().identifier == "com.orcasvn.desktop"
                && std::env::var_os("WEBVIEW2_USER_DATA_FOLDER").is_none())
        {
            let exe = std::env::current_exe().map_err(|err| err.to_string())?;
            let install = exe
                .parent()
                .ok_or("Cannot locate the executable directory")?;
            if portable::is_protected(install) {
                return if migration_only {
                    Err("This Windows installation uses LocalAppData".into())
                } else {
                    Ok(legacy)
                };
            }
            match portable::prepare(install, &legacy.data) {
                Ok(storage) => return Ok(storage),
                Err(err) if !migration_only && !install.join("ForkSVNData").exists() => {
                    tracing::warn!(%err, "Using local application data");
                }
                Err(err) => return Err(err),
            }
        }
        #[cfg(not(windows))]
        if migration_only {
            return Err("Portable Windows storage is unavailable on this platform".into());
        }
        Ok(legacy)
    }
}

pub(crate) fn cache_dir(app: &tauri::AppHandle) -> w::Result<PathBuf> {
    Ok(app.state::<Storage>().cache.clone())
}

#[cfg(windows)]
mod portable {
    use super::*;
    use serde::Serialize;
    use sha2::{Digest, Sha256};
    use std::{
        fs::{self, File, OpenOptions},
        io::{self, BufReader, Write},
        os::windows::fs::MetadataExt,
        path::Path,
        time::{Duration, Instant},
    };

    const MARKER: &str = "Data/migration.json";
    const DURABLE: [&str; 4] = ["stashes", "operations", "recovery", "conflict-recovery"];

    #[derive(Default, Serialize)]
    struct Counts {
        files: u64,
        bytes: u64,
    }

    fn storage(root: &Path) -> Storage {
        Storage {
            data: root.join("Data"),
            cache: root.join("Cache"),
            profile: Some(root.join("Profile")),
        }
    }

    fn directory(path: &Path) -> w::Result<()> {
        let meta =
            fs::symlink_metadata(path).map_err(|err| format!("{}: {err}", path.display()))?;
        if !meta.is_dir() || meta.file_attributes() & 0x400 != 0 {
            return Err(format!("Expected a regular directory: {}", path.display()));
        }
        Ok(())
    }

    pub(super) fn is_protected(install: &Path) -> bool {
        let key = |path: &Path| {
            fs::canonicalize(path)
                .ok()
                .map(|path| path.to_string_lossy().to_lowercase())
        };
        let Some(install) = key(install) else {
            return false;
        };
        [
            "ProgramFiles",
            "ProgramFiles(x86)",
            "ProgramW6432",
            "SystemRoot",
        ]
        .iter()
        .filter_map(std::env::var_os)
        .filter_map(|path| key(Path::new(&path)))
        .any(|root| {
            install == root
                || install
                    .strip_prefix(&root)
                    .is_some_and(|rest| rest.starts_with('\\'))
        })
    }

    pub(super) fn existing_install() -> bool {
        std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|dir| dir.join("ForkSVNData").join(MARKER)))
            .is_some_and(|marker| marker.is_file())
    }

    pub(super) fn prepare(install: &Path, legacy: &Path) -> w::Result<Storage> {
        let install = fs::canonicalize(install).map_err(|err| err.to_string())?;
        let root = install.join("ForkSVNData");
        if root.exists() {
            return reuse(&root);
        }

        // Serialize migration before copying. The legacy profile stays intact
        // until every copied file has been validated and the new root is published.
        fs::create_dir_all(legacy).map_err(|err| err.to_string())?;
        let migration = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(legacy.join("forksvn-storage.lock"))
            .map_err(|err| err.to_string())?;
        migration.lock().map_err(|err| err.to_string())?;
        if root.exists() {
            return reuse(&root);
        }

        let old_profile = legacy.join("EBWebView");
        let leveldb = old_profile.join("Default/Local Storage/leveldb/LOCK");
        let _profile_lock = match OpenOptions::new().read(true).write(true).open(leveldb) {
            Ok(file) => {
                // The WebView2 browser process can finish flushing after the
                // old app window is gone. Wait briefly without opening it.
                let started = Instant::now();
                loop {
                    match file.try_lock() {
                        Ok(()) => break,
                        Err(fs::TryLockError::WouldBlock)
                            if started.elapsed() < Duration::from_secs(8) =>
                        {
                            std::thread::sleep(Duration::from_millis(200))
                        }
                        Err(err) => {
                            return Err(format!(
                                "Exit the old ForkSVN before migrating its profile: {err}"
                            ))
                        }
                    }
                }
                Some(file)
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => None,
            Err(err) => return Err(format!("Cannot access the old ForkSVN profile: {err}")),
        };

        let stage = install.join(format!(".ForkSVNData-{}.tmp", w::id()));
        fs::create_dir(&stage).map_err(|err| err.to_string())?;
        let guard = StagingDirectory(stage);
        let staged = storage(&guard.0);
        let profile = staged.profile.as_ref().expect("portable profile");
        for path in [profile, &staged.data, &staged.cache] {
            fs::create_dir(path).map_err(|err| err.to_string())?;
        }

        let mut manifest = std::collections::BTreeMap::new();
        let mut counts = Counts::default();
        // ForkSVN keeps its settings, staging and drafts in WebView local
        // storage. WebView rebuilds browser caches and metrics on startup.
        let application_storage = Path::new("Default").join("Local Storage");
        let old_storage = old_profile.join(&application_storage);
        if old_storage.exists() {
            let new_storage = profile.join("EBWebView").join(application_storage);
            fs::create_dir_all(new_storage.parent().expect("WebView storage parent"))
                .map_err(|err| err.to_string())?;
            copy_verified(&old_storage, &new_storage, &mut counts)?;
        }
        manifest.insert("Profile", counts);
        for name in DURABLE {
            let source = legacy.join(name);
            let target = staged.data.join(name);
            let mut counts = Counts::default();
            if source.exists() {
                copy_verified(&source, &target, &mut counts)?;
            } else {
                fs::create_dir(&target).map_err(|err| err.to_string())?;
            }
            manifest.insert(name, counts);
        }
        for name in ["workspace-status", "blueprintreview"] {
            fs::create_dir(staged.cache.join(name)).map_err(|err| err.to_string())?;
        }
        let mut marker = File::create(guard.0.join(MARKER)).map_err(|err| err.to_string())?;
        serde_json::to_writer_pretty(&mut marker, &manifest).map_err(|err| err.to_string())?;
        marker
            .flush()
            .and_then(|_| marker.sync_all())
            .map_err(|err| err.to_string())?;
        drop(marker);
        fs::rename(&guard.0, &root).map_err(|err| err.to_string())?;
        reuse(&root)
    }

    fn reuse(root: &Path) -> w::Result<Storage> {
        directory(root)?;
        let selected = storage(root);
        for path in [
            selected.profile.as_ref().expect("portable profile"),
            &selected.data,
        ] {
            directory(path)?;
        }
        if !root.join(MARKER).is_file() {
            return Err("ForkSVNData does not have a completed migration record".into());
        }
        if !selected.cache.exists() {
            fs::create_dir(&selected.cache).map_err(|err| err.to_string())?;
        }
        directory(&selected.cache)?;
        // Detect a portable folder that became read-only since the last launch.
        let probe = selected.data.join(format!(".write-{}", w::id()));
        File::options()
            .write(true)
            .create_new(true)
            .open(&probe)
            .map_err(|err| err.to_string())?;
        fs::remove_file(probe).map_err(|err| err.to_string())?;
        Ok(selected)
    }

    struct StagingDirectory(PathBuf);
    impl Drop for StagingDirectory {
        fn drop(&mut self) {
            if fs::canonicalize(&self.0).is_ok_and(|path| path == self.0) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
    }

    fn copy_verified(source: &Path, target: &Path, counts: &mut Counts) -> w::Result<()> {
        directory(source)?;
        fs::create_dir(target).map_err(|err| err.to_string())?;
        for entry in fs::read_dir(source).map_err(|err| err.to_string())? {
            let entry = entry.map_err(|err| err.to_string())?;
            let source = entry.path();
            let target = target.join(entry.file_name());
            let meta = fs::symlink_metadata(&source).map_err(|err| err.to_string())?;
            if meta.file_attributes() & 0x400 != 0 {
                return Err(format!(
                    "Migration cannot follow a reparse point: {}",
                    source.display()
                ));
            }
            if meta.is_dir() {
                copy_verified(&source, &target, counts)?;
            } else if meta.is_file() {
                // The locked LevelDB sentinel is recreated by the new process.
                if source.file_name().is_some_and(|name| name == "LOCK") && meta.len() == 0 {
                    File::create(&target).map_err(|err| err.to_string())?;
                    counts.files += 1;
                    continue;
                }
                let bytes = fs::copy(&source, &target)
                    .map_err(|err| format!("{}: {err}", source.display()))?;
                if bytes != meta.len() || digest(&source)? != digest(&target)? {
                    return Err(format!(
                        "Migration verification failed: {}",
                        source.display()
                    ));
                }
                counts.files += 1;
                counts.bytes += bytes;
            } else {
                return Err(format!(
                    "Unsupported application data entry: {}",
                    source.display()
                ));
            }
        }
        Ok(())
    }

    fn digest(path: &Path) -> w::Result<[u8; 32]> {
        let file = File::open(path).map_err(|err| err.to_string())?;
        let mut file = BufReader::with_capacity(256 * 1024, file);
        let mut sha = Sha256::new();
        io::copy(&mut file, &mut sha).map_err(|err| err.to_string())?;
        Ok(sha.finalize().into())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn migrates_once_and_publishes_only_verified_durable_data() {
            let base = std::env::temp_dir().join(format!("forksvn-storage-{}", w::id()));
            let old = base.join("LocalAppData");
            let install = base.join("install");
            fs::create_dir_all(old.join("EBWebView/Default/Local Storage/leveldb")).unwrap();
            fs::create_dir_all(old.join("recovery")).unwrap();
            fs::create_dir_all(old.join("workspace-status")).unwrap();
            fs::create_dir(&install).unwrap();
            fs::write(
                old.join("EBWebView/Default/Local Storage/leveldb/000003.log"),
                b"settings",
            )
            .unwrap();
            fs::write(old.join("recovery/manifest.json"), b"archive").unwrap();
            fs::write(old.join("workspace-status/old-cache"), b"discard").unwrap();

            let first = prepare(&install, &old).unwrap();
            assert_eq!(
                fs::read(first.data.join("recovery/manifest.json")).unwrap(),
                b"archive"
            );
            let profile = first
                .profile
                .unwrap()
                .join("EBWebView/Default/Local Storage/leveldb/000003.log");
            assert_eq!(fs::read(&profile).unwrap(), b"settings");
            assert!(!first.cache.join("workspace-status/old-cache").exists());
            fs::write(old.join("recovery/manifest.json"), b"old copy").unwrap();
            fs::write(&profile, b"new settings").unwrap();
            let second = prepare(&install, &old).unwrap();
            assert_eq!(
                fs::read(second.data.join("recovery/manifest.json")).unwrap(),
                b"archive"
            );
            assert_eq!(fs::read(&profile).unwrap(), b"new settings");
            let canonical = fs::canonicalize(&base).unwrap();
            assert_eq!(
                canonical.parent(),
                Some(fs::canonicalize(std::env::temp_dir()).unwrap().as_path())
            );
            fs::remove_dir_all(canonical).unwrap();
        }
    }
}
