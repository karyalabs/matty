//! Files attached while offline, waiting with their send (#194).

use matty_store::{
    Store,
    outbox::{self, Outgoing, copies_dir},
};

#[test]
fn copies_of_attached_files_go_once_they_are_not_needed() {
    let dir = tempfile::tempdir().unwrap();
    let database = dir.path().join("chat.example.com-u1.sqlite");
    let store = Store::open(&database).unwrap();
    let conn = store.conn();
    let file = |path: std::path::PathBuf| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"png").unwrap();
        path
    };
    let copy = |id: &str| file(copies_dir(&database).join(id).join("shot.png"));
    let (uploaded, discarded) = (copy("tray-1"), copy("tray-2"));
    let own = file(dir.path().join("pictures/ada/own.png"));
    let queue = |id: &str, files: &[&std::path::PathBuf]| {
        let outgoing = Outgoing {
            pending_post_id: id.into(),
            channel_id: "c1".into(),
            local_files: files
                .iter()
                .map(|path| path.display().to_string())
                .collect(),
            ..Outgoing::default()
        };
        outbox::push(conn, &outgoing).unwrap();
    };

    queue("me:1", &[&uploaded, &own]);
    for path in [&uploaded, &own] {
        assert!(path.exists());
        assert!(outbox::file_up(conn, "me:1", path.to_str().unwrap(), "f1").unwrap());
    }
    assert!(!uploaded.exists());
    assert!(discarded.exists());

    queue("me:2", &[&discarded, &own]);
    outbox::remove(conn, "me:2").unwrap();
    assert!(!discarded.exists());
    assert!(own.exists(), "the user's own file stays");
}
