//! Notifications on macOS: the notification centre.
//!
//! It takes them only from an app bundle: a program started on its own
//! (`cargo run`) has none, and asking for the centre there ends it. The
//! first notification asks the person for leave; it is shown once they
//! say yes. Answers arrive on the main thread, whose loop the window runs.

use super::{Back, Note, Pressed};
use crate::strings::tr;
use block2::{DynBlock, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{Bool, ProtocolObject};
use objc2::{define_class, msg_send, AnyThread, DefinedClass};
use objc2_foundation::{NSArray, NSBundle, NSError, NSObject, NSObjectProtocol, NSSet, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotification, UNNotificationAction,
    UNNotificationActionOptions, UNNotificationCategory, UNNotificationCategoryOptions,
    UNNotificationDefaultActionIdentifier, UNNotificationDismissActionIdentifier,
    UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationResponse,
    UNNotificationSound, UNUserNotificationCenter, UNUserNotificationCenterDelegate,
};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};

define_class!(
    /// Hears from the centre what was pressed.
    // SAFETY: NSObject asks nothing of its subclasses, and it has no Drop
    #[unsafe(super(NSObject))]
    #[name = "KatlendarNotificationDelegate"]
    #[ivars = Back]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        /// Without this one, nothing is shown while Katlendar is in front.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(
            &self,
            _center: &UNUserNotificationCenter,
            _notification: &UNNotification,
            done: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            done.call((UNNotificationPresentationOptions::Banner
                | UNNotificationPresentationOptions::List
                | UNNotificationPresentationOptions::Sound,));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive(
            &self,
            _center: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            done: &DynBlock<dyn Fn()>,
        ) {
            let key = response.notification().request().identifier().to_string();
            let action = response.actionIdentifier();
            // SAFETY: both are constant strings of the framework
            let (note, closed) = unsafe {
                (
                    UNNotificationDefaultActionIdentifier,
                    UNNotificationDismissActionIdentifier,
                )
            };
            let pressed = if *action == *note {
                Pressed::Note
            } else if *action == *closed {
                Pressed::Closed
            } else {
                Pressed::Button(action.to_string())
            };
            self.ivars().answer(key, pressed, None);
            done.call(());
        }
    }
);

impl Delegate {
    fn new(back: Back) -> Retained<Self> {
        let this = Self::alloc().set_ivars(back);
        // SAFETY: init of NSObject, which takes nothing
        unsafe { msg_send![super(this), init] }
    }
}

/// The centre, for an app in a bundle.
struct Centre {
    centre: Retained<UNUserNotificationCenter>,
    /// kept here: the centre holds it only weakly
    _delegate: Retained<Delegate>,
    /// the sets of buttons made known so far, by name
    sets: RefCell<BTreeMap<String, Retained<UNNotificationCategory>>>,
    shown: RefCell<HashSet<String>>,
}

pub struct Inner {
    centre: Option<Centre>,
    back: Back,
}

impl Inner {
    pub fn start(back: Back) -> Inner {
        let main = NSBundle::mainBundle();
        let bundled =
            main.bundleIdentifier().is_some() && main.bundlePath().to_string().ends_with(".app");
        let centre = bundled.then(|| {
            let centre = UNUserNotificationCenter::currentNotificationCenter();
            let delegate = Delegate::new(back.clone());
            centre.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
            // left by a copy that did not end as it should
            centre.removeAllDeliveredNotifications();
            Centre {
                centre,
                _delegate: delegate,
                sets: Default::default(),
                shown: Default::default(),
            }
        });
        Inner { centre, back }
    }

    pub fn show(&self, note: Note) {
        let Some(c) = &self.centre else {
            self.back.went(Err(tr(
                "Notifications need the Katlendar app; this copy was started without it.",
            )
            .into()));
            return;
        };
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(&note.title));
        content.setBody(&NSString::from_str(&note.body));
        if !note.quiet {
            content.setSound(Some(&UNNotificationSound::defaultSound()));
        }
        content.setCategoryIdentifier(&NSString::from_str(&c.set_of(&note)));
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
            &NSString::from_str(&note.key),
            &content,
            None,
        );
        c.shown.borrow_mut().insert(note.key);
        // asks the first time, and answers at once ever after
        let back = self.back.clone();
        let asked = RcBlock::new(move |granted: Bool, _: *mut NSError| {
            if !granted.as_bool() {
                back.went(Err(tr(
                    "macOS holds Katlendar’s notifications back. Allow them in System Settings › Notifications.",
                )
                .into()));
                return;
            }
            let back = back.clone();
            let added = RcBlock::new(move |e: *mut NSError| {
                // SAFETY: null, or an error that lives through this call
                let e = unsafe { e.as_ref() };
                back.went(e.map_or(Ok(()), |e| Err(e.localizedDescription().to_string())));
            });
            UNUserNotificationCenter::currentNotificationCenter()
                .addNotificationRequest_withCompletionHandler(&request, Some(&added));
        });
        c.centre.requestAuthorizationWithOptions_completionHandler(
            UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
            &asked,
        );
    }

    pub fn withdraw(&self, key: &str) {
        if let Some(c) = &self.centre {
            if c.shown.borrow_mut().remove(key) {
                c.remove(&[key.to_string()]);
            }
        }
    }
}

impl Centre {
    /// The name of a note's set of buttons, made known if it is new.
    fn set_of(&self, note: &Note) -> String {
        let name: Vec<String> = note
            .buttons
            .iter()
            .map(|b| format!("{}:{}", b.id, b.label))
            .collect();
        let name = name.join("|");
        let mut sets = self.sets.borrow_mut();
        if sets.contains_key(&name) {
            return name;
        }
        let actions: Vec<_> = note
            .buttons
            .iter()
            .map(|b| {
                // only opening needs Katlendar in front
                let how = if b.id == super::OPEN {
                    UNNotificationActionOptions::Foreground
                } else {
                    UNNotificationActionOptions::empty()
                };
                UNNotificationAction::actionWithIdentifier_title_options(
                    &NSString::from_str(b.id),
                    &NSString::from_str(&b.label),
                    how,
                )
            })
            .collect();
        let set = UNNotificationCategory::categoryWithIdentifier_actions_intentIdentifiers_options(
            &NSString::from_str(&name),
            &NSArray::from_retained_slice(&actions),
            &NSArray::new(),
            UNNotificationCategoryOptions::CustomDismissAction,
        );
        sets.insert(name.clone(), set);
        let all: Vec<_> = sets.values().cloned().collect();
        self.centre
            .setNotificationCategories(&NSSet::from_retained_slice(&all));
        name
    }

    fn remove(&self, keys: &[String]) {
        let keys: Vec<_> = keys.iter().map(|k| NSString::from_str(k)).collect();
        let keys = NSArray::from_retained_slice(&keys);
        self.centre
            .removePendingNotificationRequestsWithIdentifiers(&keys);
        self.centre
            .removeDeliveredNotificationsWithIdentifiers(&keys);
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        if let Some(c) = &self.centre {
            let keys: Vec<String> = c.shown.borrow().iter().cloned().collect();
            c.remove(&keys);
            c.centre.setDelegate(None);
        }
    }
}
