//! What the engine does with the server's answers that take more than a few
//! lines: [`Engine::write_loaded`] hands them here.

use matty_api::models::PostList;

use super::*;

impl Engine {
    /// A team's drafts on the server, `all` of them when none was left out.
    /// What changed here since goes there instead.
    pub(super) fn drafts_loaded(
        &mut self,
        team_id: String,
        mut drafts: Vec<Draft>,
        all: bool,
        dirty: &mut Dirty,
    ) -> Result<(), StoreError> {
        drafts.retain(|draft| draft.delete_at == 0);
        let tx = self.store.write()?;
        let me = self.me.as_deref().unwrap_or_default();
        // One on its way to the server is settled by its answer.
        let going = |channel_id: &str, root_id: &str| {
            let key = commands::draft_key(channel_id, root_id);
            self.writing.get(&key).is_some_and(|done| !done.is_closed())
        };
        // From before a change that the server got since.
        let stale = |draft: &Draft| {
            let key = (draft.channel_id.clone(), draft.root_id.clone());
            let told = self.drafts_told.get(&key);
            told.is_some_and(|told| !told.is_older_than(draft))
        };
        // Turned off since the load asked, they stay here.
        let (tell, mut taken) = if drafts_wanted(&tx)? {
            unsent_drafts(&tx, me, &team_id, &mut drafts, !all, going, stale)?
        } else {
            (Vec::new(), Vec::new())
        };
        if all {
            drafts.retain(|draft| !stale(draft));
            taken.append(&mut drafts);
        }
        // The newer copy wins, so a draft typed here while the load
        // ran stays.
        for draft in taken {
            posts::upsert_draft(&tx, &draft)?;
            let stored = posts::draft(&tx, &draft.channel_id, &draft.root_id)?;
            dirty.direct.push(ChangeSet::Draft {
                channel_id: draft.channel_id,
                root_id: draft.root_id,
                draft: stored.map(Arc::new),
                saved_here: false,
            });
        }
        tx.commit()?;
        for write in tell {
            self.write(write, dirty);
        }
        Ok(())
    }

    /// The server heard of a draft as it was `at` a time, or refused it for
    /// good.
    pub(super) fn draft_told(
        &mut self,
        channel_id: String,
        root_id: String,
        at: i64,
        done: bool,
        saved_at: i64,
    ) -> Result<(), StoreError> {
        let tx = self.store.write()?;
        match unsent::kept_draft(&tx, &channel_id, &root_id)? {
            Some(mut kept) if done && kept.at == at => {
                unsent::forget_draft(&tx, &channel_id, &root_id)?;
                kept.at = kept.saved_as(saved_at);
                posts::draft_saved(&tx, &channel_id, &root_id, at, kept.at)?;
                self.drafts_told.insert((channel_id, root_id), kept);
            }
            // Changed since: that change follows this one.
            Some(kept) if done => unsent::keep_draft(&tx, &kept.based_on(saved_at))?,
            _ => {}
        }
        tx.commit()?;
        Ok(())
    }

    /// The posts around one, such as a search result or a link's. The channel
    /// shows them in place of its newest.
    pub(super) fn around_loaded(
        &mut self,
        channel_id: String,
        posts: Option<Box<load::Around>>,
        dirty: &mut Dirty,
    ) -> Result<(), StoreError> {
        let Some(history) = self.history.get_mut(&channel_id) else {
            return Ok(());
        };
        history.loading = false;
        let Some(around) = posts else {
            dirty.direct.push(history.change(&channel_id, true));
            return Ok(());
        };
        let crate::load::Around {
            reply,
            post,
            before,
            after,
        } = *around;
        if let Some((post_id, root_id)) = reply {
            dirty.direct.push(ChangeSet::InThread {
                channel_id: channel_id.clone(),
                post_id,
                root_id,
            });
        }
        let page = before.ordered().chain(after.ordered());
        let from = page.map(|p| p.create_at).fold(post.create_at, i64::min);
        let mut fetched = vec![post];
        fetched.extend(before.posts.into_values());
        fetched.extend(after.posts.into_values());
        let to = fetched.iter().map(|p| p.create_at).max().unwrap_or(0);
        history.at_start = before.prev_post_id.is_empty();
        history.anchor = Some((from, to));
        // A window somewhere else: what was dropped around the old
        // one is no longer next to it.
        history.stored_older = None;
        history.stored_newer = None;
        self.store_posts(&fetched, dirty)?;
        if after.next_post_id.is_empty() {
            self.reach_latest(&channel_id);
            self.bound(&channel_id, false);
        }
        let history = &self.history[&channel_id];
        dirty.direct.push(history.change(&channel_id, false));
        dirty.channels.insert(channel_id);
        Ok(())
    }

