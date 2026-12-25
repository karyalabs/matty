//! Which files go with a message, over the demo workspace, which has the
//! limits of a server that did not change them.

use super::App;
use crate::api::actions::upload;
use crate::api::attachments::{NewFile, admit_files, file_limits};
use crate::session::DEMO_KEY;

fn files(sizes: &[i64]) -> Vec<NewFile> {
    let names = (1..).map(|number| format!("{number}.txt"));
    names
        .zip(sizes)
        .map(|(name, &size)| NewFile { name, size })
        .collect()
}

#[test]
fn a_file_goes_only_to_the_account_it_is_for() {
    let app = App::open();
    let channel = app.channels().remove(0).id;
    let here = file!().rsplit('/').next().unwrap();
    let path = format!("{}/src/tests/{here}", env!("CARGO_MANIFEST_DIR"));
    let sent = |account: &str| {
        let (id, name) = (account.to_owned(), here.to_owned());
        upload(
            account.into(),
            id,
            channel.clone(),
            path.clone(),
            name,
            0,
            0,
        )
    };
    assert!(!sent("another"));
    assert!(sent(DEMO_KEY));
}

#[test]
fn a_file_that_does_not_fit_stays_out_and_says_why() {
    let _app = App::open();
    let limits = file_limits();
    assert_eq!((limits.count, limits.size), (10, 104_857_600));
    let large = limits.size + 1024 * 1024;

    let all = admit_files(files(&[5, 0]), 0);
    assert_eq!((all.taken, all.note), (vec![true, true], None));
    assert_eq!(admit_files(Vec::new(), 10).note, None);

    let some = admit_files(files(&[large, 5, 5]), 9);
    assert_eq!(some.taken, [false, true, false]);
    assert_eq!(
        some.note.as_deref(),
        Some(
            "1.txt is 101 MB. Files must be under 100 MB. \
             3.txt was not added: a message can carry 10 files."
        )
    );
    let none = admit_files(files(&[large, large, 1, 1]), 10);
    assert_eq!(
        none.note.as_deref(),
        Some(
            "2 files were not added. Files must be under 100 MB. \
             2 files were not added: a message can carry 10 files."
        )
    );
}
