//! macOS notifications through UNUserNotificationCenter.
//!
//! The notification plugin delivers through the deprecated NSUserNotificationCenter, which no
//! longer reaches Notification Center on current macOS (macOS 27: delivered locally, never shown,
//! the app is never registered). This uses the supported API: permission is requested on first
//! use (system prompt «“Fazo” would like to send you notifications»), a click brings the window
//! to the front. Other platforms keep using the plugin.

use std::sync::OnceLock;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, AllocAnyThread};
use objc2_foundation::{NSBundle, NSError, NSString, NSUUID};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotification, UNNotificationPresentationOptions,
    UNNotificationRequest, UNNotificationResponse, UNNotificationSound, UNUserNotificationCenter,
    UNUserNotificationCenterDelegate,
};
use tauri::AppHandle;

static APP: OnceLock<AppHandle> = OnceLock::new();

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "FazoNotificationDelegate"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        // Shown as a banner even while Fazo is the active app; the site decides when to notify.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(
            &self,
            _center: &UNUserNotificationCenter,
            _notification: &UNNotification,
            handler: &block2::DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            handler.call((UNNotificationPresentationOptions::Banner
                | UNNotificationPresentationOptions::List
                | UNNotificationPresentationOptions::Sound,));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive(
            &self,
            _center: &UNUserNotificationCenter,
            _response: &UNNotificationResponse,
            handler: &block2::DynBlock<dyn Fn()>,
        ) {
            log::info!("notification clicked");
            if let Some(app) = APP.get() {
                let handle = app.clone();
                let _ = app.run_on_main_thread(move || crate::show_main(&handle));
            }
            handler.call(());
        }
    }
);

/// UNUserNotificationCenter needs a real app bundle (it raises for a bare `cargo run` binary).
pub fn available() -> bool {
    let bundle = NSBundle::mainBundle();
    bundle.bundleIdentifier().is_some() && bundle.bundlePath().to_string().ends_with(".app")
}

/// Installs the click handler. Call once, on the main thread, at startup.
pub fn init(app: &AppHandle) {
    if !available() {
        return;
    }
    let _ = APP.set(app.clone());
    let delegate: Retained<Delegate> = unsafe { msg_send![Delegate::alloc(), init] };
    UNUserNotificationCenter::currentNotificationCenter().setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    // The center keeps a weak reference; the delegate lives as long as the app.
    std::mem::forget(delegate);
}

pub fn show(title: &str, body: &str) {
    let title = title.to_owned();
    let body = body.to_owned();
    let post = RcBlock::new(move |granted: Bool, error: *mut NSError| {
        if !error.is_null() {
            let description = unsafe { (*error).localizedDescription() };
            log::warn!("notification permission error: {description}");
        }
        if !granted.as_bool() {
            log::warn!("notifications are not allowed for Fazo (System Settings → Notifications)");
            return;
        }
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(&title));
        if !body.is_empty() {
            content.setBody(&NSString::from_str(&body));
        }
        content.setSound(Some(&UNNotificationSound::defaultSound()));
        let identifier = NSUUID::new().UUIDString();
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(&identifier, &content, None);
        let done = RcBlock::new(|error: *mut NSError| {
            if error.is_null() {
                log::info!("notification delivered");
            } else {
                let description = unsafe { (*error).localizedDescription() };
                log::warn!("notification failed: {description}");
            }
        });
        UNUserNotificationCenter::currentNotificationCenter()
            .addNotificationRequest_withCompletionHandler(&request, Some(&done));
    });
    // Asks once (first use); later calls answer immediately with the stored decision.
    UNUserNotificationCenter::currentNotificationCenter().requestAuthorizationWithOptions_completionHandler(
        UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
        &post,
    );
}