    /// A page of a thread's replies, or none when it did not load. `gone` says
    /// that the server has no such thread.
    pub(super) fn thread_loaded(
        &mut self,
        root_id: String,
        list: Option<PostList>,
        older: bool,
        gone: bool,
        dirty: &mut Dirty,
    ) -> Result<(), StoreError> {
        self.fetching.remove(&format!("thread/{root_id}"));
        let open = self.open_threads.contains(&root_id);
        let prepared = !open && self.prepared_threads.contains_key(&root_id);
        if gone && open {
            self.thread_pages
                .entry(root_id.clone())
                .or_default()
                .root_gone = true;
            dirty.threads.insert(root_id.clone());
        }
        let Some(list) = list else {
            // A failed first page leaves the cached thread as it is, and
            // Retry shows where replies are missing.
            self.prepared_threads.remove(&root_id);
            let first = open && !older && !gone;
            if first {
                self.thread_pages.entry(root_id.clone()).or_default();
            }
            let pages = self.thread_pages.get_mut(&root_id);
            if let Some(pages) = pages.filter(|_| older || first) {
                pages.loading = false;
                pages.failed = true;
                dirty.threads.insert(root_id);
            }
            return Ok(());
        };
        let pages = if open {
            Some(self.thread_pages.entry(root_id.clone()).or_default())
        } else {
            let thread = self.prepared_threads.get_mut(&root_id);
            thread.map(|thread| thread.pages.get_or_insert_default())
        };
        if let Some(pages) = pages {
            pages.loading = false;
            pages.failed = false;
            pages.at_start = !list.has_next;
            let oldest = list
                .posts
                .values()
                .filter(|post| post.id != root_id)
                .map(|post| (post.create_at, post.id.clone()))
                .min();
            if let Some(oldest) = oldest {
                pages.floor = Some(match pages.floor.take() {
                    Some(floor) if older => floor.min(oldest),
                    _ => oldest,
                });
            }
            dirty.threads.insert(root_id.clone());
        }
        if prepared {
            dirty.prepared.insert(root_id.clone());
        }
        if !list.posts.is_empty() {
            let tx = self.store.write()?;
            let fetched: Vec<_> = list.posts.into_values().collect();
            posts::insert_posts(&tx, &fetched)?;
            tx.commit()?;
            dirty.threads.insert(root_id);
            // Its reply box says when guests read the channel,
            // whose counts come only when it opens (#1812).
            let channel_id = &fetched[0].channel_id;
            let shown = open || prepared;
            if shown && let Some(stats) = self.early_stats.remove(channel_id) {
                dirty.direct.push(ChangeSet::Stats(stats));
            } else if shown
                && !self.member_counts.contains_key(channel_id)
                && let Some(session) = &self.session
            {
                matty_api::rt::spawn(load::fetch(
                    session.client.clone(),
                    session.user_id.clone(),
                    Fetch::Stats(channel_id.clone()),
                    self.loaded.clone(),
                ));
            }
        }
        Ok(())
    }

