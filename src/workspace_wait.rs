//! Who or what a workspace is waiting for (FORK.md F10).
//!
//! A wait is four workspace metadata tokens, so it travels through the
//! existing `workspace.report_metadata` method and client snapshot without a
//! protocol change. This module owns their meaning: which values are valid,
//! that the user's own choice wins over agents, and that waits, unlike every
//! other metadata token, survive a restart.

use std::collections::HashMap;

const KIND: &str = "waiting";
const WHO: &str = "waiting_for";
const WHY: &str = "waiting_why";
const BY: &str = "waiting_by";
const KEYS: [&str; 4] = [KIND, WHO, WHY, BY];
const BY_MANUAL: &str = "manual";
const BY_AGENT: &str = "agent";

/// The metadata source the workspace right-click menu reports as.
pub(crate) const MANUAL_SOURCE: &str = "user:menu";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WaitKind {
    /// The user has to answer.
    Me,
    /// Somebody else has to answer.
    Other,
    /// Something is scheduled.
    Date,
}

impl WaitKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Me => "me",
            Self::Other => "other",
            Self::Date => "date",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        [Self::Me, Self::Other, Self::Date]
            .into_iter()
            .find(|kind| kind.as_str() == value)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Wait<'a> {
    pub(crate) kind: WaitKind,
    who: Option<&'a str>,
    why: Option<&'a str>,
}

impl<'a> Wait<'a> {
    pub(crate) fn from_tokens(tokens: &'a [(String, String)]) -> Option<Self> {
        let get = |name: &str| {
            tokens
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.as_str())
        };
        Some(Self {
            kind: WaitKind::parse(get(KIND)?)?,
            who: get(WHO),
            why: get(WHY),
        })
    }

    /// `Saul: the exact error`, or whichever half is known.
    pub(crate) fn reason(&self) -> Option<String> {
        match (self.who, self.why) {
            (Some(who), Some(why)) => Some(format!("{who}: {why}")),
            (Some(text), None) | (None, Some(text)) => Some(text.to_owned()),
            (None, None) => None,
        }
    }
}

/// The token patch that sets a wait, or clears it when `kind` is `None`.
/// `text` is what the user typed: `who: why`, or just who or when.
pub(crate) fn token_patch(kind: Option<WaitKind>, text: &str) -> HashMap<String, Option<String>> {
    let (who, why) = text.split_once(": ").unwrap_or((text, ""));
    let value = |text: &str| (!text.trim().is_empty()).then(|| text.trim().to_owned());
    HashMap::from([
        (KIND.to_owned(), kind.map(|kind| kind.as_str().to_owned())),
        (WHO.to_owned(), value(who)),
        (WHY.to_owned(), value(why)),
    ])
}

/// Applies the wait rules to an incoming metadata patch. Returns whether the
/// patch touches the wait at all, or an API error code and message.
pub(crate) fn govern_patch(
    current: &HashMap<String, String>,
    source: &str,
    patch: &mut HashMap<String, Option<String>>,
) -> Result<bool, (&'static str, String)> {
    if !KEYS.iter().any(|key| patch.contains_key(*key)) {
        return Ok(false);
    }
    let manual = source == MANUAL_SOURCE;
    if !manual && current.contains_key(KIND) && current.get(BY).is_some_and(|by| by == BY_MANUAL) {
        return Err((
            "wait_set_by_user",
            "the user set this workspace's wait; only the user can change or clear it".into(),
        ));
    }
    match patch.get(KIND) {
        Some(Some(kind)) if WaitKind::parse(kind).is_some() => {
            // A new wait replaces the old one whole.
            patch.entry(WHO.to_owned()).or_insert(None);
            patch.entry(WHY.to_owned()).or_insert(None);
        }
        Some(None) => {
            for key in KEYS {
                patch.insert(key.to_owned(), None);
            }
            return Ok(true);
        }
        None if current.contains_key(KIND) => {}
        // Clearing what an expired wait left behind.
        None if KEYS
            .iter()
            .all(|key| !matches!(patch.get(*key), Some(Some(_)))) =>
        {
            patch.insert(BY.to_owned(), None);
            return Ok(true);
        }
        _ => {
            return Err((
                "invalid_wait",
                format!("a wait needs the token {KIND} set to me, other or date"),
            ))
        }
    }
    let by = if manual { BY_MANUAL } else { BY_AGENT };
    patch.insert(BY.to_owned(), Some(by.to_owned()));
    Ok(true)
}

/// The wait's tokens alone, for the session file.
pub(crate) fn persistent_tokens(
    tokens: &crate::metadata_tokens::MetadataTokens,
) -> HashMap<String, String> {
    let mut values = tokens.values_without_expiry();
    if !values.contains_key(KIND) {
        return HashMap::new();
    }
    values.retain(|key, _| KEYS.contains(&key.as_str()));
    values
}

pub(crate) fn restored_tokens(
    saved: &HashMap<String, String>,
) -> crate::metadata_tokens::MetadataTokens {
    let mut tokens = crate::metadata_tokens::MetadataTokens::default();
    tokens.patch(
        saved
            .iter()
            .filter(|(key, _)| KEYS.contains(&key.as_str()))
            .map(|(key, value)| (key.clone(), Some(value.clone())))
            .collect(),
        None,
        std::time::Instant::now(),
    );
    tokens
}
