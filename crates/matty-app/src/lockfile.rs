//! Reads a package's version from `Cargo.lock`, for `build.rs` to tell
//! About Matty which GPUI and gpuicn a build links. A module of its own so
//! the crate's tests can check it.

/// `name`'s version in `lock`, with the commit a git source is pinned to:
/// `0.3.0 (9bc643af)`. A checkout with Windows line endings reads the same.
pub fn locked(lock: &str, name: &str) -> Option<String> {
    let lock = lock.replace("\r\n", "\n");
    let start = lock.find(&format!("\nname = \"{name}\"\n"))?;
    let package = &lock[start + 1..];
    let package = &package[..package.find("\n\n").unwrap_or(package.len())];
    let field = |key: &str| {
        package.lines().find_map(|line| {
            line.strip_prefix(key)?
                .strip_prefix(" = \"")?
                .strip_suffix('"')
        })
    };
    let version = field("version")?;
    Some(
        match field("source").and_then(|source| source.split_once('#')) {
            Some((source, commit)) if source.starts_with("git+") => {
                format!("{version} ({})", &commit[..commit.len().min(8)])
            }
            _ => version.to_owned(),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::locked;

    const LOCK: &str = "version = 4\n\n\
        [[package]]\nname = \"gpui\"\nversion = \"0.3.0\"\n\
        source = \"git+https://github.com/karyalabs/zed?branch=gpui%2F0.3.0#9bc643af558d0716ea846b1e7379f825dcdb0187\"\n\
        dependencies = [\n \"gpui-macros\",\n]\n\n\
        [[package]]\nname = \"gpui-macros\"\nversion = \"0.3.0\"\n\n\
        [[package]]\nname = \"gpuicn\"\nversion = \"0.15.0\"\n\
        source = \"registry+https://github.com/rust-lang/crates.io-index\"\n";

    #[test]
    fn a_package_reads_with_its_pinned_commit() {
        assert_eq!(locked(LOCK, "gpui").as_deref(), Some("0.3.0 (9bc643af)"));
        assert_eq!(locked(LOCK, "gpuicn").as_deref(), Some("0.15.0"));
        // A name is matched whole, not as the start of another.
        assert_eq!(locked(LOCK, "gpui-pre"), None);
        assert_eq!(locked(LOCK, "gpui-macros").as_deref(), Some("0.3.0"));
    }

    #[test]
    fn windows_line_endings_read_the_same() {
        let crlf = LOCK.replace('\n', "\r\n");
        assert_eq!(locked(&crlf, "gpui").as_deref(), Some("0.3.0 (9bc643af)"));
        assert_eq!(locked(&crlf, "gpuicn").as_deref(), Some("0.15.0"));
    }
}
