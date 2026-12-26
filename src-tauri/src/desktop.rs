use crate::app::App;
use freedesktop_file_parser::{parse, EntryType};
use gio::prelude::*;
use rayon::prelude::*;
use std::{
    collections::HashSet,
    env, fs,
    path::{Path, PathBuf},
};
use walkdir::WalkDir;

pub struct DesktopFileManager;

impl DesktopFileManager {
    pub fn get_app_directories() -> Vec<PathBuf> {
        let home = env::var("HOME").ok();
        let data_home = env::var("XDG_DATA_HOME").ok();
        let data_dirs = env::var("XDG_DATA_DIRS").ok();
        Self::app_directories(home.as_deref(), data_home.as_deref(), data_dirs.as_deref())
    }

    fn app_directories(
        home: Option<&str>,
        data_home: Option<&str>,
        data_dirs: Option<&str>,
    ) -> Vec<PathBuf> {
        let mut dirs = Vec::new();
        let user = data_home
            .filter(|p| Path::new(p).is_absolute())
            .map(PathBuf::from)
            .or_else(|| {
                home.filter(|p| Path::new(p).is_absolute())
                    .map(|p| Path::new(p).join(".local/share"))
            });
        if let Some(user) = &user {
            dirs.push(user.join("applications"));
        }
        if let Some(roots) = data_dirs {
            dirs.extend(
                roots
                    .split(':')
                    .map(Path::new)
                    .filter(|p| p.is_absolute())
                    .map(|p| p.join("applications")),
            );
        }
        // Preserve explicit XDG ordering, then add exports omitted by the session.
        if let Some(user) = user {
            dirs.push(user.join("flatpak/exports/share/applications"));
        }
        for root in [
            "/usr/local/share",
            "/usr/share",
            "/var/lib/snapd/desktop",
            "/var/lib/flatpak/exports/share",
        ] {
            dirs.push(Path::new(root).join("applications"));
        }
        let mut seen = HashSet::new();
        dirs.retain(|p| seen.insert(p.clone()));
        dirs
    }

    // Resolve precedence before parsing. Even a Hidden=true tombstone without an
    // Exec line must mask a system entry. Never follow a directory symlink loop.
    fn entries(roots: &[PathBuf]) -> Vec<(String, PathBuf)> {
        let mut seen = HashSet::new();
        let mut entries = Vec::new();
        for root in roots {
            for entry in WalkDir::new(root)
                .min_depth(1)
                .sort_by_file_name()
                .into_iter()
                .flatten()
            {
                let path = entry.path();
                if !path.extension().is_some_and(|ext| ext == "desktop") || !path.is_file() {
                    continue;
                }
                let Some(relative) = path.strip_prefix(root).ok().and_then(Path::to_str) else {
                    continue;
                };
                let id = format!("desktop:{}", relative.replace('/', "-"));
                if seen.insert(id.clone()) {
                    entries.push((id, path.to_owned()));
                }
            }
        }
        entries
    }

    pub fn scan(roots: &[PathBuf]) -> Vec<App> {
        let mut apps: Vec<_> = Self::entries(roots)
            .into_par_iter()
            .filter_map(|(id, path)| Self::parse_desktop_file(id, path))
            .collect();
        apps.sort_by_cached_key(|app| (app.name.to_lowercase(), app.id.clone()));
        apps
    }

    fn parse_desktop_file(id: String, path: PathBuf) -> Option<App> {
        let content = fs::read_to_string(&path).ok()?;
        let entry = parse(&content).ok()?.entry;
        if entry.hidden.unwrap_or(false)
            || entry.no_display.unwrap_or(false)
            || !Self::should_show_in_current_desktop(&entry.only_show_in, &entry.not_show_in)
            || entry.name.default.is_empty()
        {
            return None;
        }
        let EntryType::Application(fields) = entry.entry_type else {
            return None;
        };
        let exec = fields.exec.filter(|s| !s.trim().is_empty())?;
        let source = if path.starts_with("/var/lib/snapd/desktop") {
            "Snap"
        } else if path.to_string_lossy().contains("/flatpak/exports/share/") {
            if path.starts_with("/var/lib") {
                "Flatpak"
            } else {
                "User Flatpak"
            }
        } else if path.starts_with("/usr/") {
            "System"
        } else {
            "Local"
        };
        Some(App {
            id,
            source: source.into(),
            desktop_file: path,
            name: entry.name.default,
            comment: entry.comment.map(|lc| lc.default),
            exec,
            icon_path: entry
                .icon
                .and_then(|ic| ic.get_icon_path())
                .and_then(|p| p.to_str().map(String::from)),
        })
    }

