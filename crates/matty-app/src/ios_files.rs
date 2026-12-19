//! Picking files on iOS, which GPUI's iOS backend does not do yet: the
//! system's document picker, in copy mode, so each file arrives as a path
//! in the app's own sandbox and uploads as any other path does.
#![allow(unsafe_code)] // UIKit through objc2.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_foundation::{NSArray, NSObject, NSObjectProtocol, NSString, NSURL};
use objc2_ui_kit::{
    UIApplication, UIDocumentPickerDelegate, UIDocumentPickerViewController, UIViewController,
    UIWindowScene,
};
use objc2_uniform_type_identifiers::UTType;

use crate::attachments::UploadSource;

/// Shows the document picker for any kind of file. The receiver gets the
/// chosen files once, or nothing when the picker is cancelled.
pub fn pick(multiple: bool) -> async_channel::Receiver<Vec<UploadSource>> {
    let (sender, receiver) = async_channel::bounded(1);
    let Some(mtm) = MainThreadMarker::new() else {
        tracing::warn!("the file picker was asked for off the main thread");
        return receiver;
    };
    let Some(presenter) = top_view_controller(mtm) else {
        tracing::warn!("no window to show the file picker from");
        return receiver;
    };
    let Some(any_file) = UTType::typeWithIdentifier(&NSString::from_str("public.item")) else {
        return receiver;
    };
    let types = NSArray::from_retained_slice(&[any_file]);
    let picker = UIDocumentPickerViewController::initForOpeningContentTypes_asCopy(
        UIDocumentPickerViewController::alloc(mtm),
        &types,
        true,
    );
    picker.setAllowsMultipleSelection(multiple);
    let delegate = Delegate::new(sender, mtm);
    picker.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    // The picker holds its delegate weakly. A pick still open when the next
    // starts loses its sender, and its receiver hears nothing chosen.
    PICKING.with(|picking| picking.replace(Some(delegate)));
    presenter.presentViewController_animated_completion(&picker, true, None);
    receiver
}

thread_local! {
    static PICKING: RefCell<Option<Retained<Delegate>>> = const { RefCell::new(None) };
}

/// The controller on top in the key window, which a new one is shown over.
fn top_view_controller(mtm: MainThreadMarker) -> Option<Retained<UIViewController>> {
    let app = UIApplication::sharedApplication(mtm);
    let window = app
        .connectedScenes()
        .iter()
        .find_map(|scene| scene.downcast::<UIWindowScene>().ok()?.keyWindow())?;
    let mut top = window.rootViewController()?;
    while let Some(shown) = top.presentedViewController() {
        top = shown;
    }
    Some(top)
}

struct Ivars {
    sender: RefCell<Option<async_channel::Sender<Vec<UploadSource>>>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "MattyDocumentPickerDelegate"]
    #[ivars = Ivars]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl UIDocumentPickerDelegate for Delegate {
        #[unsafe(method(documentPicker:didPickDocumentsAtURLs:))]
        fn did_pick(&self, _picker: &UIDocumentPickerViewController, urls: &NSArray<NSURL>) {
            let files = urls
                .iter()
                .filter_map(|url| url.to_file_path())
                .map(UploadSource::Path)
                .collect();
            self.finish(files);
        }

        #[unsafe(method(documentPickerWasCancelled:))]
        fn cancelled(&self, _picker: &UIDocumentPickerViewController) {
            self.finish(Vec::new());
        }
    }
);

impl Delegate {
    fn new(
        sender: async_channel::Sender<Vec<UploadSource>>,
        mtm: MainThreadMarker,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            sender: RefCell::new(Some(sender)),
        });
        unsafe { msg_send![super(this), init] }
    }

    fn finish(&self, files: Vec<UploadSource>) {
        if let Some(sender) = self.ivars().sender.borrow_mut().take() {
            sender.try_send(files).ok();
        }
    }
}
