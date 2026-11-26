//! Min's bang catalog: built-in search and command bangs, user-defined bangs,
//! `!` autocomplete (usage-ranked) and Enter resolution.

use super::{Suggestion, SuggestionKind, SuggestionPlugin, encode_component, encode_query};
use std::collections::BTreeMap;

/// Built-in `!bang` shortcuts (the offline subset of Min's bangs plugin).
pub struct BangPlugin;

struct Bang {
    prefix: &'static str,
    name: &'static str,
    url: fn(&str) -> String,
}

fn wikipedia(query: &str) -> String {
    format!(
        "https://en.wikipedia.org/w/index.php?search={}",
        encode_query(query)
    )
}
fn github(query: &str) -> String {
    format!("https://github.com/search?q={}", encode_query(query))
}
fn npm(query: &str) -> String {
    format!("https://www.npmjs.com/search?q={}", encode_query(query))
}
fn crates(query: &str) -> String {
    format!("https://crates.io/search?q={}", encode_query(query))
}
fn youtube(query: &str) -> String {
    format!(
        "https://www.youtube.com/results?search_query={}",
        encode_query(query)
    )
}
fn mdn(query: &str) -> String {
    format!(
        "https://developer.mozilla.org/en-US/search?q={}",
        encode_query(query)
    )
}

const BANGS: &[Bang] = &[
    Bang {
        prefix: "!w",
        name: "Wikipedia",
        url: wikipedia,
    },
    Bang {
        prefix: "!wiki",
        name: "Wikipedia",
        url: wikipedia,
    },
    Bang {
        prefix: "!gh",
        name: "GitHub",
        url: github,
    },
    Bang {
        prefix: "!npm",
        name: "npm",
        url: npm,
    },
    Bang {
        prefix: "!crates",
        name: "crates.io",
        url: crates,
    },
    Bang {
        prefix: "!yt",
        name: "YouTube",
        url: youtube,
    },
    Bang {
        prefix: "!mdn",
        name: "MDN",
        url: mdn,
    },
];

impl SuggestionPlugin for BangPlugin {
    fn suggestions(&self, query: &str, _limit: usize) -> Vec<Suggestion> {
        let text = query.trim();
        let mut parts = text.splitn(2, char::is_whitespace);
        let phrase = parts.next().unwrap_or_default();
        let argument = parts.next().unwrap_or_default().trim();
        if !text.starts_with('!') || argument.is_empty() {
            return Vec::new();
        }
        let Some((_, name)) = search_bangs().find(|(prefix, _)| *prefix == phrase) else {
            return Vec::new();
        };
        vec![Suggestion {
            title: format!("Search {name} for “{argument}”"),
            url: search_bang_url(phrase, argument).unwrap_or_default(),
            kind: SuggestionKind::Bang,
        }]
    }
}

fn search_bang(phrase: &str) -> Option<&'static Bang> {
    BANGS.iter().find(|bang| bang.prefix == phrase)
}

/// Every built-in search bang as `(phrase, display name)`.
pub fn search_bangs() -> impl Iterator<Item = (&'static str, &'static str)> {
    BANGS.iter().map(|bang| (bang.prefix, bang.name))
}

/// URL for a built-in search bang; `None` when the phrase is unknown.
pub fn search_bang_url(phrase: &str, argument: &str) -> Option<String> {
    search_bang(phrase).map(|bang| (bang.url)(argument))
}

/// Built-in command bangs: the offline subset of Min's `customBangs.js`
/// (`!settings`, `!back`, `!forward`, `!history`, …).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BangCommand {
    Back,
    Forward,
    NewTask,
    AddBookmark,
    ClearHistory,
    Settings,
    ShowHistory,
    ShowBookmarks,
    /// `!task [name or number]`: switch task, or open the task sheet.
    SwitchTask,
    /// `!movetotask [name]`: move the active tab to a task, creating one if needed.
    MoveToTask,
    /// `!closetask [name or number]`: close a task (the current one by default).
    CloseTask,
    /// `!nametask <name>`: rename the current task.
    NameTask,
}

impl BangCommand {
    /// Argument-taking commands fill the editor after the autocomplete click
    /// (`!task `) instead of running immediately, like Min's `showSuggestions`.
    pub fn takes_argument(self) -> bool {
        matches!(
            self,
            BangCommand::SwitchTask
                | BangCommand::MoveToTask
                | BangCommand::CloseTask
                | BangCommand::NameTask
                | BangCommand::AddBookmark
        )
    }
}