    pub fn resolve(id: &str) -> Option<App> {
        let (id, path) = Self::entries(&Self::get_app_directories())
            .into_iter()
            .find(|(candidate, _)| candidate == id)?;
        Self::parse_desktop_file(id, path)
    }

    pub fn entry_revision(path: &Path) -> Option<String> {
        use sha2::{Digest, Sha256};
        let mut hash = Sha256::new();
        hash.update(path.as_os_str().as_encoded_bytes());
        hash.update([0]);
        hash.update(fs::read(path).ok()?);
        Some(hex::encode(hash.finalize()))
    }

    pub fn launch_approved(id: &str, revision: &str) -> Result<(), String> {
        let app = Self::resolve(id).ok_or("Desktop entry unavailable")?;
        if Self::entry_revision(&app.desktop_file).as_deref() != Some(revision) {
            return Err("Desktop entry changed. Approve it again.".into());
        }
        Self::launch_file(&app.desktop_file, None)
    }

    // Resolve IDs against the current roots. Do not accept a path or an Exec
    // command from the webview, or use an outdated path from the disk cache.
    pub fn launch(id: &str, target: Option<&str>) -> Result<(), String> {
        Self::launch_from(&Self::get_app_directories(), id, target)
    }

    fn launch_from(roots: &[PathBuf], id: &str, target: Option<&str>) -> Result<(), String> {
        let (_, path) = Self::entries(roots)
            .into_iter()
            .find(|(candidate, _)| candidate == id)
            .ok_or("Application removed. Refresh applications and choose again.")?;
        Self::launch_file(&path, target)
    }

    fn launch_file(path: &Path, target: Option<&str>) -> Result<(), String> {
        let info = gio::DesktopAppInfo::from_filename(path)
            .ok_or("The desktop entry is invalid or its executable is missing.")?;
        if info.is_hidden() || !info.should_show() {
            return Err("This application is hidden in the current desktop session.".into());
        }
        let context = None::<&gio::AppLaunchContext>;
        match target {
            Some(uri) if url::Url::parse(uri).is_ok() => info.launch_uris(&[uri], context),
            Some(file) => info.launch(&[gio::File::for_path(file)], context),
            None => info.launch(&[], context),
        }
        .map_err(|e| e.to_string())
    }

    /// Check if an app should be shown in the current desktop environment
    fn should_show_in_current_desktop(
        only_show_in: &Option<Vec<String>>,
        not_show_in: &Option<Vec<String>>,
    ) -> bool {
        // Get current desktop environment(s)
        let current_desktops = Self::get_current_desktops();

        // If OnlyShowIn is specified, the app should only show if current desktop matches
        if let Some(allowed_desktops) = only_show_in {
            if !allowed_desktops.is_empty() {
                // Check if any current desktop matches any allowed desktop
                let matches = current_desktops.iter().any(|current| {
                    allowed_desktops
                        .iter()
                        .any(|allowed| current.eq_ignore_ascii_case(allowed))
                });
                if !matches {
                    return false;
                }
            }
        }

        // If NotShowIn is specified, the app should NOT show if current desktop matches
        if let Some(excluded_desktops) = not_show_in {
            if !excluded_desktops.is_empty() {
                let excluded = current_desktops.iter().any(|current| {
                    excluded_desktops
                        .iter()
                        .any(|excluded| current.eq_ignore_ascii_case(excluded))
                });
                if excluded {
                    return false;
                }
            }
        }

        true
    }

