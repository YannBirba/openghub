//! macOS status item: `NSStatusItem` in the system status bar.
//!
//! AppKit must run on the main thread, so [`run`] takes it over with
//! `NSApplication::run` (accessory policy: no Dock icon, no menu bar). The
//! glyph is the hexagon character U+2B21, drawn by the system in the menu
//! bar's colour (light and dark appearances). The menu is rebuilt from the
//! model at each click.

use std::cell::OnceCell;
use std::sync::Arc;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSControlStateValueOff, NSControlStateValueOn,
    NSMenu, NSMenuItem, NSStatusBar, NSStatusItem, NSVariableStatusItemLength,
};
use objc2_foundation::{NSObject, NSString};

use super::{TrayItem, TrayModel};
use crate::{InputError, Result};

/// Title of the status item (WHITE HEXAGON).
const GLYPH: &str = "\u{2B21}";

struct Ivars {
    model: Arc<dyn TrayModel>,
    item: OnceCell<Retained<NSStatusItem>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `Target` does
    // not implement Drop.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[name = "OpenGHubTrayTarget"]
    #[ivars = Ivars]
    struct Target;

    impl Target {
        // SAFETY: action method signature (`- (void)x:(id)sender`).
        #[unsafe(method(statusItemClicked:))]
        fn status_item_clicked(&self, _sender: Option<&AnyObject>) {
            let mtm = self.mtm();
            let menu = self.build(&self.ivars().model.menu(), mtm);
            if let Some(item) = self.ivars().item.get() {
                // Deprecated in favour of `menu` + `performClick`, but the
                // only way to rebuild the menu at every opening without a
                // delegate.
                #[allow(deprecated)]
                item.popUpStatusItemMenu(&menu);
            }
        }

        // SAFETY: action method signature (`- (void)x:(id)sender`).
        #[unsafe(method(menuItemClicked:))]
        fn menu_item_clicked(&self, sender: &NSMenuItem) {
            if let Ok(id) = u32::try_from(sender.tag()) {
                self.ivars().model.activate(id);
            }
        }
    }
);

impl Target {
    fn new(model: Arc<dyn TrayModel>, mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            model,
            item: OnceCell::new(),
        });
        // SAFETY: NSObject's `init` signature.
        unsafe { msg_send![super(this), init] }
    }

    fn entry(&self, label: &str, id: u32, mtm: MainThreadMarker) -> Retained<NSMenuItem> {
        // SAFETY: `menuItemClicked:` is implemented by `self`, which the
        // status item keeps alive for the life of the process.
        unsafe {
            let item = NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(label),
                Some(sel!(menuItemClicked:)),
                &NSString::from_str(""),
            );
            item.setTarget(Some(self));
            item.setTag(id as isize);
            item
        }
    }

    fn build(&self, items: &[TrayItem], mtm: MainThreadMarker) -> Retained<NSMenu> {
        let menu = NSMenu::new(mtm);
        for item in items {
            match item {
                TrayItem::Action { id, label, enabled } => {
                    let e = self.entry(label, *id, mtm);
                    e.setEnabled(*enabled);
                    menu.addItem(&e);
                }
                TrayItem::Check { id, label, checked } => {
                    let e = self.entry(label, *id, mtm);
                    e.setState(if *checked {
                        NSControlStateValueOn
                    } else {
                        NSControlStateValueOff
                    });
                    menu.addItem(&e);
                }
                TrayItem::Submenu { label, items } => {
                    let e = self.entry(label, 0, mtm);
                    // SAFETY: clearing the action of an item we own.
                    unsafe { e.setAction(None) };
                    e.setSubmenu(Some(&self.build(items, mtm)));
                    menu.addItem(&e);
                }
                TrayItem::Separator => menu.addItem(&NSMenuItem::separatorItem(mtm)),
            }
        }
        menu
    }
}

/// Shows the status item and runs the application loop (main thread).
pub(super) fn run(model: Arc<dyn TrayModel>) -> Result<()> {
    let mtm = MainThreadMarker::new().ok_or_else(|| {
        InputError::Unsupported("the macOS tray must run on the main thread".into())
    })?;
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let tooltip = model.tooltip();
    let target = Target::new(model, mtm);
    let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
    if let Some(button) = item.button(mtm) {
        button.setTitle(&NSString::from_str(GLYPH));
        button.setToolTip(Some(&NSString::from_str(&tooltip)));
        // SAFETY: `target` implements `statusItemClicked:` and lives as
        // long as the application (kept in `_keep` below).
        unsafe {
            button.setTarget(Some(&target));
            button.setAction(Some(sel!(statusItemClicked:)));
        }
    }
    let _ = target.ivars().item.set(item);
    let _keep = target;
    app.run();
    Ok(())
}
