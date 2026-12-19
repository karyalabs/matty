//! One allocation in logical pixels for the workspace, its chrome and drawers.
//! Saved divider positions are preferences. Resizing never writes them back.
use super::SPLIT_HANDLE;
use crate::settings::{RIGHT_PANE_MIN, SIDEBAR_MIN};

#[derive(Clone, Copy)]
pub(super) struct Layout {
    pub sidebar_drawer: bool,
    pub sidebar: f32,
    pub body: f32,
    pub channels: f32,
    pub channel_min: f32,
    pub body_min: f32,
    pub minimum: f32,
    pub split: bool,
    pub docked: bool,
    pub panel: f32,
}

impl Layout {
    pub fn fit(
        width: f32,
        scale: f32,
        sidebar: f32,
        pinned: bool,
        right: Option<f32>,
        split: bool,
    ) -> Self {
        // Keep a readable column. A lone conversation gets a little more
        // room before pinning navigation than two explicitly opened views.
        let minimum = 384. * scale.max(1.);
        let pair = minimum * 2. + SPLIT_HANDLE;
        let split = split && width >= pair;
        let channel_min = if split { pair } else { minimum };
        let body_min = channel_min.max(minimum + 48.);
        let sidebar_drawer = width < SIDEBAR_MIN + SPLIT_HANDLE + body_min;
        // On phones the sidebar and overlaid panels are full pages.
        let mobile = gpui_kit::is_mobile();
        let sidebar = if sidebar_drawer && mobile {
            width
        } else if sidebar_drawer {
            sidebar.min(width * 0.9)
        } else {
            sidebar.min(width - body_min - SPLIT_HANDLE)
        };
        let body = if pinned && !sidebar_drawer {
            width - sidebar - SPLIT_HANDLE
        } else {
            width
        };
        let available = body - SPLIT_HANDLE - channel_min;
        let docked = right.is_some() && available >= RIGHT_PANE_MIN;
        let preferred = right.unwrap_or_default();
        let panel = if docked {
            preferred.min(available)
        } else if mobile || width < minimum + 48. {
            width
        } else {
            preferred.min(width - 48.)
        };
        let channels = if docked {
            body - panel - SPLIT_HANDLE
        } else {
            body
        };
        Self {
            sidebar_drawer,
            sidebar,
            body,
            channels,
            channel_min,
            body_min,
            minimum,
            split,
            docked,
            panel,
        }
    }
}
