//! Which files a message can carry (#149): how many, and how large.

/// Mattermost's limit on files per post.
pub const MAX_FILE_COUNT: usize = 10;

/// Mattermost's default `MaxFileSize` (100 MB), until the server says.
pub const DEFAULT_MAX_FILE_SIZE: u64 = 104_857_600;

/// Why a file cannot go with a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// It is larger than the server takes.
    TooBig,
    /// The message has all the files it can carry.
    TooMany,
}

/// Which files of these sizes can still go with a message that has `held`
/// files, on a server that takes `max_size` bytes. One answer for each, in
/// their order. A file that is too big takes no place.
pub fn admit(
    sizes: impl IntoIterator<Item = u64>,
    held: usize,
    max_size: u64,
) -> Vec<Result<(), Refusal>> {
    let mut count = held;
    sizes
        .into_iter()
        .map(|size| {
            if size > max_size {
                return Err(Refusal::TooBig);
            }
            if count >= MAX_FILE_COUNT {
                return Err(Refusal::TooMany);
            }
            count += 1;
            Ok(())
        })
        .collect()
}

/// Bytes as "312 B", "2.4 KB", "2.4 MB" or "1.2 GB"; one decimal under ten.
pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64 / 1024.;
    let mut unit = UNITS[0];
    for next in &UNITS[1..] {
        if value.round() < 1024. {
            break;
        }
        value /= 1024.;
        unit = next;
    }
    if (value * 10.).round() < 100. {
        format!("{value:.1} {unit}")
    } else {
        format!("{} {unit}", value.round())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_carries_ten_files_of_the_size_the_server_takes() {
        assert_eq!(
            admit([5, 11, 10], 0, 10),
            [Ok(()), Err(Refusal::TooBig), Ok(())]
        );
        // One that is too big leaves its place to the next.
        assert_eq!(
            admit([1, 11, 1, 1], 8, 10),
            [Ok(()), Err(Refusal::TooBig), Ok(()), Err(Refusal::TooMany)]
        );
        assert_eq!(admit([1], 12, 10), [Err(Refusal::TooMany)]);
        assert!(admit([], 0, 10).is_empty());
    }

    #[test]
    fn sizes_read_like_a_finder_window() {
        assert_eq!(format_size(312), "312 B");
        assert_eq!(format_size(2_500), "2.4 KB");
        assert_eq!(format_size(2_516_582), "2.4 MB");
        assert_eq!(format_size(52_428_800), "50 MB");
        assert_eq!(format_size(1_288_490_189), "1.2 GB");
        assert_eq!(format_size(1_048_575), "1.0 MB");
        assert_eq!(format_size(10_485_759), "10 MB");
    }
}
