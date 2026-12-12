//! Leftovers of the old shared Codex login mode: `codex-auth-state.json` and `codex-auth-backup.json` in the app
//! folder (%USERPROFILE%\.sheansukeagents). Nothing reads them any more, but the backup holds a copy of the user's
//! Codex credentials, so Settings > Providers > Codex offers to delete them (only after the user confirms).
//!
//! Safety: only these two exact names, directly inside the app folder (no globbing, no recursion). A name is
//! removed only when it is a regular file; a symlink, directory or anything else is left alone and never followed.
//! The user's own Codex login (~/.codex/auth.json) is not looked at, not even by path.
use std::{fs, path::Path};

/// The only file names this module may touch.
pub(super) const NAMES: [&str; 2] = ["codex-auth-state.json", "codex-auth-backup.json"];

fn is_regular_file(path: &Path) -> bool { fs::symlink_metadata(path).map(|m| m.file_type().is_file()).unwrap_or(false) }

/// The leftover files present in `root` (names only), in a fixed order.
pub(super) fn find(root: &Path) -> Vec<&'static str> { NAMES.into_iter().filter(|n| is_regular_file(&root.join(n))).collect() }

/// Deletes the leftover files in `root`. Returns the names removed; failures are logged and the file stays.
pub(super) fn remove(root: &Path) -> Vec<&'static str> {
    let mut removed = Vec::new();
    for name in find(root) {
        match fs::remove_file(root.join(name)) {
            Ok(()) => { eprintln!("legacy codex files: removed {name} from the app folder"); removed.push(name); }
            Err(e) => eprintln!("legacy codex files: could not remove {name}: {e}"),
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("sheansuke-legacy-codex-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn finds_only_the_two_exact_names() {
        let root = temp();
        assert!(find(&root).is_empty());
        fs::write(root.join("codex-auth-backup.json"), "secret").unwrap();
        fs::write(root.join("codex-auth-backup.json.old"), "x").unwrap();
        fs::write(root.join("codex-auth-other.json"), "x").unwrap();
        assert_eq!(find(&root), vec!["codex-auth-backup.json"]);
        fs::write(root.join("codex-auth-state.json"), "{}").unwrap();
        assert_eq!(find(&root), vec!["codex-auth-state.json", "codex-auth-backup.json"]);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn removing_deletes_those_two_and_nothing_else() {
        let (root, outside) = (temp(), temp());
        for n in NAMES { fs::write(root.join(n), "secret").unwrap(); }
        fs::write(root.join("keep.json"), "keep").unwrap();
        fs::write(root.join("codex-auth-backup.json.old"), "keep").unwrap();
        fs::create_dir_all(root.join("codex-home")).unwrap();
        fs::write(root.join("codex-home").join("auth.json"), "app login").unwrap();
        // Same names in a subfolder and in an unrelated folder must survive.
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::write(root.join("sub").join("codex-auth-backup.json"), "keep").unwrap();
        fs::write(outside.join("codex-auth-backup.json"), "keep").unwrap();
        fs::write(outside.join("auth.json"), "user login").unwrap();

        assert_eq!(remove(&root), vec!["codex-auth-state.json", "codex-auth-backup.json"]);
        for n in NAMES { assert!(!root.join(n).exists()); }
        for kept in ["keep.json", "codex-auth-backup.json.old", "codex-home/auth.json", "sub/codex-auth-backup.json"] { assert!(root.join(kept).exists(), "{kept}"); }
        assert!(outside.join("codex-auth-backup.json").exists() && outside.join("auth.json").exists());
        assert!(remove(&root).is_empty(), "second run finds nothing");
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&outside);
    }

    #[test]
    fn declining_keeps_the_files() {
        // "Declining" = never calling remove: looking (status) must not change anything.
        let root = temp();
        for n in NAMES { fs::write(root.join(n), "secret").unwrap(); }
        assert_eq!(find(&root).len(), 2);
        assert_eq!(find(&root).len(), 2);
        for n in NAMES { assert_eq!(fs::read_to_string(root.join(n)).unwrap(), "secret"); }
        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_is_neither_followed_nor_deleted() {
        let (root, outside) = (temp(), temp());
        let target = outside.join("precious.json");
        fs::write(&target, "precious").unwrap();
        std::os::unix::fs::symlink(&target, root.join("codex-auth-backup.json")).unwrap();
        fs::create_dir_all(root.join("codex-auth-state.json")).unwrap();
        fs::write(root.join("codex-auth-state.json").join("inner"), "x").unwrap();
        assert!(find(&root).is_empty());
        assert!(remove(&root).is_empty());
        assert_eq!(fs::read_to_string(&target).unwrap(), "precious");
        assert!(root.join("codex-auth-state.json").join("inner").exists());
        assert!(fs::symlink_metadata(root.join("codex-auth-backup.json")).is_ok());
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&outside);
    }
}
