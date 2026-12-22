//! What the channel view and the thread pane share: both show posts over a
//! composer. [`PostEvent`] is what both ask the window to do. The post rows
//! themselves are [`crate::post_row`]'s.

use std::sync::Arc;

use gpui_kit::SharedString;

use crate::attachments::UploadSource;
use crate::channel::{QuoteCopy, RemindAt};
use crate::profile::UserProfile;

/// What the channel view and the thread pane both ask the window to do;
/// each sends it inside its own event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PostEvent {
    /// Offline, the user asked for this action (as sync names it), which
    /// needs the server; nothing changed, and the window says so (#163).
    Offline(&'static str),
    /// The user typed `@` and this much of a name; sync asks the server who
    /// matches and `set_suggested` takes the answer.
    SuggestPeople(SharedString),
    /// "See all" on the composer's scheduled line: the Scheduled tab.
    OpenScheduled,
    /// The user picked, dropped or pasted a file; sync uploads it and
    /// reports back through `set_upload_status`.
    Upload {
        id: SharedString,
        name: SharedString,
        source: UploadSource,
    },
    /// The draft has this link; sync asks the server for its preview and
    /// the window hands it back through `set_link_preview`.
    PreviewLink(SharedString),
    /// The composer's draft changed, after a pause in typing, on leaving
    /// the channel or thread, or on sending; sync stores it (#114).
    SaveDraft(crate::composer_draft::DraftSave),
    /// The user removed a file from the tray before sending.
    CancelUpload(SharedString),
    /// The user asked to upload a failed file again.
    RetryUpload(SharedString),
    /// The user clicked a file on a post; sync opens or downloads it.
    OpenFile(SharedString),
    /// The user asked for a file's public link, to copy.
    CopyPublicLink(SharedString),
    /// Copy image for a file: its original, full resolution, which may
    /// have to be fetched; `preview` is the picture on screen, for the
    /// preview data, which has no server to fetch from.
    CopyImage {
        file: SharedString,
        preview: Option<Arc<gpui_kit::Image>>,
    },
    /// Copy image for a picture already here whole, such as a linked one.
    CopyLoadedImage(Arc<gpui_kit::Image>),
    /// The lightbox opened on these image files; sync fetches their full
    /// size and the window hands them back through `set_full_image`.
    ViewImages(Vec<SharedString>),
    /// The lightbox draws this image file larger than the server's
    /// preview; the window hands its original back through
    /// `set_full_image`.
    ViewOriginal(SharedString),
    /// A short notice for the window to show, such as "nothing to jump to".
    Notice(SharedString),
    /// U on a selected post: unread from this post on (PLAN §4.2); sync
    /// tells the server.
    MarkUnread(SharedString),
    /// "Copy link" on a post: the window puts its permalink on the
    /// clipboard, since only sync knows the server and the team (#133).
    CopyLink(SharedString),
    /// "Copy link with text": the permalink as a Markdown link named by
    /// the post's first line.
    CopyTitledLink { post: SharedString, text: String },
    /// "Open an issue" (#1876): the window fills the user's new-issue
    /// link from the post's text and permalink.
    OpenIssue { post: SharedString, text: String },
    /// "Copy links" on the Select messages bar (#1627): one titled link
    /// per picked post, in channel order.
    CopyTitledLinks(Vec<(SharedString, String)>),
    /// "Copy as quote" on a post: the window adds the permalink (#1530).
    CopyQuote(QuoteCopy),
    /// "Open in browser" on a post Matty cannot draw: the window opens its
    /// permalink (#104).
    OpenInBrowser(SharedString),
    /// Reveal, burn now, or drop a burn-on-read post.
    Burn(crate::burn::BurnRequest),
    /// "View edit history" on one of the user's edited posts (#963).
    OpenEditHistory(SharedString),
    /// The user clicked a link or an entity chip in a message (#103).
    OpenLink(SharedString),
    /// The user chose something an App added (#226).
    App(crate::apps::AppAsk),
    /// The user chose View profile on someone's profile card (#212).
    ViewProfile(UserProfile),
    /// A profile card opened: load the person's custom attributes.
    ProfileShown(SharedString),
    /// "Add to channel" on someone's profile card (#212).
    AddToChannel(UserProfile),
    /// "Reply privately" (#1502): the quote goes into a direct message
    /// with the post's author, with a link back to the post.
    ReplyPrivately {
        user_id: SharedString,
        post: SharedString,
        quote: String,
    },
    /// The user chose Message on someone's profile card.
    OpenDirect {
        user_id: SharedString,
        username: SharedString,
        display_name: SharedString,
    },
    /// The user added or removed their reaction; the view already shows it.
    ToggleReaction {
        post: SharedString,
        emoji: SharedString,
    },
    /// The user saved an edit; the view already shows the new text with
    /// the "Edited" marker.
    SaveEdit {
        post: SharedString,
        text: SharedString,
        /// The ids of the post's files it keeps, when the edit removed or
        /// added some.
        file_ids: Option<Vec<String>>,
        /// The upload ids of the files it adds.
        uploads: Vec<SharedString>,
    },
    /// The user confirmed deleting their post; the view already removed it.
    Delete(SharedString),
    /// Retry a failed send; the view shows it pending again.
    Retry(SharedString),
    /// Delete on a send that never reached the server: sync drops it
    /// from the outbox. The row is already gone.
    Discard(SharedString),
    /// The user wants to forward `post` to another channel (#213).
    Forward(SharedString),
    /// The user wants to move `post`'s thread to another channel, as
    /// licensed servers allow.
    MoveThread(SharedString),
    /// The user wants their own message moved to another channel where the
    /// server can't move threads (#1794): posted there, then deleted here.
    MoveMine(SharedString),
    /// The user wants to report `post` to the team's content reviewers.
    Flag(crate::flag::FlagTarget),
    /// The user pressed an interactive message's button or picked from its
    /// menu (#211).
    PostAction(crate::interactive::ActionChoice),
    /// Take the link preview off the user's own post.
    RemoveLinkPreview(SharedString),
    /// A slash command needs the server or the window (#210).
    Slash(crate::slash::Request),
    /// The user acknowledged a post that asked for it, or took it back
    /// (#220); sync shows it at once.
    Acknowledge {
        post: SharedString,
        acknowledged: bool,
    },
    /// The user dismissed an ephemeral message (#211); the row is gone.
    DismissEphemeral(SharedString),
    /// The user asked to be reminded of `post` (#213).
    Remind { post: SharedString, at: RemindAt },
}
