//! What the app can ask for. None of these wait for the server: each one
//! returns at once, and what changed arrives as a [`CoreEvent`].

use std::collections::HashMap;

use flutter_rust_bridge::frb;
use matty_sync::{Command, ImageSize, Listing, Request};

use super::rows::{ChannelRow, CoreEvent, EmojiChoice, LinkStep, NotifyChange};
use crate::frb_generated::StreamSink;
use crate::session::{self, session};

/// Runs once, when Dart calls `RustLib.init()`.
#[frb(init)]
pub fn init_app() {
    flutter_rust_bridge::setup_default_user_utils();
}

/// Opens the made-up demo workspace, which needs no server. The stream it
/// returns to Dart is where every change arrives. Opening again replaces the
/// workspace that was open, so a hot restart starts over.
pub fn open_demo(events: StreamSink<CoreEvent>) -> Result<(), String> {
    session::open_demo(move |event| events.add(event).is_ok())
}

/// Tells the others in a channel, or in the thread `root_id`, that the user is
/// typing. It can be called with every letter: Rust sends what the server
/// allows.
pub fn typing(channel_id: String, root_id: String) {
    session::send(Command::Typing {
        channel_id,
        parent_id: root_id,
    });
}

/// Mutes a channel, or ends that. Muted, it is only unread when someone
/// mentions the user.
pub fn mute_channel(channel_id: String, mute: bool) {
    session().mute_channel(channel_id, mute);
}

/// Changes what a channel notifies the user's phones about.
pub fn change_channel_notify(channel_id: String, change: NotifyChange) {
    session().change_channel_notify(channel_id, change);
}

/// Puts a channel in the user's Favorites, or takes it out.
pub fn favorite_channel(channel_id: String, favorite: bool) {
    session::send(Command::SetFavorite {
        channel_id,
        favorite,
    });
}

/// Shows another team's channels.
pub fn show_team(team_id: String) {
    session().show_team(team_id);
}

/// Starts sending a channel's messages, and marks it read.
pub fn open_channel(channel_id: String) {
    session().open_channel(channel_id);
}

/// Stops sending a channel's messages.
pub fn close_channel(channel_id: String) {
    if let Some(session) = session::current() {
        session.close_channel(channel_id);
    }
}

/// Loads messages from before the oldest one of an open channel.
pub fn load_older(channel_id: String) {
    session::send(Command::LoadOlder { channel_id });
}

/// Loads replies from before the oldest one of an open thread.
pub fn load_older_replies(root_id: String) {
    session::send(Command::LoadOlderReplies { root_id });
}

/// Loads messages from after the newest one shown, when there are any.
pub fn load_newer(channel_id: String) {
    session::send(Command::LoadNewer { channel_id });
}

/// Makes an open channel's messages those around one of them. When that cannot
/// be, `CoreEvent::NotShown` says so.
pub fn show_message(channel_id: String, post_id: String) {
    session::send(Command::LoadAround {
        channel_id,
        post_id,
    });
}

/// Makes an open channel's messages its newest ones again.
pub fn show_newest(channel_id: String) {
    session::send(Command::LoadLatest { channel_id });
}

/// Searches the open team's messages and the user's direct ones. The answer
/// is `CoreEvent::Found`. `utc_offset` is the phone's, in seconds, for terms
/// such as `on:2026-12-24`.
pub fn search(terms: String, page: u32, utc_offset: i32) {
    session().search(terms, page, utc_offset);
}

/// Loads the messages the user saved, which arrive as `CoreEvent::Saved`.
pub fn load_saved() {
    if let Some(session) = session::current() {
        session.load_listing(Listing::Saved);
    }
}

/// Loads the open team's channels, which arrive as `CoreEvent::Directory`.
pub fn browse_channels() {
    session().browse_channels();
}

/// Joins a channel. `CoreEvent::Opened` says when it can be opened.
pub fn join_channel(channel_id: String) {
    session::send(Request::JoinChannel { channel_id });
}

/// Creates a channel in the open team with the user in it.
/// `CoreEvent::Opened` says when it can be opened.
pub fn create_channel(name: String, purpose: String, private: bool) {
    session().create_channel(&name, &purpose, private);
}