pub struct CommandBang {
    pub phrase: &'static str,
    pub snippet: &'static str,
    pub command: BangCommand,
}

pub const COMMAND_BANGS: &[CommandBang] = &[
    CommandBang {
        phrase: "!settings",
        snippet: "Open Settings",
        command: BangCommand::Settings,
    },
    CommandBang {
        phrase: "!back",
        snippet: "Go Back",
        command: BangCommand::Back,
    },
    CommandBang {
        phrase: "!forward",
        snippet: "Go Forward",
        command: BangCommand::Forward,
    },
    CommandBang {
        phrase: "!newtask",
        snippet: "Create Task",
        command: BangCommand::NewTask,
    },
    CommandBang {
        phrase: "!addbookmark",
        snippet: "Add Bookmark",
        command: BangCommand::AddBookmark,
    },
    CommandBang {
        phrase: "!clearhistory",
        snippet: "Clear History",
        command: BangCommand::ClearHistory,
    },
    CommandBang {
        phrase: "!history",
        snippet: "Show History",
        command: BangCommand::ShowHistory,
    },
    CommandBang {
        phrase: "!bookmarks",
        snippet: "Show Bookmarks",
        command: BangCommand::ShowBookmarks,
    },
    CommandBang {
        phrase: "!task",
        snippet: "Switch Task",
        command: BangCommand::SwitchTask,
    },
    CommandBang {
        phrase: "!movetotask",
        snippet: "Move to Task",
        command: BangCommand::MoveToTask,
    },
    CommandBang {
        phrase: "!closetask",
        snippet: "Close Task",
        command: BangCommand::CloseTask,
    },
    CommandBang {
        phrase: "!nametask",
        snippet: "Name Task",
        command: BangCommand::NameTask,
    },
];

/// Min's `!addbookmark a #b` argument: whitespace-separated tags without `#`.
pub fn parse_tags(text: &str) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        let tag = word.trim_start_matches('#').trim();
        if !tag.is_empty()
            && !tags
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(tag))
        {
            tags.push(tag.to_string());
        }
    }
    tags
}

pub fn command_bang(phrase: &str) -> Option<BangCommand> {
    COMMAND_BANGS
        .iter()
        .find(|bang| bang.phrase == phrase)
        .map(|bang| bang.command)
}

/// A user-defined bang, stored as JSON in the `custom_bangs` setting. Mirrors
/// Min's settings entry (`customBangs.js`) but without the leading `!`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CustomBang {
    #[serde(default)]
    pub phrase: String,
    #[serde(default)]
    pub snippet: String,
    #[serde(default)]
    pub redirect: String,
}

impl CustomBang {
    /// Min lets an entry without `%s` act as a command; those cannot work in
    /// this build, so they are rejected instead.
    pub fn is_valid(&self) -> bool {
        !self.phrase.is_empty()
            && !self.phrase.starts_with('!')
            && !self.phrase.contains(char::is_whitespace)
            && self.redirect.contains("%s")
    }

    pub fn url(&self, query: &str) -> String {
        self.redirect.replace("%s", &encode_component(query.trim()))
    }
}

fn custom_bang<'a>(custom: &'a [CustomBang], phrase: &str) -> Option<&'a CustomBang> {
    let name = phrase.strip_prefix('!')?;
    custom
        .iter()
        .find(|bang| bang.is_valid() && bang.phrase == name)
}

/// Min's `bangsPlugin.js` also lists user-defined bangs next to the built-ins.
pub struct CustomBangPlugin<'a> {
    pub custom: &'a [CustomBang],
}

impl SuggestionPlugin for CustomBangPlugin<'_> {
    fn suggestions(&self, query: &str, _limit: usize) -> Vec<Suggestion> {
        let text = query.trim();
        let mut parts = text.splitn(2, char::is_whitespace);
        let phrase = parts.next().unwrap_or_default();
        let argument = parts.next().unwrap_or_default().trim();
        if !text.starts_with('!') || argument.is_empty() {
            return Vec::new();
        }
        let Some(bang) = custom_bang(self.custom, phrase) else {
            return Vec::new();
        };
        let name = if bang.snippet.is_empty() {
            bang.phrase.as_str()
        } else {
            bang.snippet.as_str()
        };
        vec![Suggestion {
            title: format!("Search {name} for “{argument}”"),
            url: bang.url(argument),
            kind: SuggestionKind::Bang,
        }]
    }
}

