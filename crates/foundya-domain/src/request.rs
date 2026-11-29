use std::time::{Duration, Instant};

use crate::error::InvalidInput;
use crate::ids::InstanceId;

/// The longest query, in characters.
pub const MAX_QUERY_CHARS: usize = 400;
/// The most instances a visited set holds: a mesh deeper than this is a misconfiguration.
pub const MAX_VISITED: usize = 16;

/// A non-empty query of at most [`MAX_QUERY_CHARS`] characters, without control characters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Query(String);

impl Query {
    /// The trimmed query.
    ///
    /// # Errors
    ///
    /// [`InvalidInput`] when it is empty, too long or holds a control character.
    pub fn new(value: &str) -> Result<Self, InvalidInput> {
        let value = value.trim();
        if value.is_empty() {
            return Err(InvalidInput::new("query", "must not be empty"));
        }
        if value.chars().count() > MAX_QUERY_CHARS {
            return Err(InvalidInput::new("query", "is too long"));
        }
        if value.chars().any(char::is_control) {
            return Err(InvalidInput::new(
                "query",
                "must not hold control characters",
            ));
        }
        Ok(Self(value.to_owned()))
    }

    /// The text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The mesh's loop guard. It travels with the request through the engine port, so a cascade of instances that list
/// each other cannot loop: every instance refuses a request that already visited it, and an upstream adapter refuses
/// to call once no hop is left.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hops {
    remaining: u8,
    visited: Vec<InstanceId>,
}

impl Hops {
    /// A fresh request: `remaining` hops may still be made, and no instance was visited.
    #[must_use]
    pub const fn new(remaining: u8) -> Self {
        Self {
            remaining,
            visited: Vec::new(),
        }
    }

    /// The state a caller sent.
    ///
    /// # Errors
    ///
    /// [`InvalidInput`] when the visited set is longer than [`MAX_VISITED`] or holds an instance twice.
    pub fn from_parts(remaining: u8, visited: Vec<InstanceId>) -> Result<Self, InvalidInput> {
        if visited.len() > MAX_VISITED {
            return Err(InvalidInput::new("hops", "visited too many instances"));
        }
        for (i, v) in visited.iter().enumerate() {
            if visited[..i].contains(v) {
                return Err(InvalidInput::new("hops", "visited holds an instance twice"));
            }
        }
        Ok(Self { remaining, visited })
    }

    /// Hops left: how many more instances an upstream adapter may call.
    #[must_use]
    pub const fn remaining(&self) -> u8 {
        self.remaining
    }

    /// The instances this request has passed through, the first caller first.
    #[must_use]
    pub fn visited(&self) -> &[InstanceId] {
        &self.visited
    }

    /// Whether `me` has already seen this request: a loop.
    #[must_use]
    pub fn has_visited(&self, me: &InstanceId) -> bool {
        self.visited.contains(me)
    }

    /// The state `me` hands to its engines: `me` is visited.
    ///
    /// # Errors
    ///
    /// [`InvalidInput`] when `me` already visited (a loop) or the visited set is full.
    pub fn entered(&self, me: &InstanceId) -> Result<Self, InvalidInput> {
        if self.has_visited(me) {
            return Err(InvalidInput::new(
                "hops",
                "the request already visited this instance",
            ));
        }
        if self.visited.len() >= MAX_VISITED {
            return Err(InvalidInput::new("hops", "visited too many instances"));
        }
        let mut visited = self.visited.clone();
        visited.push(me.clone());
        Ok(Self {
            remaining: self.remaining,
            visited,
        })
    }

    /// The state an upstream adapter sends one hop on, or `None` when no hop is left.
    #[must_use]
    pub fn next_hop(&self) -> Option<Self> {
        let remaining = self.remaining.checked_sub(1)?;
        Some(Self {
            remaining,
            visited: self.visited.clone(),
        })
    }
}

/// The instant by which the whole answer is due. It is the request's, and each hop gets what is left of it: three
/// slow peers each inside their own timeout cannot blow the caller's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Deadline(Instant);

impl Deadline {
    /// `budget` from `now`.
    #[must_use]
    pub fn after(now: Instant, budget: Duration) -> Self {
        Self(now.checked_add(budget).unwrap_or(now))
    }

    /// What is left at `now`; zero once past.
    #[must_use]
    pub fn left(&self, now: Instant) -> Duration {
        self.0.saturating_duration_since(now)
    }

    /// The instant.
    #[must_use]
    pub const fn instant(&self) -> Instant {
        self.0
    }
}

/// What one search asks, as the engines see it.
#[derive(Clone, Debug)]
pub struct SearchRequest {
    /// The query.
    pub query: Query,
    /// The most results wanted from each engine, 1 to 50.
    pub limit: usize,
    /// A BCP 47 language tag such as `en` or `fr`, or `None` for the engine's default.
    pub language: Option<String>,
    /// The loop guard.
    pub hops: Hops,
    /// When the whole answer is due.
    pub deadline: Deadline,
}

impl SearchRequest {
    /// The most results an engine is asked for.
    pub const MAX_LIMIT: usize = 50;

    /// A request. `limit` is clamped to 1 to [`Self::MAX_LIMIT`].
    #[must_use]
    pub fn new(query: Query, limit: usize, hops: Hops, deadline: Deadline) -> Self {
        Self {
            query,
            limit: limit.clamp(1, Self::MAX_LIMIT),
            language: None,
            hops,
            deadline,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(s: &str) -> InstanceId {
        InstanceId::new(s).unwrap()
    }

    #[test]
    fn a_query_is_trimmed_and_bounded() {
        assert_eq!(Query::new("  rust  ").unwrap().as_str(), "rust");
        assert!(Query::new("   ").is_err());
        assert!(Query::new(&"x".repeat(MAX_QUERY_CHARS + 1)).is_err());
        assert!(Query::new("a\nb").is_err());
    }

    #[test]
    fn entering_twice_is_a_loop() {
        let hops = Hops::new(2).entered(&id("a")).unwrap();
        assert!(hops.has_visited(&id("a")));
        assert!(hops.entered(&id("a")).is_err());
        assert!(hops.entered(&id("b")).is_ok());
    }

    #[test]
    fn hops_run_out() {
        let hops = Hops::new(1);
        let next = hops.next_hop().unwrap();
        assert_eq!(next.remaining(), 0);
        assert!(next.next_hop().is_none());
    }

    #[test]
    fn a_visited_set_is_bounded_and_has_no_repeats() {
        assert!(Hops::from_parts(1, vec![id("a"), id("a")]).is_err());
        let many = (0..=MAX_VISITED).map(|i| id(&format!("i{i}"))).collect();
        assert!(Hops::from_parts(1, many).is_err());
    }

    #[test]
    fn a_deadline_runs_down_to_zero() {
        let now = Instant::now();
        let d = Deadline::after(now, Duration::from_secs(2));
        assert_eq!(d.left(now), Duration::from_secs(2));
        assert_eq!(d.left(now + Duration::from_secs(5)), Duration::ZERO);
    }

    #[test]
    fn the_limit_is_clamped() {
        let q = Query::new("x").unwrap();
        let d = Deadline::after(Instant::now(), Duration::from_secs(1));
        assert_eq!(SearchRequest::new(q.clone(), 0, Hops::new(0), d).limit, 1);
        assert_eq!(SearchRequest::new(q, 999, Hops::new(0), d).limit, 50);
    }
}