/// Changes a channel's name, what it is for and its header. Its address stays.
pub fn change_channel(channel_id: String, name: String, purpose: String, header: String) {
    session::send(Request::PatchChannel {
        channel_id,
        patch: matty_api::ChannelPatch {
            display_name: Some(name.trim().to_owned()),
            purpose: Some(purpose.trim().to_owned()),
            header: Some(header.trim().to_owned()),
            ..Default::default()
        },
    });
}

/// Archives a channel: nobody can write in it any more, and it leaves
/// everyone's list.
pub fn archive_channel(channel_id: String) {
    session::send(Request::ArchiveChannel { channel_id });
}

/// Brings an archived channel back for everyone who was in it.
pub fn unarchive_channel(channel_id: String) {
    session::send(Request::UnarchiveChannel { channel_id });
}

/// Makes a public channel private, or a private one public.
pub fn convert_channel(channel_id: String, private: bool) {
    session::send(Request::SetChannelPrivacy {
        channel_id,
        private,
    });
}

/// Loads a channel's pinned messages, which arrive as `CoreEvent::Pinned`.
pub fn load_pinned(channel_id: String) {
    session::send(Command::LoadListing(Listing::Pinned { channel_id }));
}

/// Loads a channel's newest files, which arrive as `CoreEvent::Files`.
pub fn load_files(channel_id: String) {
    session().load_files(channel_id);
}

/// Leaves a channel.
pub fn leave_channel(channel_id: String) {
    session::send(Request::LeaveChannel { channel_id });
}

/// Loads who is in a channel, which arrives as `CoreEvent::Members`.
pub fn load_members(channel_id: String) {
    session().load_members(channel_id);
}

/// Loads older threads the user follows. `CoreEvent::Activity` brings them.
pub fn load_older_threads() {
    session().load_older_threads();
}

/// Loads who can be added to a channel, which arrives as `CoreEvent::Addable`.
pub fn find_addable(channel_id: String) {
    session().find_addable(channel_id);
}

/// Adds people to a channel. Its members are sent again after that.
pub fn add_members(channel_id: String, user_ids: Vec<String>) {
    session().add_members(channel_id, user_ids);
}

/// Removes someone from a channel. Its members are sent again after that.
pub fn remove_member(channel_id: String, user_id: String) {
    session().remove_member(channel_id, user_id);
}

/// Makes someone an admin of a channel, or no longer one. Its members are sent
/// again after that.
pub fn set_channel_admin(channel_id: String, user_id: String, admin: bool) {
    session::send(Request::SetChannelAdmin {
        channel_id,
        user_id,
        admin,
    });
}

/// Says which conversation the user looks at, so that what arrives there is
/// read: a channel, or the thread that `root_id` starts in it. Both are empty
/// when there is none, or the app is not on screen.
#[frb(sync)]
pub fn look_at(channel_id: String, root_id: String) {
    if let Some(session) = session::current() {
        session.look_at((!channel_id.is_empty()).then_some((channel_id, root_id)));
    }
}

/// Starts sending a thread's messages.
pub fn open_thread(root_id: String) {
    session().open_thread(root_id);
}

/// Stops sending a thread's messages.
pub fn close_thread(root_id: String) {
    if let Some(session) = session::current() {
        session.close_thread(root_id);
    }
}

/// Sends a message, written in Markdown. `root_id` is the thread it replies
/// to, or empty. `file_ids` are what `upload` answered with.
pub fn send_message(channel_id: String, root_id: String, message: String, file_ids: Vec<String>) {
    session::send(Command::SendPost {
        pending_post_id: String::new(),
        channel_id,
        root_id,
        message,
        file_ids,
        local_files: Vec::new(),
        props: HashMap::new(),
        priority: None,
        kind: String::new(),
    });
}

/// Changes a message's text. The row changes once the server has it.
pub fn edit_message(post_id: String, message: String) {
    session::send(Command::EditPost {
        post_id,
        message,
        file_ids: None,
    });
}

/// Deletes a message and its replies, or drops one that was not sent.
pub fn delete_message(post_id: String) {
    session::send(Command::DeletePost { post_id });
}

