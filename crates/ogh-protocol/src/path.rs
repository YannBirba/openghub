//! Path templates (`/mouse/%(id)s/info`) and a router built on them.

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use crate::ProtocolError;

/// One `/`-separated segment of a [`PathTemplate`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Segment {
    /// Must match exactly.
    Literal(String),
    /// `%(name)s` placeholder matching any non-empty segment.
    Param(String),
}

/// A path template using the Python-style `%(name)s` placeholders found in
/// the G HUB renderer (`%(id)s` = device id such as `dev00000000`,
/// `%(type)s` in `/multibattery/%(id)s/%(type)s/state`).
///
/// A placeholder must occupy a whole segment; this matches every template
/// observed in the renderer.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PathTemplate {
    raw: String,
    segments: Vec<Segment>,
}

/// Parameters extracted from a concrete path.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PathParams(BTreeMap<String, String>);

impl PathParams {
    /// Empty parameter set.
    pub fn new() -> Self {
        Self::default()
    }

    /// Value of a parameter.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0.get(name).map(String::as_str)
    }

    /// Shortcut for the ubiquitous `%(id)s` parameter.
    pub fn id(&self) -> Option<&str> {
        self.get("id")
    }

    /// Sets a parameter (builder style), used with [`PathTemplate::render`].
    pub fn with(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.0.insert(name.into(), value.into());
        self
    }

    /// Number of parameters.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// `true` when there is no parameter.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Iterates over `(name, value)` pairs in name order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0.iter().map(|(k, v)| (k.as_str(), v.as_str()))
    }
}

fn parse_placeholder(seg: &str) -> Option<&str> {
    seg.strip_prefix("%(")?.strip_suffix(")s")
}

impl PathTemplate {
    /// Parses a template. It must start with `/`; placeholder names must be
    /// non-empty identifiers made of ASCII alphanumerics or `_`.
    pub fn parse(template: &str) -> Result<Self, ProtocolError> {
        let invalid = |reason: &str| ProtocolError::InvalidTemplate {
            template: template.to_owned(),
            reason: reason.to_owned(),
        };
        let rest = template
            .strip_prefix('/')
            .ok_or_else(|| invalid("must start with '/'"))?;
        let mut segments = Vec::new();
        if !rest.is_empty() {
            for seg in rest.split('/') {
                if let Some(name) = parse_placeholder(seg) {
                    if name.is_empty()
                        || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                    {
                        return Err(invalid("invalid placeholder name"));
                    }
                    if segments
                        .iter()
                        .any(|s| matches!(s, Segment::Param(n) if n == name))
                    {
                        return Err(invalid("duplicate placeholder"));
                    }
                    segments.push(Segment::Param(name.to_owned()));
                } else if seg.contains("%(") {
                    return Err(invalid("placeholder must occupy a whole segment"));
                } else {
                    segments.push(Segment::Literal(seg.to_owned()));
                }
            }
        }
        Ok(Self {
            raw: template.to_owned(),
            segments,
        })
    }

    /// Original template text.
    pub fn as_str(&self) -> &str {
        &self.raw
    }

    /// Parsed segments.
    pub fn segments(&self) -> &[Segment] {
        &self.segments
    }

    /// `true` when the template has at least one placeholder.
    pub fn has_params(&self) -> bool {
        self.segments.iter().any(|s| matches!(s, Segment::Param(_)))
    }

    /// Number of literal segments (higher = more specific).
    pub fn specificity(&self) -> usize {
        self.segments
            .iter()
            .filter(|s| matches!(s, Segment::Literal(_)))
            .count()
    }

    /// Matches a concrete path, returning extracted parameters.
    pub fn matches(&self, path: &str) -> Option<PathParams> {
        let rest = path.strip_prefix('/')?;
        let parts: Vec<&str> = if rest.is_empty() {
            Vec::new()
        } else {
            rest.split('/').collect()
        };
        if parts.len() != self.segments.len() {
            return None;
        }
        let mut params = PathParams::new();
        for (seg, part) in self.segments.iter().zip(parts) {
            match seg {
                Segment::Literal(l) if l == part => {}
                Segment::Literal(_) => return None,
                Segment::Param(_) if part.is_empty() => return None,
                Segment::Param(name) => {
                    params.0.insert(name.clone(), part.to_owned());
                }
            }
        }
        Some(params)
    }

    /// Substitutes parameters to obtain a concrete path.
    pub fn render(&self, params: &PathParams) -> Result<String, ProtocolError> {
        let mut out = String::with_capacity(self.raw.len());
        if self.segments.is_empty() {
            out.push('/');
        }
        for seg in &self.segments {
            out.push('/');
            match seg {
                Segment::Literal(l) => out.push_str(l),
                Segment::Param(name) => out.push_str(
                    params
                        .get(name)
                        .ok_or_else(|| ProtocolError::MissingParam(name.clone()))?,
                ),
            }
        }
        Ok(out)
    }
}

impl fmt::Display for PathTemplate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.raw)
    }
}

impl FromStr for PathTemplate {
    type Err = ProtocolError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

/// A successful [`Router::route`] lookup.
#[derive(Debug, Clone, PartialEq)]
pub struct RouteMatch<'a, T> {
    /// Template that matched.
    pub template: &'a PathTemplate,
    /// Value registered for the template.
    pub value: &'a T,
    /// Extracted parameters.
    pub params: PathParams,
}