    /// What changed in a channel since the cache last followed it.
    pub(super) fn caught_up(
        &mut self,
        channel_id: String,
        list: PostList,
        since: i64,
        newest: i64,
        gap: u64,
        dirty: &mut Dirty,
    ) -> Result<(), StoreError> {
        self.channel_loaded(&channel_id, dirty);
        let tx = self.store.write()?;
        count_missed_replies(&tx, &list, since)?;
        let mut gone = Vec::new();
        for change in list.changes() {
            match change {
                PostChange::Upsert(post) if post.update_at <= since => {
                    if let Some(post) = missed(&tx, post, since)? {
                        events::touch_thread_list(&tx, &post.id, &post.root_id, dirty)?;
                        posts::insert_posts(&tx, &[post])?;
                    }
                }
                PostChange::Upsert(post) => {
                    events::touch_thread_list(&tx, &post.id, &post.root_id, dirty)?;
                    posts::insert_posts(&tx, std::slice::from_ref(post))?;
                    posts::note_seen(&tx, post)?;
                }
                PostChange::Deleted { id, root_id, .. } => {
                    if let Some(post) = list.posts.get(id) {
                        if !root_id.is_empty() {
                            gone.push(post);
                        }
                        // Kept as deleted even when the cache never
                        // had it: an older answer still on its way
                        // may bring it.
                        posts::insert_posts(&tx, std::slice::from_ref(post))?;
                        posts::note_seen(&tx, post)?;
                    }
                    events::touch_thread_list(&tx, id, root_id, dirty)?;
                    let delete_at = list.posts.get(id).map_or(1, |p| p.delete_at);
                    posts::mark_deleted(&tx, id, delete_at)?;
                }
            }
        }
        // Once their roots, which come along, have the server's counts.
        for reply in gone {
            events::touch_thread_list(&tx, &reply.root_id, "", dirty)?;
            posts::missed_reply_deleted(&tx, reply)?;
        }
        if newest > 0 {
            // The channel's time can be past its newest post's, and
            // every resync would ask again.
            posts::advance_since(&tx, &posts::channel_since_key(&channel_id), newest)?;
        }
        tx.commit()?;
        if let Some(session) = &mut self.session {
            session.catch_ups.answered(&channel_id, gap);
        }
        self.peek_again(&channel_id);
        // A thread an unsent reply answers may be among the deleted.
        dirty.outbox.insert(channel_id.clone());
        dirty.channels.insert(channel_id);
        dirty.threads.extend(self.open_threads.iter().cloned());
        Ok(())
    }

    /// A channel changed too much to catch up on, so its newest page takes the
    /// place of what the cache has.
    pub(super) fn start_over(
        &mut self,
        channel_id: String,
        list: PostList,
        asked: Option<i64>,
        newest: i64,
        gap: u64,
        dirty: &mut Dirty,
    ) -> Result<(), StoreError> {
        self.channel_loaded(&channel_id, dirty);
        let caught_up = |s: &Session| s.catch_ups.caught_up(&channel_id);
        if self.session.as_ref().is_some_and(caught_up) {
            // It did meanwhile, as it opened.
            return Ok(());
        }
        let key = posts::channel_since_key(&channel_id);
        // A live event sets the cursor of a channel whose first page is on its
        // way, and that page has all from before it.
        let first = |s: &Session| gap == s.catch_ups.gap && s.catch_ups.first(&channel_id);
        let first = asked.is_none() && self.session.as_ref().is_some_and(first);
        if !first && since(self.store.conn(), &key)? != asked {
            // The cache has moved on. In place of its posts, this
            // page would undo what the cursor says is there, and
            // nothing would ask for it again.
            if let Some(session) = &mut self.session
                && gap == session.catch_ups.gap
            {
                session.catch_ups.failed(&channel_id);
                dirty.catch_up.insert(channel_id);
            }
            return Ok(());
        }
        // Roots older than the page are cached too: those of its
        // replies, which `order` leaves out, and those of followed
        // threads. They wait for older pages, as nothing between
        // them and the page is cached.
        let page = list.order.iter().filter_map(|id| list.posts.get(id));
        let mut oldest = page.clone().map(|post| post.create_at).min();
        // With collapsed threads a page of replies alone shows
        // nothing, and nothing to ask older pages from. It then
        // starts at the newest first message it answers.
        let no_root = || page.clone().all(|post| !post.root_id.is_empty());
        if cached_crt(self.store.conn())? && no_root() {
            let roots = list.posts.values().filter(|post| post.root_id.is_empty());
            oldest = roots.map(|root| root.create_at).max().or(oldest);
        }
        let floor = oldest.filter(|_| !list.prev_post_id.is_empty());
        let tx = self.store.write()?;
        posts::clear_channel(&tx, &channel_id)?;
        let fresh: Vec<_> = list.posts.into_values().collect();
        posts::insert_posts(&tx, &fresh)?;
        for post in &fresh {
            posts::note_seen(&tx, post)?;
        }
        if newest > 0 {
            posts::advance_since(&tx, &key, newest)?;
        }
        tx.commit()?;
        if let Some(session) = &mut self.session
            && session.catch_ups.replaced(&channel_id, gap)
        {
            dirty.catch_up.insert(channel_id.clone());
        }
        self.peek_again(&channel_id);
        self.floors.remove(&channel_id);
        if let Some(oldest) = floor {
            self.floors.insert(channel_id.clone(), oldest - 1);
        }
        // The history on screen was made of posts that are gone.
        if self.history.remove(&channel_id).is_some() {
            dirty.direct.push(ChangeSet::History {
                channel_id: channel_id.clone(),
                at_start: false,
                at_end: true,
                failed: false,
            });
        }
        dirty.channels.insert(channel_id);
        dirty.threads.extend(self.open_threads.iter().cloned());
        Ok(())
    }

