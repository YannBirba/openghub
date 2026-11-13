//! Subscription bookkeeping (path → subscribers), transport agnostic.

use std::collections::{BTreeMap, BTreeSet};

use crate::PathTemplate;

/// Tracks which subscriber (connection id, channel handle…) listens to which path.
///
/// Subscriptions are normally made on concrete paths (`/profile/active`,
/// `/battery/dev00000000/sleep_timer`). A subscription whose path contains a
/// `%(name)s` placeholder is treated as a template and receives broadcasts
/// for every matching concrete path.
///
/// HYPOTHESIS: G HUB clients always subscribe to concrete paths; template
/// subscriptions are an Open G HUB convenience for in-process consumers.
#[derive(Debug, Clone)]
pub struct SubscriptionRegistry<S: Ord + Clone> {
    exact: BTreeMap<String, BTreeSet<S>>,
    templates: Vec<(PathTemplate, BTreeSet<S>)>,
}

impl<S: Ord + Clone> Default for SubscriptionRegistry<S> {
    fn default() -> Self {
        Self {
            exact: BTreeMap::new(),
            templates: Vec::new(),
        }
    }
}

impl<S: Ord + Clone> SubscriptionRegistry<S> {
    /// Empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a subscription; returns `false` if it already existed.
    /// A path that is an invalid template is registered as an exact path.
    pub fn subscribe(&mut self, path: &str, subscriber: S) -> bool {
        if path.contains("%(") {
            if let Ok(tpl) = PathTemplate::parse(path) {
                if let Some((_, set)) = self.templates.iter_mut().find(|(t, _)| *t == tpl) {
                    return set.insert(subscriber);
                }
                self.templates.push((tpl, BTreeSet::from([subscriber])));
                return true;
            }
        }
        self.exact
            .entry(path.to_owned())
            .or_default()
            .insert(subscriber)
    }

    /// Removes a subscription; returns `true` if it existed.
    pub fn unsubscribe(&mut self, path: &str, subscriber: &S) -> bool {
        if let Some(set) = self.exact.get_mut(path) {
            let removed = set.remove(subscriber);
            if set.is_empty() {
                self.exact.remove(path);
            }
            if removed {
                return true;
            }
        }
        let mut removed = false;
        for (tpl, set) in &mut self.templates {
            if tpl.as_str() == path {
                removed |= set.remove(subscriber);
            }
        }
        self.templates.retain(|(_, set)| !set.is_empty());
        removed
    }

    /// Drops every subscription of `subscriber` (e.g. on disconnect);
    /// returns how many were removed.
    pub fn unsubscribe_all(&mut self, subscriber: &S) -> usize {
        let mut n = 0;
        for set in self.exact.values_mut() {
            n += usize::from(set.remove(subscriber));
        }
        for (_, set) in &mut self.templates {
            n += usize::from(set.remove(subscriber));
        }
        self.exact.retain(|_, set| !set.is_empty());
        self.templates.retain(|(_, set)| !set.is_empty());
        n
    }

    /// Subscribers to notify for a broadcast on the concrete `path`,
    /// deduplicated and in a stable order.
    pub fn subscribers(&self, path: &str) -> Vec<S> {
        let mut out: BTreeSet<S> = self.exact.get(path).cloned().unwrap_or_default();
        for (tpl, set) in &self.templates {
            if tpl.matches(path).is_some() {
                out.extend(set.iter().cloned());
            }
        }
        out.into_iter().collect()
    }

    /// `true` if `subscriber` is subscribed to exactly `path`.
    pub fn is_subscribed(&self, path: &str, subscriber: &S) -> bool {
        self.exact.get(path).is_some_and(|s| s.contains(subscriber))
            || self
                .templates
                .iter()
                .any(|(t, s)| t.as_str() == path && s.contains(subscriber))
    }

    /// Paths (and templates) `subscriber` listens to.
    pub fn paths_of(&self, subscriber: &S) -> Vec<String> {
        let mut out: Vec<String> = self
            .exact
            .iter()
            .filter(|(_, s)| s.contains(subscriber))
            .map(|(p, _)| p.clone())
            .collect();
        out.extend(
            self.templates
                .iter()
                .filter(|(_, s)| s.contains(subscriber))
                .map(|(t, _)| t.as_str().to_owned()),
        );
        out
    }

    /// `true` when nobody is subscribed to anything.
    pub fn is_empty(&self) -> bool {
        self.exact.is_empty() && self.templates.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_subscriptions() {
        let mut reg = SubscriptionRegistry::new();
        assert!(reg.subscribe("/profile/active", 1u32));
        assert!(!reg.subscribe("/profile/active", 1));
        assert!(reg.subscribe("/profile/active", 2));
        assert!(reg.subscribe("/devices/state/changed", 1));
        assert_eq!(reg.subscribers("/profile/active"), vec![1, 2]);
        assert!(reg.subscribers("/other").is_empty());
        assert!(reg.is_subscribed("/profile/active", &2));
        assert!(reg.unsubscribe("/profile/active", &2));
        assert!(!reg.unsubscribe("/profile/active", &2));
        assert_eq!(reg.subscribers("/profile/active"), vec![1]);
        assert_eq!(reg.paths_of(&1).len(), 2);
        assert_eq!(reg.unsubscribe_all(&1), 2);
        assert!(reg.is_empty());
    }

    #[test]
    fn template_subscriptions() {
        let mut reg = SubscriptionRegistry::new();
        assert!(reg.subscribe("/battery/%(id)s/sleep_timer", "ui"));
        assert!(!reg.subscribe("/battery/%(id)s/sleep_timer", "ui"));
        reg.subscribe("/battery/dev00000000/sleep_timer", "ui");
        reg.subscribe("/battery/dev00000000/sleep_timer", "tray");
        assert_eq!(
            reg.subscribers("/battery/dev00000000/sleep_timer"),
            vec!["tray", "ui"]
        );
        assert_eq!(
            reg.subscribers("/battery/dev00000009/sleep_timer"),
            vec!["ui"]
        );
        assert!(reg.is_subscribed("/battery/%(id)s/sleep_timer", &"ui"));
        assert!(reg.unsubscribe("/battery/%(id)s/sleep_timer", &"ui"));
        assert!(reg
            .subscribers("/battery/dev00000009/sleep_timer")
            .is_empty());
        // Invalid templates degrade to exact paths.
        assert!(reg.subscribe("/x/a%(id)s", "ui"));
        assert_eq!(reg.subscribers("/x/a%(id)s"), vec!["ui"]);
        assert_eq!(reg.unsubscribe_all(&"ui"), 2);
        assert_eq!(reg.unsubscribe_all(&"tray"), 1);
        assert!(reg.is_empty());
    }
}
