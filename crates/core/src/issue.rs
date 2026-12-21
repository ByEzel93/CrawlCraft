//! How an issue counts: its kind and priority, and a person's changes to them.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::a11y::{Level, RULES};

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
#[serde(from = "BTreeMap<String, IssueChange>", into = "BTreeMap<String, IssueChange>")]
pub struct IssueChanges(BTreeMap<String, IssueChange>);

/// Response Codes issues that 0.1.7 and before kept for internal and external URLs together.
const ONCE_BOTH_SIDES: [(&str, &str, bool); 8] = [
    ("BlockedByRobots", "Blocked", false),
    ("NoResponse", "NoResponse", true),
    ("ClientError", "ClientError", true),
    ("ServerError", "ServerError", true),
    ("Redirection", "Redirection", false),
    ("Response(None, BlockedResource)", "BlockedResource", true),
    ("Response(None, MetaRefresh)", "MetaRefresh", false),
    ("Response(None, HttpRefresh)", "HttpRefresh", false),
];

impl From<BTreeMap<String, IssueChange>> for IssueChanges {
    /// A change to an issue that is now several goes to each.
    fn from(mut saved: BTreeMap<String, IssueChange>) -> Self {
        for (old, check, external_too) in ONCE_BOTH_SIDES {
            let Some(change) = saved.remove(&format!("response_codes:{old}")) else { continue };
            for side in ["Internal", "External"].into_iter().take(1 + usize::from(external_too)) {
                saved.entry(format!("response_codes:Response(Some({side}), {check})")).or_insert(change);
            }
        }
        // 0.1.9 and before had one accessibility issue for each level.
        for level in Level::ALL {
            let Some(change) = saved.remove(&format!("accessibility:A11yLevel({level:?})")) else { continue };
            for rule in RULES.iter().filter(|r| r.level == level) {
                saved.entry(format!("accessibility:{}", rule.id)).or_insert(change);
            }
        }
        IssueChanges(saved)
    }
}

impl From<IssueChanges> for BTreeMap<String, IssueChange> {
    fn from(c: IssueChanges) -> Self {
        c.0
    }
}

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

    #[test]
    fn changes_saved_for_both_sides_go_to_each() {
        let saved = r#"{"response_codes:ClientError":{"disabled":true},"response_codes:Redirection":{"disabled":true},"h1:Missing":{"disabled":true}}"#;
        let c: IssueChanges = serde_json::from_str(saved).expect("loads");
        let names: Vec<&str> = c.names().collect();
        let side = |s: &str, check: &str| format!("response_codes:Response(Some({s}), {check})");
        assert_eq!(names, ["h1:Missing", &side("External", "ClientError"), &side("Internal", "ClientError"), &side("Internal", "Redirection")]);
        assert!(c.get(&side("External", "ClientError")).disabled);
    }

    #[test]
    fn a_change_saved_for_an_accessibility_level_goes_to_its_rules() {
        let saved = r#"{"accessibility:A11yLevel(Wcag2A)":{"disabled":true},"accessibility:image-alt":{"priority":"Low"}}"#;
        let c: IssueChanges = serde_json::from_str(saved).expect("loads");
        assert!(c.get("accessibility:link-name").disabled);
        assert!(!c.get("accessibility:image-alt").disabled, "a rule's own change stays");
        assert!(!c.get("accessibility:tabindex").disabled, "another level");
        assert!(!c.names().any(|n| n.contains("A11yLevel")));
    }
}