    /// The first page of a team's Threads list, with how many there are, or
    /// without a `total` only some threads of it.
    pub(super) fn threads_loaded(
        &mut self,
        team_id: String,
        threads: Vec<UserThread>,
        asked: usize,
        total: Option<i64>,
        counted: bool,
        dirty: &mut Dirty,
    ) -> Result<(), StoreError> {
        self.fetching.remove(&format!("threads/{team_id}"));
        let pages = self.thread_list_pages.entry(team_id.clone()).or_default();
        // A failed refresh leaves the cached list as it is; with
        // nothing cached the list offers Retry.
        pages.failed =
            total.is_none() && posts::threads(self.store.conn(), &team_id, false, 1)?.is_empty();
        pages.total = total.or(pages.total);
        pages.answered |= total.is_some();
        let tx = self.store.write()?;
        let mut shown = threads.clone();
        if total.is_some() {
            self.thread_words.keep(&tx, &team_id, asked, &mut shown)?;
        } else {
            // The answer to a read does not follow what the user
            // unfollowed meanwhile.
            shown = following(&tx, shown)?;
            // Listed, it would be where the next page starts.
            let mut listed = Vec::with_capacity(shown.len());
            for thread in shown {
                if !posts::update_unlisted_thread(&tx, &thread)? {
                    listed.push(thread);
                }
            }
            shown = listed;
        }
        posts::upsert_threads(&tx, &team_id, &shown)?;
        let newest = threads
            .iter()
            .map(|t| t.last_reply_at.max(t.last_viewed_at))
            .max()
            .unwrap_or(0);
        if counted && newest > 0 {
            posts::advance_since(&tx, &posts::threads_since_key(&team_id), newest)?;
        }
        let reads = if total.is_some() {
            unsent_thread_reads(&tx, &team_id, &threads)?
        } else {
            Vec::new()
        };
        tx.commit()?;
        for read in reads {
            // Another team's list may hold a direct message's too.
            if let Write::ReadThread { thread_id, .. } = &read {
                self.thread_words.said(thread_id);
            }
            self.write(read, dirty);
        }
        dirty.thread_lists.insert(team_id);
        Ok(())
    }

    /// A send did not go through. A `transient` failure tries again; any other
    /// shows, and the channel's next send goes.
    pub(super) fn send_failed(
        &mut self,
        pending_post_id: String,
        error: String,
        transient: bool,
        server_fault: bool,
        dirty: &mut Dirty,
    ) -> Result<(), StoreError> {
        tracing::warn!(%pending_post_id, %error, transient, "a send failed");
        let channel_id = self.sent(&pending_post_id);
        // A restarting server also answers with faults, but it
        // drops the socket, and then nothing gives up.
        let connected = self
            .session
            .as_ref()
            .is_some_and(|session| session.online && session.was_connected);
        let transient = if server_fault && connected {
            let (faults, since) = self
                .server_faults
                .entry(pending_post_id.clone())
                .or_insert_with(|| (0, Instant::now()));
            *faults += 1;
            *faults < outbox::SERVER_FAULT_TRIES || since.elapsed() < outbox::SERVER_FAULT_FOR
        } else {
            transient
        };
        if !(transient && server_fault) {
            self.server_faults.remove(&pending_post_id);
        }
        let queued = queue::get(self.store.conn(), &pending_post_id)?;
        match (queued, channel_id) {
            // Still queued, first in line: it goes again after a
            // pause, or when the socket is back.
            (Some(outgoing), Some(channel_id)) if transient => {
                let wait = outbox::backoff(outgoing.attempts);
                send_after(&self.loaded, wait, Loaded::Drain { channel_id });
            }
            (_, channel_id) => {
                outbox::fail(self.store.conn(), &pending_post_id, &error, dirty)?;
                if let Some(channel_id) = channel_id {
                    self.drain(&channel_id, dirty)?;
                }
            }
        }
        Ok(())
    }

