//! Observe the end of AppKit's asynchronous full-screen transition.
#![allow(unsafe_code)]

use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2_app_kit::{NSView, NSWindowDidExitFullScreenNotification};
use objc2_foundation::{NSNotification, NSNotificationCenter};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

pub(super) struct Observer(Retained<ProtocolObject<dyn NSObjectProtocol>>);

pub(super) fn observe_exit(
    window: &gpui_kit::Window,
    done: async_channel::Sender<()>,
) -> Option<Observer> {
    let RawWindowHandle::AppKit(handle) = HasWindowHandle::window_handle(window).ok()?.as_raw()
    else {
        return None;
    };
    // SAFETY: GPUI lends us its live NSView on the main thread.
    let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    let native = view.window()?;
    let block = RcBlock::new(move |_: NonNull<NSNotification>| {
        let _ = done.try_send(());
    });
    // SAFETY: Filter by the live window. The copied block only signals a
    // channel, so it cannot re-enter GPUI during AppKit's callback.
    let token = unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(NSWindowDidExitFullScreenNotification),
            Some(&native),
            None,
            &block,
        )
    };
    Some(Observer(token))
}

impl Drop for Observer {
    fn drop(&mut self) {
        // SAFETY: This token was registered with the same center above.
        unsafe { NSNotificationCenter::defaultCenter().removeObserver(self.0.as_ref()) };
    }
}
