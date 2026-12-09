mod call;
mod clipboard;
mod config;
mod hotkey;
mod island;
mod media;
mod spring;
mod system;
mod theme;
mod timer;
mod view;

use objc2::sel;
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSMenu, NSMenuItem, NSStatusBar,
    NSVariableStatusItemLength,
};
use objc2_foundation::{MainThreadMarker, NSString};

use crate::call::CallManager;
use crate::island::IslandController;
use crate::media::MediaManager;
use crate::system::SystemMonitor;

fn main() {
    let mtm = MainThreadMarker::new().expect("must run on main thread");

    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);

    let media = MediaManager::new();
    let system = SystemMonitor::new();
    let call = CallManager::new();
    let controller = IslandController::new(mtm, media, system, call);

    let status_bar = NSStatusBar::systemStatusBar();
    let status_item = status_bar.statusItemWithLength(NSVariableStatusItemLength);
    if let Some(button) = status_item.button(mtm) {
        button.setTitle(&NSString::from_str("◉"));
    }

    let menu = NSMenu::new(mtm);

    let title_item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            mtm.alloc::<NSMenuItem>(),
            &NSString::from_str("Rust Dynamic Island"),
            None,
            &NSString::from_str(""),
        )
    };
    title_item.setEnabled(false);
    menu.addItem(&title_item);
    menu.addItem(&NSMenuItem::separatorItem(mtm));

    for (title, action, key) in [
        ("Pin / Unpin Expanded", sel!(toggleExpand:), "e"),
        ("Toggle Demo Music", sel!(toggleDemo:), "d"),
        ("Open System Stats", sel!(openSystemTab:), "s"),
        ("Open Pomodoro Timer", sel!(openTimerTab:), "t"),
        ("Open Clipboard History", sel!(openClipTab:), "c"),
        ("Settings...", sel!(openSettingsTab:), ","),
    ] {
        let item = unsafe {
            let it = NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc::<NSMenuItem>(),
                &NSString::from_str(title),
                Some(action),
                &NSString::from_str(key),
            );
            it.setTarget(Some(&controller));
            it
        };
        menu.addItem(&item);
    }

    menu.addItem(&NSMenuItem::separatorItem(mtm));

    let quit_item = unsafe {
        let item = NSMenuItem::initWithTitle_action_keyEquivalent(
            mtm.alloc::<NSMenuItem>(),
            &NSString::from_str("Quit Dynamic Island"),
            Some(sel!(terminate:)),
            &NSString::from_str("q"),
        );
        item.setTarget(Some(&app));
        item
    };
    menu.addItem(&quit_item);

    status_item.setMenu(Some(&menu));

    println!("🏝️  Rust Dynamic Island (Multi-Tab + 120Hz) is running!");

    let _keep_alive = (status_item, controller);
    app.run();
}