    /// The server did not do what was asked: what already showed is taken back.
    /// Without an `error` it was not reached.
    pub(super) fn write_failed(
        &mut self,
        action: &'static str,
        target: String,
        error: Option<String>,
        dirty: &mut Dirty,
    ) -> Result<(), StoreError> {
        if action == "delete scheduled message" {
            match self.sent_early.remove(&target) {
                Some(Early::Goes(post)) if error.is_none() => {
                    self.sent_early.insert(target, Early::Waits(post));
                    self.wake_for_deletes(15_000);
                    return Ok(());
                }
                // It is still there, for the user to delete.
                Some(Early::Goes(post) | Early::Waits(post)) => {
                    dirty.scheduled.push(ScheduledChange::Upsert(post));
                }
                None => {}
            }
            self.cancelling.remove(&target);
        }
        // A held delete the server refused is not tried again; one
        // that did not reach it waits for the next connection
        // (#1542).
        if action == "delete" && self.deleting.remove(&target) {
            if error.is_some() {
                queue::release_delete(self.store.conn(), &target)?;
                publish_held_deletes(self.store.conn(), dirty)?;
            } else {
                self.wake_for_deletes(15_000);
            }
        }
        // Saved shows at once, so a refusal takes it back.
        if matches!(action, "save message" | "unsave message") {
            let preference = Preference {
                user_id: self.me.clone().unwrap_or_default(),
                category: SAVED_CATEGORY.into(),
                name: target.clone(),
                value: "true".into(),
            };
            if action == "save message" {
                sidebar::delete_preferences(self.store.conn(), &[preference])?;
            } else {
                sidebar::upsert_preferences(self.store.conn(), &[preference])?;
            }
            dirty.saved = true;
        }
        // So does following a thread.
        if matches!(action, "follow thread" | "unfollow thread") {
            posts::set_following(self.store.conn(), &target, action == "unfollow thread")?;
            dirty
                .thread_lists
                .extend(self.open_thread_lists.iter().cloned());
        }
        // An edit or delete the view already showed goes back to
        // what the cache holds.
        if matches!(action, "edit" | "delete")
            && let Some(post) = posts::post(self.store.conn(), &target)?
        {
            dirty.channels.insert(post.channel_id);
            if self.open_threads.contains(&post.root_id) {
                dirty.threads.insert(post.root_id);
            } else if self.open_threads.contains(&post.id) {
                dirty.threads.insert(post.id);
            }
        }
        dirty.refused(action, target, error);
        Ok(())
    }

    /// A channel that is new, or changed.
    pub(super) fn keep_channel(
        &mut self,
        mut channel: Box<Channel>,
        member: Option<Box<ChannelMember>>,
        dirty: &mut Dirty,
    ) -> Result<(), StoreError> {
        let tx = self.store.write()?;
        self.read_asks.totals.complete(&tx, &mut channel)?;
        // A group message made a channel leaves every team's
        // messages section.
        let was_direct = sidebar::upsert_channels(&tx, std::slice::from_ref(&*channel))?;
        if let Some(member) = member {
            sidebar::upsert_channel_members(&tx, std::slice::from_ref(&*member))?;
        }
        tx.commit()?;
        // A new channel lands in a category the server picked: for
        // a direct or group message, the messages category of
        // every team.
        dirty.thread_lists.insert(channel.team_id.clone());
        if channel.team_id.is_empty() || was_direct {
            for team_id in cached_team_ids(self.store.conn())? {
                self.fetch(Fetch::Categories(team_id));
            }
            dirty.all_teams = true;
        } else {
            self.fetch(Fetch::Categories(channel.team_id.clone()));
            dirty.teams.insert(channel.team_id.clone());
        }
        dirty.unreads = true;
        dirty.channels.insert(channel.id);
        Ok(())
    }

