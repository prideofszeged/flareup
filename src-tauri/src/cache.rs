use crate::{app::App, desktop::DesktopFileManager, error::AppError};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};
use tauri::{AppHandle, Emitter, Manager};

// Check before decoding so old bincode layouts cannot be mistaken for the new one.
const CACHE_HEADER: &[u8] = b"FLAREUP-APPS-3\n";

#[derive(Serialize, Deserialize, PartialEq, Eq)]
struct SearchRoots {
    directories: Vec<(PathBuf, Option<SystemTime>)>,
    desktops: Vec<String>,
}

impl SearchRoots {
    fn snapshot(roots: &[PathBuf]) -> Self {
        Self {
            directories: roots
                .iter()
                .map(|path| {
                    let modified = fs::metadata(path).and_then(|m| m.modified()).ok();
                    (path.clone(), modified)
                })
                .collect(),
            desktops: DesktopFileManager::get_current_desktops(),
        }
    }
}

#[derive(Serialize, Deserialize)]
pub struct AppCache {
    roots: SearchRoots,
    apps: Vec<App>,
}

impl AppCache {
    fn get_cache_path(app: &AppHandle) -> Result<PathBuf, AppError> {
        let cache_dir = app
            .path()
            .app_cache_dir()
            .map_err(|_| AppError::DirectoryNotFound)?;
        fs::create_dir_all(&cache_dir)?;
        Ok(cache_dir.join("apps.bincode"))
    }

    fn read_from_file(path: &Path) -> Result<Self, AppError> {
        let contents = fs::read(path)?;
        let bytes = contents
            .strip_prefix(CACHE_HEADER)
            .ok_or_else(|| AppError::Serialization("Unrecognized app cache version".into()))?;
        let (decoded, _) = bincode::serde::decode_from_slice(bytes, bincode::config::standard())?;
        Ok(decoded)
    }

    fn write_to_file(&self, path: &Path) -> Result<(), AppError> {
        let mut data = CACHE_HEADER.to_vec();
        bincode::serde::encode_into_std_write(self, &mut data, bincode::config::standard())?;
        let tmp = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
        if let Err(err) = fs::write(&tmp, data).and_then(|_| fs::rename(&tmp, path)) {
            let _ = fs::remove_file(tmp);
            return Err(err.into());
        }
        Ok(())
    }

    fn load(path: &Path, directories: &[PathBuf], force: bool) -> Vec<App> {
        let roots = SearchRoots::snapshot(directories);
        if !force {
            if let Ok(saved) = Self::read_from_file(path) {
                if saved.roots == roots {
                    return saved.apps;
                }
            }
        }
        let cache = Self {
            roots,
            apps: DesktopFileManager::scan(directories),
        };
        if let Err(e) = cache.write_to_file(path) {
            tracing::warn!(error = ?e, "Failed to write app cache");
        }
        cache.apps
    }

    pub fn get_apps(app: &AppHandle) -> Result<Vec<App>, AppError> {
        Ok(Self::load(
            &Self::get_cache_path(app)?,
            &DesktopFileManager::get_app_directories(),
            false,
        ))
    }

    pub fn refresh_and_get_apps(app: &AppHandle) -> Result<Vec<App>, AppError> {
        Ok(Self::load(
            &Self::get_cache_path(app)?,
            &DesktopFileManager::get_app_directories(),
            true,
        ))
    }

    pub fn refresh_background(app: AppHandle) {
        match Self::refresh_and_get_apps(&app) {
            Ok(apps) => {
                if let Err(e) = app.emit_to("main", "applications-refreshed", &apps) {
                    tracing::warn!(error = ?e, "Could not publish refreshed applications");
                }
            }
            Err(e) => tracing::warn!(error = ?e, "Error refreshing app cache in background"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upgrade_replaces_legacy_cache_and_detects_changed_search_roots() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let system = dir.join("system");
        let snap = dir.join("snapd/desktop/applications");
        fs::create_dir_all(&system).unwrap();
        fs::create_dir_all(&snap).unwrap();
        let path = dir.join("apps.bincode");
        // Two empty collections in the old unversioned format.
        fs::write(&path, [0u8, 0]).unwrap();
        let entry = "firefox_firefox.desktop";
        let body = "[Desktop Entry]\nType=Application\nName=Firefox\nExec=/snap/bin/firefox %u\n";
        fs::write(snap.join(entry), body).unwrap();
        let roots = [system.clone(), snap.clone()];
        let apps = AppCache::load(&path, &roots, false);
        assert_eq!(apps[0].id, "desktop:firefox_firefox.desktop");
        assert_eq!(AppCache::read_from_file(&path).unwrap().apps, apps);
        fs::write(system.join(entry), body.replace("Firefox", "Override")).unwrap();
        assert_eq!(AppCache::load(&path, &roots, true)[0].name, "Override");
        assert_eq!(
            AppCache::load(&path, &[snap.clone(), system.clone()], false)[0].name,
            "Firefox"
        );
        assert_eq!(
            AppCache::load(&path, &[system.clone()], false)[0].name,
            "Override"
        );
        fs::remove_dir_all(&system).unwrap();
        assert!(AppCache::load(&path, &[system], false).is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn refresh_reloads_edits_inside_an_existing_entry() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("apps.bincode");
        let root = dir.join("applications");
        fs::create_dir(&root).unwrap();
        let entry = root.join("test.desktop");
        let body = "[Desktop Entry]\nType=Application\nName=Before\nExec=/bin/true\n";
        fs::write(&entry, body).unwrap();
        let roots = [root];
        assert_eq!(AppCache::load(&path, &roots, false)[0].name, "Before");
        fs::write(&entry, body.replace("Before", "After")).unwrap();
        assert_eq!(AppCache::load(&path, &roots, true)[0].name, "After");
        fs::remove_dir_all(dir).unwrap();
    }
}
