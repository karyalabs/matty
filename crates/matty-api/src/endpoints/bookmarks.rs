//! Channel bookmarks (#226): `channels/{channel_id}/bookmarks`.

use crate::{
    Client, Result,
    models::{BookmarkPatch, BookmarkUpdate, ChannelBookmark, NewBookmark},
};

endpoints! {
    /// `GET channels/{channel_id}/bookmarks`: the channel's bookmarks, in
    /// no particular order.
    channel_bookmarks(channel_id: &str) -> Vec<ChannelBookmark>
        = get_list("channels/{channel_id}/bookmarks");

    /// `DELETE channels/{channel_id}/bookmarks/{bookmark_id}`: answers
    /// with the bookmark as deleted.
    delete_bookmark(channel_id: &str, bookmark_id: &str) -> ChannelBookmark
        = delete("channels/{channel_id}/bookmarks/{bookmark_id}");

    /// `POST channels/{channel_id}/bookmarks/{bookmark_id}/sort_order`:
    /// moves a bookmark to `index` in the bar; answers with every bookmark
    /// whose place changed.
    sort_bookmark(channel_id: &str, bookmark_id: &str, index: i64) -> Vec<ChannelBookmark>
        = post("channels/{channel_id}/bookmarks/{bookmark_id}/sort_order", &index);
}

impl Client {
    /// `POST channels/{channel_id}/bookmarks`.
    pub async fn create_bookmark(&self, bookmark: &NewBookmark) -> Result<ChannelBookmark> {
        self.post(
            &format!("channels/{}/bookmarks", bookmark.channel_id),
            bookmark,
        )
        .await
    }

    /// `PATCH channels/{channel_id}/bookmarks/{bookmark_id}`.
    pub async fn patch_bookmark(
        &self,
        channel_id: &str,
        bookmark_id: &str,
        patch: &BookmarkPatch,
    ) -> Result<BookmarkUpdate> {
        let path = format!("channels/{channel_id}/bookmarks/{bookmark_id}");
        self.patch(&path, patch).await
    }
}