/// Maps path templates to values (typically handlers).
///
/// When several templates match, the most specific one (most literal
/// segments) wins; ties go to the first registered. A literal path such as
/// `/devices/list` therefore beats `/devices/%(id)s`.
#[derive(Debug, Clone)]
pub struct Router<T> {
    routes: Vec<(PathTemplate, T)>,
}

impl<T> Default for Router<T> {
    fn default() -> Self {
        Self { routes: Vec::new() }
    }
}

impl<T> Router<T> {
    /// Empty router.
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers `value` for `template`, replacing (and returning) any
    /// previous value for the identical template.
    pub fn insert(&mut self, template: &str, value: T) -> Result<Option<T>, ProtocolError> {
        let tpl = PathTemplate::parse(template)?;
        if let Some(slot) = self.routes.iter_mut().find(|(t, _)| *t == tpl) {
            return Ok(Some(std::mem::replace(&mut slot.1, value)));
        }
        self.routes.push((tpl, value));
        Ok(None)
    }

    /// Finds the best route for a concrete path.
    pub fn route(&self, path: &str) -> Option<RouteMatch<'_, T>> {
        let mut best: Option<RouteMatch<'_, T>> = None;
        for (tpl, value) in &self.routes {
            if let Some(params) = tpl.matches(path) {
                let better = best
                    .as_ref()
                    .is_none_or(|b| tpl.specificity() > b.template.specificity());
                if better {
                    best = Some(RouteMatch {
                        template: tpl,
                        value,
                        params,
                    });
                }
            }
        }
        best
    }

    /// Value registered for exactly this template text.
    pub fn get(&self, template: &str) -> Option<&T> {
        self.routes
            .iter()
            .find(|(t, _)| t.as_str() == template)
            .map(|(_, v)| v)
    }

    /// Number of routes.
    pub fn len(&self) -> usize {
        self.routes.len()
    }

    /// `true` when no route is registered.
    pub fn is_empty(&self) -> bool {
        self.routes.is_empty()
    }

    /// Iterates over the registered templates.
    pub fn templates(&self) -> impl Iterator<Item = &PathTemplate> {
        self.routes.iter().map(|(t, _)| t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_match_id() {
        let t = PathTemplate::parse("/mouse/%(id)s/info").unwrap();
        assert!(t.has_params());
        let p = t.matches("/mouse/dev00000000/info").unwrap();
        assert_eq!(p.id(), Some("dev00000000"));
        assert!(t.matches("/mouse/dev00000000/info/x").is_none());
        assert!(t.matches("/mouse//info").is_none());
        assert!(t.matches("/keyboard/dev0/info").is_none());
        assert!(t.matches("mouse/dev0/info").is_none());
    }

    #[test]
    fn two_params() {
        let t = PathTemplate::parse("/multibattery/%(id)s/%(type)s/state").unwrap();
        let p = t.matches("/multibattery/dev00000002/LEFT/state").unwrap();
        assert_eq!(p.get("type"), Some("LEFT"));
        assert_eq!(p.len(), 2);
        assert_eq!(
            t.render(&p).unwrap(),
            "/multibattery/dev00000002/LEFT/state"
        );
        assert!(matches!(
            t.render(&PathParams::new().with("id", "x")),
            Err(ProtocolError::MissingParam(n)) if n == "type"
        ));
    }

    #[test]
    fn root_and_invalid_templates() {
        let root = PathTemplate::parse("/").unwrap();
        assert!(root.matches("/").is_some());
        assert!(root.matches("/x").is_none());
        assert_eq!(root.render(&PathParams::new()).unwrap(), "/");
        for bad in [
            "mouse",
            "/a/x%(id)s",
            "/a/%()s",
            "/a/%(i-d)s",
            "/%(id)s/%(id)s",
        ] {
            assert!(PathTemplate::parse(bad).is_err(), "{bad}");
        }
        let t: PathTemplate = "/a/%(id)s".parse().unwrap();
        assert_eq!(t.to_string(), "/a/%(id)s");
        assert_eq!(t.segments().len(), 2);
    }

    #[test]
    fn router_prefers_specific_routes() {
        let mut r = Router::new();
        r.insert("/devices/%(id)s/blockers", "param").unwrap();
        r.insert("/devices/list", "list").unwrap();
        r.insert("/devices/%(id)s", "dev").unwrap();
        r.insert("/devices/known", "known-a").unwrap();
        assert_eq!(
            r.insert("/devices/known", "known").unwrap(),
            Some("known-a")
        );
        assert_eq!(*r.route("/devices/list").unwrap().value, "list");
        assert_eq!(*r.route("/devices/known").unwrap().value, "known");
        let m = r.route("/devices/dev00000001").unwrap();
        assert_eq!((*m.value, m.params.id()), ("dev", Some("dev00000001")));
        assert_eq!(*r.route("/devices/dev1/blockers").unwrap().value, "param");
        assert!(r.route("/nope").is_none());
        assert_eq!(r.len(), 4);
        assert_eq!(r.get("/devices/list"), Some(&"list"));
        assert!(!r.is_empty());
        assert!(r.insert("bad", "x").is_err());
        assert_eq!(r.templates().count(), 4);
    }
}