    /// The WebSocket came up, went down or is being dialled again.
    fn socket_changed(
        &mut self,
        state: ConnectionState,
        dirty: &mut Dirty,
    ) -> Result<(), StoreError> {
        let online = matches!(state, ConnectionState::Connected { .. });
        // Writes name the connection, so the server doesn't send
        // their echo back to it (`Client::with_connection_id`).
        if let ConnectionState::Connected { connection_id } = &state
            && let Some(session) = &mut self.session
        {
            session.client = session.client.with_connection_id(connection_id.as_str());
        }
        // When the server cannot resume, a socket that is up
        // says `Connected` again, with a new id, next to
        // `ResyncRequired`, which catches up. A browser signs in
        // only after its socket opened.
        let mut missed = false;
        if let Some(session) = &mut self.session
            && (online || session.was_connected)
            && !matches!(state, ConnectionState::Connecting)
        {
            let up = session.online && session.was_connected;
            missed = online && (!up || cfg!(target_family = "wasm"));
            // What cost the socket its connection likely cost
            // the requests theirs. A dial that fails says
            // nothing about them.
            let dropped = std::mem::replace(&mut session.online, online) && !online;
            if dropped {
                dirty.channels.extend(session.awaited.iter().cloned());
            }
            if dropped && !std::mem::take(&mut session.moved) {
                session.client.fresh_connections();
            }
        }
        if missed && let Some(session) = &mut self.session {
            session.catch_ups.missed();
            if session.was_connected || session.told_early {
                // Even a resumed stream can miss channel events,
                // so every reconnect catches up (WsSignal docs).
                // So does a first one that took longer than the load.
                dirty.resync = true;
            } else {
                // What was read before the first connection.
                dirty.catch_up.extend(self.on_screen()?);
            }
        }
        if !online {
            // Faults on either side of a restart don't add up.
            self.server_faults.clear();
            // The catch-up after a lost connection answers again.
            if self.session.as_ref().is_some_and(|s| s.was_connected) {
                for pages in self.thread_list_pages.values_mut() {
                    pages.answered = false;
                }
            }
        }
        // A failed outbox write must not leave the UI reconnecting
        // after the socket has already come back.
        dirty.connection(Connection::Socket(state));
        if online && let Some(session) = &mut self.session {
            session.was_connected = true;
            // The server answers now, so an account that did
            // not load does not wait out its pause, nor a try
            // still hanging from before.
            if session.load_failures > 0 && !session.mfa_blocked {
                session.load_waiting = true;
            }
            session.load_again(&self.loaded);
            self.refresh_statuses();
            self.poll_statuses();
            // A request that waits since before the connection
            // was lost may be on a network the phone or laptop
            // left, and would wait out its whole timeout.
            self.send_tasks.retain(|channel_id, (started, task)| {
                let stuck = started.elapsed() > SLOW_SEND && !task.is_finished();
                if stuck {
                    task.abort();
                    self.sending.remove(channel_id);
                }
                !stuck
            });
            // Nor would a file from before get any further.
            self.uploads.retain(|upload_id, upload| {
                let stuck = upload.is_still();
                if stuck {
                    upload.task.abort();
                    let reason = matty_api::ApiError::Timeout.user_reason();
                    dirty.direct.push(ChangeSet::Upload {
                        upload_id: upload_id.clone(),
                        state: UploadState::Failed(reason),
                    });
                }
                !stuck
            });
            // What was written while offline, or before a
            // restart, goes now, channel by channel.
            for channel_id in queue::channels(self.store.conn())? {
                self.drain(&channel_id, dirty)?;
            }
            self.send_held_deletes(dirty)?;
            self.send_held_preferences(dirty);
        }
        Ok(())
    }

    /// What the WebSocket told.
    pub(super) fn socket_signal(
        &mut self,
        signal: WsSignal,
        dirty: &mut Dirty,
    ) -> Result<(), StoreError> {
        match signal {
            WsSignal::State(state) => self.socket_changed(state, dirty)?,
            // After the server could not resume, `Connected` may have
            // caught up already, before the server sent the new
            // connection's events: what came between is in neither.
            WsSignal::Gap { .. } | WsSignal::ResyncRequired => {
                if let Some(session) = &mut self.session {
                    session.catch_ups.missed();
                }
                dirty.resync = true;
            }
            WsSignal::Event(raw) => self.apply_events(vec![WsEvent::decode(&raw)], dirty)?,
        }
        Ok(())
    }
}
