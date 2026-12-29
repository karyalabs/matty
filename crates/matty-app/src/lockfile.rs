//! Reads a package's version from `Cargo.lock`, for `build.rs` to tell
//! About Matty which GPUI and gpuicn a build links. A module of its own so
//! the crate's tests can check it.

/// `name`'s version in `lock`. A checkout with Windows line endings reads
/// the same.
pub fn locked(lock: &str, name: &str) -> Option<String> {
    let lock = lock.replace("\r\n", "\n");
    let (_, package) = lock.split_once(&format!("\nname = \"{name}\"\n"))?;
    let version = package.lines().next()?.strip_prefix("version = \"")?;
    Some(version.strip_suffix('"')?.to_owned())
}

#[cfg(test)]
mod tests {
    use super::locked;

    const LOCK: &str = "version = 4\n\n\
        [[package]]\nname = \"gpui\"\nversion = \"0.3.0\"\n\
        dependencies = [\n \"gpui-macros\",\n]\n\n\
        [[package]]\nname = \"gpui-macros\"\nversion = \"0.3.0\"\n\n\
        [[package]]\nname = \"gpuicn\"\nversion = \"0.15.0\"\n\
        source = \"registry+https://github.com/rust-lang/crates.io-index\"\n";

    #[test]
    fn a_package_reads_its_version() {
        assert_eq!(locked(LOCK, "gpui").as_deref(), Some("0.3.0"));
        assert_eq!(locked(LOCK, "gpuicn").as_deref(), Some("0.15.0"));
        // A name is matched whole, not as the start of another.
        assert_eq!(locked(LOCK, "gpui-pre"), None);
        assert_eq!(locked(LOCK, "gpui-macros").as_deref(), Some("0.3.0"));
    }

    #[test]
    fn windows_line_endings_read_the_same() {
        let crlf = LOCK.replace('\n', "\r\n");
        assert_eq!(locked(&crlf, "gpui").as_deref(), Some("0.3.0"));
        assert_eq!(locked(&crlf, "gpuicn").as_deref(), Some("0.15.0"));
    }
}
