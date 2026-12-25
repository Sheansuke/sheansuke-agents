//! Rules of the Microsoft Store updates that need no Windows call (the calls are in src-tauri/src/store_update.rs).

pub const CANCELED: &str = "Update canceled";
pub const STORE_FAILED: &str = "Microsoft Store update failed";

/// The app version behind a Store package version: the inverse of scripts/store-version.mjs.
pub fn app_version([major, minor, build, revision]: [u16; 4]) -> Option<String> {
    let major = major.checked_sub(1)?;
    let (patch, beta) = (build / 1000, build % 1000);
    if revision != 0 || beta == 0 { return None; }
    Some(if beta == 999 { format!("{major}.{minor}.{patch}") } else { format!("{major}.{minor}.{patch}-beta.{beta}") })
}
/// Microsoft does not document whether an update reports the new or the installed version, so only a newer one is named.
pub fn announced_version(installed: [u16; 4], offered: [u16; 4]) -> Option<String> {
    if offered > installed { app_version(offered) } else { None }
}
/// Reads a StorePackageUpdateState: 3 is Completed and 4 is Canceled; the rest did not finish (battery, Wi-Fi, unknown).
pub fn outcome(state: i32) -> Result<(), &'static str> {
    match state { 3 => Ok(()), 4 => Err(CANCELED), _ => Err(STORE_FAILED) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_the_package_version_as_the_app_version() {
        assert_eq!(app_version([1, 2, 9, 0]).as_deref(), Some("0.2.0-beta.9"));
        assert_eq!(app_version([1, 2, 999, 0]).as_deref(), Some("0.2.0"));
        assert_eq!(app_version([1, 2, 1001, 0]).as_deref(), Some("0.2.1-beta.1"));
        assert_eq!(app_version([2, 0, 999, 0]).as_deref(), Some("1.0.0"));
    }
    #[test]
    fn rejects_versions_outside_the_mapping() {
        for parts in [[0, 2, 9, 0], [1, 2, 1000, 0], [1, 2, 9, 1]] { assert_eq!(app_version(parts), None); }
    }
    #[test]
    fn never_announces_the_installed_version_as_the_new_one() {
        assert_eq!(announced_version([1, 2, 9, 0], [1, 2, 10, 0]).as_deref(), Some("0.2.0-beta.10"));
        assert_eq!(announced_version([1, 2, 9, 0], [1, 2, 9, 0]), None);
        assert_eq!(announced_version([1, 2, 9, 0], [1, 2, 8, 0]), None);
    }
    #[test]
    fn only_a_completed_request_continues() {
        assert_eq!(outcome(3), Ok(()));
        assert_eq!(outcome(4), Err(CANCELED));
        for state in [0, 1, 2, 5, 6, 7, 8, 99] { assert_eq!(outcome(state), Err(STORE_FAILED)); }
    }
}
