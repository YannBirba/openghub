//! F-X-04: global side navigation, G HUB's `ghub-side-navigation` drawer.
//!
//! G HUB's renderer lists Home (`NEW_NAVIGATON_HOME`), Games & applications
//! (`APPLICATION_OVERLAY_APPLICATIONS_TITLE`, opens the overlay), Community,
//! Resources (Logitech G and support links) and Settings
//! (`NEW_NAVIGATION_SETTINGS`). Community and Resources are left out (no
//! Logitech services). The hamburger toggle (`HOME_ARIA_NAVIGATION`) shows
//! only while no overlay covers the page; picking an entry, Escape or a
//! click outside closes the drawer, which slides on the panel spring.

use gpui_kit::assets::IconName;
use gpui_kit::base::spring;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::app::{OpenGHubApp, Route};
use crate::i18n::t;
use crate::theme::{color, elevation, layout, motion, radius, space, text_size};
use crate::widgets::{icon, icon_button};
use crate::widgets::FocusRing;

/// Drawer width.
const DRAWER_W: f32 = 264.0;

/// Entries of the drawer, in G HUB's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavItem {
    Home,
    GamesAndApps,
    Settings,
}

impl NavItem {
    pub const ALL: [NavItem; 3] = [NavItem::Home, NavItem::GamesAndApps, NavItem::Settings];

    /// G HUB's label key (`NEW_NAVIGATON_HOME` is G HUB's own spelling).
    pub fn label_key(self) -> &'static str {
        match self {
            NavItem::Home => "NEW_NAVIGATON_HOME",
            NavItem::GamesAndApps => "APPLICATION_OVERLAY_APPLICATIONS_TITLE",
            NavItem::Settings => "NEW_NAVIGATION_SETTINGS",
        }
    }

    fn icon(self) -> IconName {
        match self {
            NavItem::Home => IconName::House,
            NavItem::GamesAndApps => IconName::Gamepad2,
            NavItem::Settings => IconName::Settings,
        }
    }
}

/// The entry shown as current: the overlay when it is open, else the page
/// (a device page has no entry).
pub fn active_nav(route: &Route, apps_open: bool) -> Option<NavItem> {
    if apps_open {
        return Some(NavItem::GamesAndApps);
    }
    match route {
        Route::Home => Some(NavItem::Home),
        Route::Settings => Some(NavItem::Settings),
        Route::Device(_) => None,
    }
}

impl OpenGHubApp {
    /// Opens or closes the drawer (closing the title bar menus).
    pub fn toggle_nav(&mut self, cx: &mut Context<Self>) {
        self.nav_open = !self.nav_open;
        self.profile_menu_open = false;
        self.notifications_open = false;
        cx.notify();
    }

    /// Goes to `item` and closes the drawer.
    pub fn select_nav(&mut self, item: NavItem, cx: &mut Context<Self>) {
        self.nav_open = false;
        match item {
            NavItem::GamesAndApps => self.open_apps_overlay(cx),
            NavItem::Home | NavItem::Settings => {
                if self.apps.open {
                    self.close_apps_overlay(cx);
                }
                let route = if item == NavItem::Home { Route::Home } else { Route::Settings };
                self.navigate(route, cx);
            }
        }
        cx.notify();
    }

    /// Hamburger button of the title bar; `None` while an overlay is open.
    pub fn render_nav_toggle(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        (!self.apps.open).then(|| {
            icon_button(
                "nav-toggle",
                IconName::Menu,
                t("HOME_ARIA_NAVIGATION"),
                self.nav_open,
                cx.listener(|this, _, _, cx| this.toggle_nav(cx)),
            )
            .into_any_element()
        })
    }

    /// The drawer and its scrim, while open or sliding away.
    pub fn render_nav_drawer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let k = spring(
            ElementId::Name("nav-drawer".into()),
            if self.nav_open { 1.0 } else { 0.0 },
            motion::spring_panel(),
            window,
            cx,
        );
        if !self.nav_open && k <= 0.002 {
            return None;
        }
        let shown = k.clamp(0.0, 1.0);
        let active = active_nav(&self.route, self.apps.open);
        let items = NavItem::ALL.iter().map(|&item| {
            let current = active == Some(item);
            div()
                .id(SharedString::from(format!("nav-{item:?}")))
                .flex()
                .items_center()
                .gap(space::MD)
                .px(space::MD)
                .py(px(10.))
                .rounded(radius::MD)
                .cursor_pointer()
                .focus_ring()
                .text_size(text_size::BODY)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if current { color::accent() } else { color::text_secondary() })
                .when(current, |d| d.bg(color::accent_soft()))
                .hover(|s| s.bg(color::surface_2()).text_color(color::text()))
                .on_click(cx.listener(move |this, _, _, cx| this.select_nav(item, cx)))
                .child(icon(item.icon(), px(18.), if current { color::accent() } else { color::text_secondary() }))
                .child(t(item.label_key()))
        });
        Some(
            div()
                .absolute()
                .top(layout::TOP_BAR_HEIGHT)
                .left_0()
                .bottom_0()
                .w_full()
                .child(
                    div()
                        .id("nav-scrim")
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .bg(color::scrim().opacity(shown))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.nav_open = false;
                                cx.notify();
                            }),
                        ),
                )
                .child(
                    div()
                        .id("nav-drawer")
                        .absolute()
                        .top_0()
                        .bottom_0()
                        // Slides in from the left edge (overshoot clamped:
                        // the drawer never detaches from the edge).
                        .left(px(-DRAWER_W * (1.0 - k).max(0.0)))
                        .w(px(DRAWER_W))
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .p(space::SM)
                        .pt(space::MD)
                        .bg(color::surface())
                        .border_r_1()
                        .border_color(color::border())
                        .shadow(elevation())
                        .occlude()
                        .children(items),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{NavItem, active_nav};
    use crate::app::Route;

    /// F-X-04: G HUB's entries (without Community and Resources), named
    /// with its keys.
    #[test]
    fn entries_follow_g_hub() {
        let keys: Vec<&str> = NavItem::ALL.iter().map(|i| i.label_key()).collect();
        assert_eq!(keys, ["NEW_NAVIGATON_HOME", "APPLICATION_OVERLAY_APPLICATIONS_TITLE", "NEW_NAVIGATION_SETTINGS"]);
        for k in keys.iter().chain(&["HOME_ARIA_NAVIGATION"]) {
            assert!(crate::i18n::has(k), "{k}");
        }
        assert!(!keys.iter().any(|k| k.contains("COMMUNITY") || k.contains("RESOURCES")));
    }

    #[test]
    fn current_entry() {
        assert_eq!(active_nav(&Route::Home, false), Some(NavItem::Home));
        assert_eq!(active_nav(&Route::Settings, false), Some(NavItem::Settings));
        assert_eq!(active_nav(&Route::Device("dev00000000".into()), false), None);
        assert_eq!(active_nav(&Route::Home, true), Some(NavItem::GamesAndApps));
    }
}
