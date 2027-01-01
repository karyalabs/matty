//! The sidebar's categories: what the user does to them, as the writes that
//! tell the server.

use super::*;

/// Does what the user asked of a category. All but a fold shows once the
/// server has answered.
pub(super) fn command(
    tx: &Db,
    me: Option<&str>,
    connected: bool,
    command: Command,
    dirty: &mut Dirty,
) -> Result<Vec<Write>, StoreError> {
    // The category as `edit` leaves it, unless that changes nothing.
    let edited = |id: &str, edit: &dyn Fn(&mut SidebarCategory) -> bool| {
        let category = sidebar::category(tx, id)?;
        let changed = category.and_then(|mut it| edit(&mut it).then_some(it));
        Ok::<_, StoreError>(Vec::from_iter(changed.map(|it| category_write(me, it))))
    };
    // Its team's categories in the order `edit` leaves them, if it moves any.
    let reordered = |id: &str, edit: &dyn Fn(&mut Vec<String>) -> bool| {
        let Some(category) = sidebar::category(tx, id)? else {
            return Ok(Vec::new());
        };
        let mut order = sidebar::category_order(tx, &category.team_id)?;
        let moved = edit(&mut order);
        let team_id = category.team_id;
        let write = moved.then_some(Write::CategoryOrder { team_id, order });
        Ok::<_, StoreError>(Vec::from_iter(write))
    };
    match command {
        Command::CreateCategory {
            team_id,
            name,
            channel_id,
        } => {
            let category = Box::new(SidebarCategory {
                user_id: me.unwrap_or_default().to_owned(),
                team_id: team_id.clone(),
                kind: "custom".into(),
                display_name: name,
                channel_ids: channel_id.into_iter().collect(),
                ..Default::default()
            });
            Ok(vec![Write::CreateCategory { team_id, category }])
        }
        Command::RenameCategory { category_id, name } => edited(&category_id, &|category| {
            category.display_name.clone_from(&name);
            true
        }),
        // Several move in one write per category: separate moves would each
        // start from the same cached categories and undo one another.
        Command::MoveToCategory {
            channel_ids,
            category_id,
        } => match sidebar::category(tx, &category_id)? {
            Some(category) => move_writes(tx, me, category, &channel_ids),
            None => Ok(Vec::new()),
        },
        Command::MoveCategory { category_id, up } => {
            reordered(&category_id, &|order| step(order, &category_id, up))
        }
        Command::PlaceCategory { category_id, index } => {
            reordered(&category_id, &|order| place(order, &category_id, index))
        }
        Command::MoveChannel {
            category_id,
            channel_id,
            up,
        } => edited(&category_id, &|category| {
            category.sorting = "manual".into();
            step(&mut category.channel_ids, &channel_id, up)
        }),
        Command::SortCategory {
            category_id,
            sorting,
        } => edited(&category_id, &|category| {
            std::mem::replace(&mut category.sorting, sorting.clone()) != sorting
        }),
        Command::MuteCategory { category_id, muted } => edited(&category_id, &|category| {
            std::mem::replace(&mut category.muted, muted) != muted
        }),
        Command::CollapseCategory {
            category_id,
            collapsed,
        } => {
            let Some(category) = sidebar::category(tx, &category_id)? else {
                return Ok(Vec::new());
            };
            // Shown at once, so that closing one and opening it again does
            // not wait for the server. One the server does not get goes with
            // the next load.
            let fold = sidebar::fold_category(tx, &category_id, collapsed)?;
            let team_id = category.team_id;
            dirty.teams.insert(team_id.clone());
            let write = connected.then_some(Write::Fold { team_id, fold });
            Ok(Vec::from_iter(write))
        }
        Command::PlaceChannel {
            source_id,
            channel_id,
            category_id,
            index,
        } => {
            let Some(mut target) = sidebar::category(tx, &category_id)? else {
                return Ok(Vec::new());
            };
            let mut writes = Vec::new();
            let team_id = target.team_id.clone();
            if place(&mut target.channel_ids, &channel_id, index) {
                target.sorting = "manual".into();
                writes.push(category_write(me, target));
            }
            // The server can leave a row dropped into Favorites in its folder
            // too, even if it already sits at `index`.
            if source_id != category_id
                && let Some(mut source) = sidebar::category(tx, &source_id)?
                && source.team_id == team_id
                && source.channel_ids.contains(&channel_id)
            {
                source.channel_ids.retain(|id| id != &channel_id);
                writes.push(category_write(me, source));
            }
            Ok(writes)
        }
        Command::DeleteCategory { category_id } => {
            let category = sidebar::category(tx, &category_id)?;
            let write = category.map(|category| Write::DeleteCategory {
                team_id: category.team_id,
                category_id,
            });
            Ok(Vec::from_iter(write))
        }
        // The engine sends only those above.
        _ => Ok(Vec::new()),
    }
}