    /// Get the current desktop environment(s)
    pub(crate) fn get_current_desktops() -> Vec<String> {
        // XDG_CURRENT_DESKTOP can contain multiple values separated by colons
        // e.g., "Unity:GNOME" or "X-Cinnamon"
        if let Ok(desktop) = env::var("XDG_CURRENT_DESKTOP") {
            return desktop.split(':').map(|s| s.to_string()).collect();
        }

        // Fallback to DESKTOP_SESSION
        if let Ok(session) = env::var("DESKTOP_SESSION") {
            return vec![session];
        }

        // Unknown desktop - show all apps
        vec![]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_snap_and_xdg_application_dirs() {
        let dirs = DesktopFileManager::app_directories(
            Some("/home/test"),
            None,
            Some("/usr/share:/var/lib/snapd/desktop:/opt/flatpak/share"),
        );
        assert_eq!(
            dirs[0],
            PathBuf::from("/home/test/.local/share/applications")
        );
        assert!(dirs.contains(&PathBuf::from("/var/lib/snapd/desktop/applications")));
        assert!(dirs.contains(&PathBuf::from("/opt/flatpak/share/applications")));
        assert_eq!(
            dirs.iter()
                .filter(|path| path.to_string_lossy().contains("snapd"))
                .count(),
            1
        );
    }

    #[test]
    fn honors_custom_user_data_and_flatpak_exports() {
        let dirs = DesktopFileManager::app_directories(
            Some("/home/test"),
            Some("/data"),
            Some("relative:/custom"),
        );
        assert_eq!(dirs[0], PathBuf::from("/data/applications"));
        assert_eq!(dirs[1], PathBuf::from("/custom/applications"));
        assert!(dirs.contains(&PathBuf::from("/data/flatpak/exports/share/applications")));
        assert!(dirs.contains(&PathBuf::from(
            "/var/lib/flatpak/exports/share/applications"
        )));
        assert!(dirs.iter().all(|d| d.is_absolute()));
    }

    #[test]
    fn precedence_applies_before_visibility_and_duplicate_names_survive() {
        let tmp = env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let roots = [tmp.join("user"), tmp.join("system")];
        fs::create_dir_all(&roots[0]).unwrap();
        fs::create_dir_all(roots[1].join("tools")).unwrap();
        let entry = "[Desktop Entry]\nType=Application\nName=Test\nExec=/bin/true\n";
        fs::write(
            roots[0].join("hidden.desktop"),
            "[Desktop Entry]\nHidden=true\n",
        )
        .unwrap();
        fs::write(roots[1].join("hidden.desktop"), entry).unwrap();
        fs::write(roots[1].join("tools/one.desktop"), entry).unwrap();
        fs::write(roots[0].join("two.desktop"), entry).unwrap();
        fs::write(roots[1].join("two.desktop"), entry.replace("Test", "Wrong")).unwrap();
        let apps = DesktopFileManager::scan(&roots);
        assert_eq!(apps.len(), 2);
        assert_eq!(apps[0].name, apps[1].name);
        assert_eq!(apps[0].id, "desktop:tools-one.desktop");
        assert_eq!(apps[1].id, "desktop:two.desktop");
        assert_eq!(apps[1].desktop_file, roots[0].join("two.desktop"));
        assert!(DesktopFileManager::launch_from(&roots, "desktop:hidden.desktop", None).is_err());
        assert!(DesktopFileManager::launch_from(&roots, "/bin/true", None).is_err());
        fs::remove_dir_all(tmp).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn gio_passes_quoted_arguments_and_handles_field_codes() {
        use std::{os::unix::fs::PermissionsExt, thread, time::Duration};
        let tmp = env::temp_dir().join(format!("flare test {}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        let exe = tmp.join("record args");
        let output = tmp.join("recorded");
        let entry = tmp.join("record.desktop");
        // Publish the file atomically so the reader cannot observe a partial write.
        fs::write(&exe, "#!/bin/sh\ncd \"$(dirname \"$0\")\" || exit 1\nprintf '%s\\n' \"$@\" > partial && mv partial recorded\n").unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
        let roots = std::slice::from_ref(&tmp);
        let id = "desktop:record.desktop";
        let file = tmp.join("two words.txt");
        let uri = "https://example.invalid/page?one=1&two=2";
        for (field, target) in [("%u", None), ("%u", Some(uri)), ("%f", file.to_str())] {
            fs::write(
                &entry,
                format!(
                    "[Desktop Entry]\nType=Application\nName=Recorder\nExec=\"{}\" \"a b\" %% {}\n",
                    exe.display(),
                    field
                ),
            )
            .unwrap();
            DesktopFileManager::launch_from(roots, id, target).unwrap();
            for _ in 0..200 {
                if output.exists() {
                    break;
                }
                thread::sleep(Duration::from_millis(10));
            }
            let mut expected = vec!["a b", "%"];
            expected.extend(target);
            assert_eq!(
                fs::read_to_string(&output)
                    .unwrap()
                    .lines()
                    .collect::<Vec<_>>(),
                expected
            );
            fs::remove_file(&output).unwrap();
        }
        fs::remove_file(&exe).unwrap();
        assert!(DesktopFileManager::launch_from(roots, id, None).is_err());
        fs::remove_file(&entry).unwrap();
        assert!(DesktopFileManager::launch_from(roots, id, None).is_err());
        fs::remove_dir_all(tmp).unwrap();
    }
}
