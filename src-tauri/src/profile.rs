//! Linux upgrades share the original profile with earlier builds. Moving or copying
//! it would break absolute paths in saved items or split a live SQLite database.
use std::io;
use std::os::unix::fs::symlink;
use std::path::Path;

const PREVIOUS_ID: &str = "dev.byteatatime.flare";
const APP_ID: &str = "dev.byteatatime.flareup";

/// Run before WebKit or any of the stores can create the new directory.
pub fn use_existing_profile(root: &Path) -> io::Result<()> {
    let current = root.join(APP_ID);
    if current.is_dir() {
        return Ok(());
    }
    if current.symlink_metadata().is_ok() {
        return Err(io::Error::other(format!(
            "{} is not a usable profile directory",
            current.display()
        )));
    }
    if !root.join(PREVIOUS_ID).try_exists()? {
        return Ok(());
    }
    if !root.join(PREVIOUS_ID).is_dir() {
        return Err(io::Error::other(
            "Previous launcher profile is not a directory",
        ));
    }
    // A concurrent invocation can win the race. Never replace an existing path.
    match symlink(PREVIOUS_ID, &current) {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists && current.is_dir() => Ok(()),
        result => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn with_root(test: impl FnOnce(&Path)) {
        let root = std::env::temp_dir().join(format!(
            "flareup-profile-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        test(&root);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn fresh_install_leaves_directory_creation_to_tauri() {
        with_root(|root| {
            use_existing_profile(root).unwrap();
            assert_eq!(fs::read_dir(root).unwrap().count(), 0);
        });
    }

    #[test]
    fn upgrade_reuses_original_files_in_both_directions() {
        with_root(|root| {
            let previous = root.join(PREVIOUS_ID);
            let current = root.join(APP_ID);
            fs::create_dir(&previous).unwrap();
            fs::write(previous.join("hotkeys.db"), "old").unwrap();
            use_existing_profile(root).unwrap();
            use_existing_profile(root).unwrap();
            assert_eq!(fs::read(current.join("hotkeys.db")).unwrap(), b"old");
            fs::write(current.join("hotkeys.db"), "new").unwrap();
            assert_eq!(fs::read(previous.join("hotkeys.db")).unwrap(), b"new");
        });
    }

    #[test]
    fn independent_profile_wins_and_broken_link_is_not_replaced() {
        with_root(|root| {
            let current = root.join(APP_ID);
            fs::create_dir(root.join(PREVIOUS_ID)).unwrap();
            fs::create_dir(&current).unwrap();
            use_existing_profile(root).unwrap();
            assert!(!current.is_symlink());
            fs::remove_dir(&current).unwrap();
            symlink("unavailable", &current).unwrap();
            assert!(use_existing_profile(root).is_err());
            assert_eq!(fs::read_link(current).unwrap(), Path::new("unavailable"));
        });
    }
}