/// Swaps `id` with its neighbor above (`up`) or below; false when it is
/// missing or already at that end.
fn step(ids: &mut [String], id: &str, up: bool) -> bool {
    let Some(at) = ids.iter().position(|other| other == id) else {
        return false;
    };
    let to = if up { at.checked_sub(1) } else { Some(at + 1) };
    match to {
        Some(to) if to < ids.len() => {
            ids.swap(at, to);
            true
        }
        _ => false,
    }
}

/// Puts `id` at `index` in `ids` (clamped to the end), taking it out of
/// wherever it was; false when it is already there.
fn place(ids: &mut Vec<String>, id: &str, index: usize) -> bool {
    let before = ids.clone();
    ids.retain(|other| other != id);
    let index = index.min(ids.len());
    ids.insert(index, id.to_owned());
    *ids != before
}

/// The writes that move `channel_ids` to the top of `target`: the category
/// with them first, and every other category of its team that holds one
/// of them without it, as the web app moves a channel
/// (`addChannelToCategory`).
fn move_writes(
    tx: &Db,
    me: Option<&str>,
    mut target: SidebarCategory,
    channel_ids: &[String],
) -> Result<Vec<Write>, StoreError> {
    let target_id = target.id.clone();
    let team_id = target.team_id.clone();
    let mut writes = Vec::new();
    target.channel_ids.retain(|id| !channel_ids.contains(id));
    target.channel_ids.splice(0..0, channel_ids.iter().cloned());
    writes.push(category_write(me, target));
    // The server leaves the channel where it was too when it moves into a
    // built-in category, so the one it leaves is written without it, as
    // the web app does.
    for id in sidebar::category_order(tx, &team_id)? {
        if id == target_id {
            continue;
        }
        if let Some(mut other) = sidebar::category(tx, &id)?
            && other.channel_ids.iter().any(|id| channel_ids.contains(id))
        {
            other.channel_ids.retain(|id| !channel_ids.contains(id));
            writes.push(category_write(me, other));
        }
    }
    Ok(writes)
}

/// The writes that put `channel` in Favorites, or take it out, in each
/// team that lists it: one for a channel, every one for a direct or group
/// message, which shows under them all.
pub(super) fn favorite_writes(
    tx: &Db,
    me: Option<&str>,
    channel: &Channel,
    favorite: bool,
) -> Result<Vec<Write>, StoreError> {
    let mut writes = Vec::new();
    for team_id in teams_of(tx, channel)? {
        writes.extend(team_favorite_writes(tx, me, &team_id, channel, favorite)?);
    }
    Ok(writes)
}

/// [`favorite_writes`] for one team.
/// In: first in Favorites and out of the folder it sat in. Out: Favorites
/// is written without it, and it goes to the end of the category its kind
/// lives in only when no other category holds it, so one a folder holds
/// as well, as favoriting used to leave it, stays there (#2463).
fn team_favorite_writes(
    tx: &Db,
    me: Option<&str>,
    team_id: &str,
    channel: &Channel,
    favorite: bool,
) -> Result<Vec<Write>, StoreError> {
    let home_kind = if matches!(channel.kind.as_str(), "D" | "G") {
        "direct_messages"
    } else {
        "channels"
    };
    let mut favorites = None;
    let mut home = None;
    let mut others = Vec::new();
    for id in sidebar::category_order(tx, team_id)? {
        let Some(category) = sidebar::category(tx, &id)? else {
            continue;
        };
        if category.kind != "favorites" && category.channel_ids.contains(&channel.id) {
            others.push(category.id.clone());
        }
        match category.kind.as_str() {
            "favorites" => favorites = Some(category),
            kind if kind == home_kind => home = Some(category),
            _ => {}
        }
    }
    if favorite {
        let Some(favorites) = favorites else {
            return Ok(Vec::new());
        };
        // Already first in Favorites and nowhere else: nothing to write.
        if favorites.channel_ids.first() == Some(&channel.id) && others.is_empty() {
            return Ok(Vec::new());
        }
        return move_writes(tx, me, favorites, std::slice::from_ref(&channel.id));
    }
    let mut writes = Vec::new();
    if let Some(mut favorites) = favorites
        && favorites.channel_ids.contains(&channel.id)
    {
        favorites.channel_ids.retain(|id| id != &channel.id);
        writes.push(category_write(me, favorites));
    }
    if others.is_empty()
        && let Some(mut home) = home
    {
        home.channel_ids.retain(|id| id != &channel.id);
        home.channel_ids.push(channel.id.clone());
        writes.push(category_write(me, home));
    }
    Ok(writes)
}

