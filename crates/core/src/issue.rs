//! How an issue counts: its kind and priority, and a person's changes to them.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum IssueKind {
    Issue,
    Warning,
    Opportunity,
}

impl IssueKind {
    pub const ALL: [IssueKind; 3] = [IssueKind::Issue, IssueKind::Warning, IssueKind::Opportunity];

    pub fn label(self) -> &'static str {
        match self {
            IssueKind::Issue => "Issue",
            IssueKind::Warning => "Warning",
            IssueKind::Opportunity => "Opportunity",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Priority {
    High,
    Medium,
    Low,
}

impl Priority {
    pub const ALL: [Priority; 3] = [Priority::High, Priority::Medium, Priority::Low];

    pub fn label(self) -> &'static str {
        match self {
            Priority::High => "High",
            Priority::Medium => "Medium",
            Priority::Low => "Low",
        }
    }
}

/// How one issue differs from its built-in settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct IssueChange {
    /// Left out of every list, count and report of issues. Its URLs stay in their tab's filter.
    pub disabled: bool,
    pub kind: Option<IssueKind>,
    pub priority: Option<Priority>,
}

/// The issues a person changed, by the name of their tab and filter (`page_titles:Missing`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct IssueChanges(BTreeMap<String, IssueChange>);

impl IssueChanges {
    pub fn get(&self, issue: &str) -> IssueChange {
        self.0.get(issue).copied().unwrap_or_default()
    }

    /// Changes one issue; a change back to the built-in settings is forgotten.
    pub fn change(&mut self, issue: &str, f: impl FnOnce(&mut IssueChange)) {
        let mut c = self.get(issue);
        f(&mut c);
        if c == IssueChange::default() {
            self.0.remove(issue);
        } else {
            self.0.insert(issue.to_string(), c);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The names of the issues changed.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.0.keys().map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_differs_is_kept() {
        let mut c = IssueChanges::default();
        c.change("h1:Missing", |i| i.priority = Some(Priority::High));
        c.change("h1:Missing", |i| i.disabled = true);
        assert_eq!(c.get("h1:Missing"), IssueChange { disabled: true, kind: None, priority: Some(Priority::High) });
        let saved = serde_json::to_string(&c).expect("saves");
        assert_eq!(serde_json::from_str::<IssueChanges>(&saved).expect("loads"), c);
        c.change("h1:Missing", |i| *i = IssueChange::default());
        assert!(c.is_empty());
    }
}