/// One row of the `!` autocomplete list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BangMatchAction {
    Run(BangCommand),
    /// Fill the editor with `<phrase> ` and keep editing, like Min.
    Fill,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BangMatch {
    pub phrase: String,
    pub title: String,
    pub action: BangMatchAction,
}

/// Rows for `!` or a partial phrase like `!g`, sorted by usage count (Min
/// multiplies search scores by the stored count; this build has no scores, so
/// counts lead and catalog order breaks ties). Phrases with an argument are
/// not autocompleted.
pub fn bang_autocomplete(
    query: &str,
    custom: &[CustomBang],
    counts: &BTreeMap<String, u32>,
    limit: usize,
) -> Vec<BangMatch> {
    let text = query.trim_start();
    if !text.starts_with('!') || text.contains(char::is_whitespace) {
        return Vec::new();
    }
    let needle = text.to_lowercase();
    let mut matches: Vec<BangMatch> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for (prefix, name) in search_bangs() {
        if prefix.to_lowercase().starts_with(&needle) {
            push_bang_match(
                &mut matches,
                &mut seen,
                prefix.to_string(),
                format!("Search {name}"),
                BangMatchAction::Fill,
            );
        }
    }
    for bang in COMMAND_BANGS {
        if bang.phrase.to_lowercase().starts_with(&needle) {
            let action = if bang.command.takes_argument() {
                BangMatchAction::Fill
            } else {
                BangMatchAction::Run(bang.command)
            };
            push_bang_match(
                &mut matches,
                &mut seen,
                bang.phrase.to_string(),
                bang.snippet.to_string(),
                action,
            );
        }
    }
    for bang in custom.iter().filter(|bang| bang.is_valid()) {
        let phrase = format!("!{}", bang.phrase);
        if phrase.to_lowercase().starts_with(&needle) {
            let title = if bang.snippet.is_empty() {
                phrase.clone()
            } else {
                bang.snippet.clone()
            };
            push_bang_match(
                &mut matches,
                &mut seen,
                phrase,
                title,
                BangMatchAction::Fill,
            );
        }
    }
    matches.sort_by_key(|row| std::cmp::Reverse(counts.get(&row.phrase).copied().unwrap_or(0)));
    matches.truncate(limit);
    matches
}

fn push_bang_match(
    matches: &mut Vec<BangMatch>,
    seen: &mut std::collections::HashSet<String>,
    phrase: String,
    title: String,
    action: BangMatchAction,
) {
    if seen.insert(phrase.to_lowercase()) {
        matches.push(BangMatch {
            phrase,
            title,
            action,
        });
    }
}

/// What Enter (or a click) does with a `!` input. Commands without arguments
/// ignore trailing text, matching Min's action bangs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BangResolution {
    Run(BangCommand),
    /// Runs a command with its argument (`!task work`, `!movetotask reading`).
    RunArg(BangCommand, String),
    /// Fill the editor, e.g. `!gh ` — Min appends the space so the next word is
    /// the search argument.
    Fill(String),
    Navigate(String),
}

pub fn resolve_bang(text: &str, custom: &[CustomBang]) -> Option<BangResolution> {
    let text = text.trim();
    if !text.starts_with('!') {
        return None;
    }
    let mut parts = text.splitn(2, char::is_whitespace);
    let phrase = parts.next().unwrap_or_default();
    let argument = parts.next().unwrap_or_default().trim();
    if let Some(command) = command_bang(phrase) {
        if command.takes_argument() {
            return Some(BangResolution::RunArg(command, argument.to_string()));
        }
        return Some(BangResolution::Run(command));
    }
    if argument.is_empty() {
        if search_bang(phrase).is_some() || custom_bang(custom, phrase).is_some() {
            return Some(BangResolution::Fill(format!("{phrase} ")));
        }
        return None;
    }
    if let Some(url) = search_bang_url(phrase, argument) {
        return Some(BangResolution::Navigate(url));
    }
    custom_bang(custom, phrase).map(|bang| BangResolution::Navigate(bang.url(argument)))
}