/// The teams whose categories hold `channel`: its own, or for a direct or
/// group message, which has none, each team with a category that lists it.
fn teams_of(tx: &Db, channel: &Channel) -> Result<Vec<String>, StoreError> {
    if !channel.team_id.is_empty() {
        return Ok(vec![channel.team_id.clone()]);
    }
    let mut teams = Vec::new();
    for category in sidebar::categories_with_channel(tx, &channel.id)? {
        if !teams.contains(&category.team_id) {
            teams.push(category.team_id);
        }
    }
    Ok(teams)
}

/// Saves `category` back to the server as the user's (`me`).
fn category_write(me: Option<&str>, mut category: SidebarCategory) -> Write {
    category.user_id = me.unwrap_or_default().to_owned();
    Write::UpdateCategory {
        team_id: category.team_id.clone(),
        category: Box::new(category),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A store with the team's categories in `order` and one public
    /// channel, `c1`.
    fn store_with(categories: &[(&str, &str, &[&str])]) -> Store {
        let store = Store::open_in_memory().unwrap();
        let tx = store.conn();
        sidebar::upsert_channels(
            tx,
            &[Channel {
                id: "c1".into(),
                team_id: "t1".into(),
                kind: "O".into(),
                ..Channel::default()
            }],
        )
        .unwrap();
        for (index, (id, kind, channel_ids)) in categories.iter().enumerate() {
            sidebar::upsert_category(
                tx,
                "t1",
                &SidebarCategory {
                    id: (*id).to_owned(),
                    team_id: "t1".into(),
                    kind: (*kind).to_owned(),
                    display_name: (*id).to_owned(),
                    channel_ids: channel_ids.iter().map(|id| (*id).to_owned()).collect(),
                    ..SidebarCategory::default()
                },
                index as i64,
            )
            .unwrap();
        }
        store
    }

    /// The categories the writes carry, as (id, channel ids), in order;
    /// every write must be one.
    fn carried(writes: &[Write]) -> Vec<(String, Vec<String>)> {
        let carried: Vec<_> = writes
            .iter()
            .filter_map(|write| match write {
                Write::UpdateCategory { category, .. } => {
                    Some((category.id.clone(), category.channel_ids.clone()))
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            carried.len(),
            writes.len(),
            "a write that is not a category"
        );
        carried
    }

    #[test]
    fn favoriting_a_channel_in_a_folder_takes_it_out_of_the_folder() {
        let store = store_with(&[
            ("fav", "favorites", &["c2"]),
            ("mine", "custom", &["c1"]),
            ("cat", "channels", &[]),
        ]);
        let tx = store.conn();
        let channel = sidebar::channel(tx, "c1").unwrap().unwrap();
        let writes = favorite_writes(tx, Some("me"), &channel, true).unwrap();
        assert_eq!(
            carried(&writes),
            [
                ("fav".to_owned(), vec!["c1".to_owned(), "c2".to_owned()]),
                ("mine".to_owned(), vec![]),
            ]
        );
        // A preference is not what moves it.
        assert_eq!(
            sidebar::preference(tx, "favorite_channel", "c1").unwrap(),
            None
        );
    }

    #[test]
    fn favoriting_a_favorite_writes_nothing() {
        let store = store_with(&[("fav", "favorites", &["c1"])]);
        let tx = store.conn();
        let channel = sidebar::channel(tx, "c1").unwrap().unwrap();
        assert!(
            favorite_writes(tx, Some("me"), &channel, true)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn unfavoriting_a_channel_puts_it_back_at_the_end_of_its_category() {
        let store = store_with(&[("fav", "favorites", &["c1"]), ("cat", "channels", &["c2"])]);
        let tx = store.conn();
        let channel = sidebar::channel(tx, "c1").unwrap().unwrap();
        let writes = favorite_writes(tx, Some("me"), &channel, false).unwrap();
        assert_eq!(
            carried(&writes),
            [
                ("fav".to_owned(), vec![]),
                ("cat".to_owned(), vec!["c2".to_owned(), "c1".to_owned()]),
            ]
        );
    }

    #[test]
    fn unfavoriting_a_channel_a_folder_holds_too_leaves_it_in_the_folder() {
        // The folder comes first, so the first category holding the
        // channel is not the one it leaves.
        let store = store_with(&[
            ("mine", "custom", &["c1"]),
            ("fav", "favorites", &["c1"]),
            ("cat", "channels", &["c2"]),
        ]);
        let tx = store.conn();
        let channel = sidebar::channel(tx, "c1").unwrap().unwrap();
        let writes = favorite_writes(tx, Some("me"), &channel, false).unwrap();
        assert_eq!(carried(&writes), [("fav".to_owned(), vec![])]);
    }

    #[test]
    fn a_direct_message_without_a_team_is_favorited_in_the_team_of_its_category() {
        let store = Store::open_in_memory().unwrap();
        let tx = store.conn();
        sidebar::upsert_channels(
            tx,
            &[Channel {
                id: "d1".into(),
                kind: "D".into(),
                ..Channel::default()
            }],
        )
        .unwrap();
        let dms = SidebarCategory {
            id: "dms".into(),
            team_id: "t1".into(),
            kind: "direct_messages".into(),
            display_name: "Direct messages".into(),
            channel_ids: vec!["d1".into()],
            ..SidebarCategory::default()
        };
        sidebar::upsert_category(tx, "t1", &dms, 1).unwrap();
        let favorites = SidebarCategory {
            id: "fav".into(),
            team_id: "t1".into(),
            kind: "favorites".into(),
            display_name: "Favorites".into(),
            ..SidebarCategory::default()
        };
        sidebar::upsert_category(tx, "t1", &favorites, 0).unwrap();
        let channel = sidebar::channel(tx, "d1").unwrap().unwrap();
        assert!(channel.team_id.is_empty());
        let writes = favorite_writes(tx, Some("me"), &channel, true).unwrap();
        assert_eq!(
            carried(&writes),
            [
                ("fav".to_owned(), vec!["d1".to_owned()]),
                ("dms".to_owned(), vec![]),
            ]
        );
    }

    #[test]
    fn a_direct_message_is_favorited_in_every_team() {
        let store = Store::open_in_memory().unwrap();
        let tx = store.conn();
        let channel = Channel {
            id: "d1".into(),
            kind: "D".into(),
            ..Channel::default()
        };
        sidebar::upsert_channels(tx, std::slice::from_ref(&channel)).unwrap();
        for team in ["t1", "t2"] {
            for (order, kind) in ["favorites", "direct_messages"].into_iter().enumerate() {
                let category = SidebarCategory {
                    id: format!("{kind}-{team}"),
                    team_id: team.into(),
                    kind: kind.into(),
                    channel_ids: (kind == "direct_messages")
                        .then(|| "d1".to_owned())
                        .into_iter()
                        .collect(),
                    ..SidebarCategory::default()
                };
                sidebar::upsert_category(tx, team, &category, order as i64).unwrap();
            }
        }
        let writes = favorite_writes(tx, Some("me"), &channel, true).unwrap();
        let mut carried = carried(&writes);
        carried.sort();
        let with = |id: &str| (id.to_owned(), vec!["d1".to_owned()]);
        let without = |id: &str| (id.to_owned(), vec![]);
        assert_eq!(
            carried,
            [
                without("direct_messages-t1"),
                without("direct_messages-t2"),
                with("favorites-t1"),
                with("favorites-t2"),
            ]
        );
    }

    #[test]
    fn a_channel_no_category_knows_writes_nothing() {
        let store = store_with(&[]);
        let tx = store.conn();
        let channel = sidebar::channel(tx, "c1").unwrap().unwrap();
        assert!(
            favorite_writes(tx, Some("me"), &channel, true)
                .unwrap()
                .is_empty()
        );
        assert!(
            favorite_writes(tx, Some("me"), &channel, false)
                .unwrap()
                .is_empty()
        );
    }
}