/// Sends a message that failed again.
pub fn retry_message(post_id: String) {
    session::send(Command::Retry {
        pending_post_id: post_id,
    });
}

/// Adds the user's reaction to a message, or takes it back. `name` is the
/// emoji's Mattermost name, such as `heart`.
pub fn toggle_reaction(post_id: String, name: String) {
    session::send(Command::ToggleReaction {
        post_id,
        emoji_name: name,
    });
}

/// Saves a message for later, or takes it off the saved ones.
pub fn set_saved(post_id: String, saved: bool) {
    session::send(Command::SetSaved { post_id, saved });
}

/// Pins a message to its channel, or takes it off.
pub fn set_pinned(post_id: String, pinned: bool) {
    session::send(Request::SetPinned { post_id, pinned });
}

/// Marks a channel, or a reply's thread, unread from this message on.
pub fn mark_unread(post_id: String) {
    session().mark_unread(post_id);
}

/// Has the server's own bot send the user a message about this one, at a time
/// in seconds since 1970.
pub fn remind_me(post_id: String, at: i64) {
    session::send(Request::SetReminder {
        post_id,
        target_time: at,
    });
}

/// Follows a thread, or stops following it.
pub fn follow_thread(root_id: String, follow: bool) {
    session().follow_thread(root_id, follow);
}

/// Keeps what the user has written so far, with the ids of the files that go
/// with it. Without either there is no draft.
pub fn save_draft(channel_id: String, root_id: String, text: String, file_ids: Vec<String>) {
    session::send(Command::SaveDraft {
        channel_id,
        root_id,
        message: text,
        file_ids,
    });
}

/// Asks for everyone the user can write to, who arrive as
/// `CoreEvent::People`.
pub fn load_people() {
    session().load_people();
}

/// The user's direct message with someone. When there is none yet, it is
/// made, and arrives as `CoreEvent::Opened`.
#[frb(sync)]
pub fn message_person(user_id: String) -> Option<ChannelRow> {
    session().message_person(user_id)
}

/// The web address of a message.
#[frb(sync)]
pub fn link_to(post_id: String) -> String {
    session().link_to(&post_id)
}

/// Every emoji, the server's own first.
#[frb(sync)]
pub fn emoji_choices() -> Vec<EmojiChoice> {
    session().emoji_choices()
}

/// What to do with a link someone tapped, which can be a `Span`'s.
#[frb(sync)]
pub fn follow_link(url: String) -> LinkStep {
    session().follow_link(url)
}

/// Loads an attached image or one on the web, which arrives as
/// `CoreEvent::Image`.
pub fn load_image(file_id: String, animated: bool) {
    if session::is_web_page(&file_id) {
        session::send(Command::LoadRemoteImage { url: file_id });
        return;
    }
    session::send(Command::LoadImage {
        file_id,
        size: if animated {
            ImageSize::Original
        } else {
            ImageSize::Preview
        },
    });
}

/// Uploads the file at `path` for a message in a channel. How it goes arrives
/// as `CoreEvent::Upload` with this `id`, which the app makes up. False when
/// the phone cannot read it. `width` and `height` are a picture's, and 0 for
/// anything else.
pub fn upload(
    id: String,
    channel_id: String,
    path: String,
    name: String,
    width: i32,
    height: i32,
) -> bool {
    // Another account can open while a large file is read.
    let session = session();
    let Ok(file) = std::fs::metadata(&path) else {
        return false;
    };
    // Reading a long video whole can take more memory than the phone has.
    if !session.takes_file(&id, file.len()) {
        return true;
    }
    let Ok(bytes) = std::fs::read(path) else {
        return false;
    };
    session.upload(id, channel_id, name, bytes, (width, height));
    true
}

/// Stops an upload.
pub fn cancel_upload(id: String) {
    session::send(Command::CancelUpload { upload_id: id });
}

/// Fetches an attached file, to open in another app. How it goes arrives as
/// `CoreEvent::Download`. The phone keeps it until Matty starts again.
pub fn download(file_id: String, name: String) {
    session().download(file_id, name);
}
