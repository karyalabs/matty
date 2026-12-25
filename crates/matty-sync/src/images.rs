//! The pictures of a page of posts, fetched a few at a time.
//!
//! All at once they would share the line, so the ones on screen would come
//! no sooner than the rest of the page, and on a slow line none before its
//! request timed out.

use std::collections::VecDeque;
use std::time::Duration;

use matty_api::rt::Instant;

use crate::ImageSize;

/// How many of a page's pictures are fetched at once.
const AT_ONCE: usize = 4;

/// When none of them has landed for this long, the oldest gives up its
/// place: one that hangs must not hold up the pictures behind it. It still
/// shows if it lands after all.
pub(crate) const STALLED: Duration = Duration::from_secs(10);

/// A file's picture: the file and which rendition.
type Picture = (String, ImageSize);

/// The pictures that wait for a place, and those that have one.
#[derive(Debug, Default)]
pub(crate) struct ImageQueue {
    /// The next one first.
    waiting: VecDeque<Picture>,
    /// The oldest first.
    loading: Vec<Picture>,
    /// When a picture last landed or gave up its place.
    moved_at: Option<Instant>,
    /// A look at whether they stall is due.
    watched: bool,
}

impl ImageQueue {
    /// Queues a page's pictures in order, ahead of what waits already: the
    /// page asked for last is the one on screen.
    pub(crate) fn push(&mut self, page: Vec<Picture>) {
        for picture in page.into_iter().rev() {
            self.waiting.push_front(picture);
        }
    }

    /// Takes a picture out of the ones that wait, to fetch it now. False
    /// when it does not wait.
    pub(crate) fn take(&mut self, file_id: &str, size: ImageSize) -> bool {
        let at = (self.waiting.iter()).position(|(id, of)| id == file_id && *of == size);
        at.and_then(|at| self.waiting.remove(at)).is_some()
    }

    /// The next picture to fetch, if one waits and there is a place for it.
    pub(crate) fn next(&mut self) -> Option<Picture> {
        if self.loading.len() >= AT_ONCE {
            return None;
        }
        let next = self.waiting.pop_front()?;
        if self.loading.is_empty() {
            self.moved_at = Some(Instant::now());
        }
        self.loading.push(next.clone());
        Some(next)
    }

    /// The picture came, or could not be had: its place is free.
    pub(crate) fn landed(&mut self, file_id: &str, size: ImageSize) {
        self.loading.retain(|(id, of)| id != file_id || *of != size);
        self.moved_at = Some(Instant::now());
    }

    /// Frees every place, for a new session: what the last one still loads
    /// shows if it lands.
    pub(crate) fn free_places(&mut self) {
        self.loading.clear();
    }

    /// How long until [`Self::unstall`] is due, unless it is coming already
    /// or nothing waits.
    pub(crate) fn watch(&mut self) -> Option<Duration> {
        if self.watched || self.waiting.is_empty() {
            return None;
        }
        self.watched = true;
        let still = self.moved_at.map_or(Duration::ZERO, |at| at.elapsed());
        Some(STALLED.saturating_sub(still))
    }

    /// Frees the oldest picture's place if nothing has moved for
    /// [`STALLED`].
    pub(crate) fn unstall(&mut self) {
        self.watched = false;
        if self.moved_at.is_some_and(|at| at.elapsed() >= STALLED) && !self.loading.is_empty() {
            self.loading.remove(0);
            self.moved_at = Some(Instant::now());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(ids: impl IntoIterator<Item = u32>) -> Vec<Picture> {
        ids.into_iter()
            .map(|id| (id.to_string(), ImageSize::Preview))
            .collect()
    }

    /// Fills the free places and says with which files.
    fn start(queue: &mut ImageQueue) -> Vec<u32> {
        std::iter::from_fn(|| queue.next())
            .map(|(id, _)| id.parse().unwrap())
            .collect()
    }

    #[tokio::test]
    async fn the_page_asked_for_last_goes_first() {
        let mut queue = ImageQueue::default();
        queue.push(page(0..10));
        assert_eq!(start(&mut queue), [0, 1, 2, 3]);
        queue.push(page(20..23));
        assert!(start(&mut queue).is_empty(), "no place is free");
        for (done, next) in [(2, 20), (0, 21), (20, 22), (1, 4), (3, 5)] {
            queue.landed(&done.to_string(), ImageSize::Preview);
            assert_eq!(start(&mut queue), [next]);
        }
        // Another rendition, or one that has no place, frees none.
        queue.landed("4", ImageSize::Original);
        queue.landed("0", ImageSize::Preview);
        assert!(start(&mut queue).is_empty());
        // One the person opens does not wait, and is not fetched again.
        assert!(queue.take("6", ImageSize::Preview));
        assert!(!queue.take("6", ImageSize::Preview));
        queue.landed("4", ImageSize::Preview);
        assert_eq!(start(&mut queue), [7]);
    }

    #[tokio::test(start_paused = true)]
    async fn stalled_pictures_give_up_their_places_one_by_one() {
        let mut queue = ImageQueue::default();
        assert_eq!(queue.watch(), None);
        queue.push(page(0..10));
        start(&mut queue);
        let wait = queue.watch().unwrap();
        assert_eq!((wait, queue.watch()), (STALLED, None));

        // One landed meanwhile: the others have not stalled yet.
        tokio::time::advance(STALLED / 2).await;
        queue.landed("1", ImageSize::Preview);
        assert_eq!(start(&mut queue), [4]);
        tokio::time::advance(STALLED / 2).await;
        queue.unstall();
        assert!(start(&mut queue).is_empty());
        assert_eq!(queue.watch(), Some(STALLED / 2));

        tokio::time::advance(STALLED / 2).await;
        queue.unstall();
        assert_eq!(start(&mut queue), [5]);
        assert_eq!(queue.watch(), Some(STALLED));
        // It lands after all: it had no place to free.
        queue.landed("0", ImageSize::Preview);
        assert!(start(&mut queue).is_empty());

        queue.free_places();
        assert_eq!(start(&mut queue), [6, 7, 8, 9]);
        tokio::time::advance(STALLED).await;
        queue.unstall();
        assert_eq!((start(&mut queue), queue.watch()), (vec![], None));
    }
}
