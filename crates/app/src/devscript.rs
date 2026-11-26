//! Debug-only scripted driver, enabled with `MIN_NEXT_SCRIPT`.
//!
//! Steps are separated by `;`, executed ~240 ms apart into the real window:
//! - a bare token or space-separated tokens are dispatched as keystrokes
//!   (`cmd-l`, `enter`, `cmd-=`);
//! - `type:text` inserts text one character at a time;
//! - `sleep:500` waits before the next step;
//! - `quit` closes the app.
//!
//! Example: `MIN_NEXT_SCRIPT="type:niagara;enter;quit"`.

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Step {
    Keys(Vec<String>),
    Type(String),
    /// Same code path as clicking the active tab (Min's editor gesture).
    FocusLocation,
    /// Run JavaScript in the active tab (`eval:<base64>` to keep the parser
    /// simple); used for page-level probes.
    Eval(String),
    Sleep(u32),
    Quit,
}

#[derive(Debug, Default)]
pub(crate) struct Script {
    steps: std::vec::IntoIter<Step>,
    next_tick: u32,
}

impl Script {
    pub(crate) fn from_env() -> Option<Self> {
        // Release builds need an explicit opt-in; debug builds always allow it.
        if !cfg!(debug_assertions) && std::env::var_os("MIN_NEXT_ALLOW_SCRIPT").is_none() {
            return None;
        }
        let source = std::env::var("MIN_NEXT_SCRIPT").ok()?;
        parse(&source).map(|steps| Self {
            steps: steps.into_iter(),
            next_tick: 30, // let the window finish its first frames
        })
    }

    /// Returns the step to run at `tick`, then schedules the next one.
    pub(crate) fn poll(&mut self, tick: u32) -> Option<Step> {
        if tick < self.next_tick {
            return None;
        }
        let step = self.steps.next()?;
        let delay_ticks = match &step {
            Step::Sleep(ms) => (*ms / 8).max(1),
            _ => 30,
        };
        self.next_tick = tick + delay_ticks;
        Some(step)
    }
}

fn parse(source: &str) -> Option<Vec<Step>> {
    let mut steps = Vec::new();
    for raw in source.split(';') {
        let part = raw.trim();
        if part.is_empty() {
            continue;
        }
        if let Some(text) = part.strip_prefix("eval:") {
            steps.push(Step::Eval(text.to_string()));
        } else if let Some(text) = part.strip_prefix("type:") {
            steps.push(Step::Type(text.to_string()));
        } else if let Some(ms) = part.strip_prefix("sleep:") {
            steps.push(Step::Sleep(ms.parse().ok()?));
        } else if part == "focus-location" {
            steps.push(Step::FocusLocation);
        } else if part == "quit" {
            steps.push(Step::Quit);
        } else {
            steps.push(Step::Keys(
                part.split_whitespace().map(str::to_string).collect(),
            ));
        }
    }
    (!steps.is_empty()).then_some(steps)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mixed_steps() {
        assert_eq!(parse(""), None);
        assert_eq!(
            parse("cmd-l; type:niagara ;sleep:400;enter;quit"),
            Some(vec![
                Step::Keys(vec!["cmd-l".into()]),
                Step::Type("niagara".into()),
                Step::Sleep(400),
                Step::Keys(vec!["enter".into()]),
                Step::Quit,
            ])
        );
        assert_eq!(
            parse("cmd-shift-p b k"),
            Some(vec![Step::Keys(vec![
                "cmd-shift-p".into(),
                "b".into(),
                "k".into()
            ])])
        );
        assert_eq!(
            parse("focus-location;sleep:200"),
            Some(vec![Step::FocusLocation, Step::Sleep(200)])
        );
        assert_eq!(
            parse("eval:Y29uc29sZS5sb2coMSk="),
            Some(vec![Step::Eval("Y29uc29sZS5sb2coMSk=".into())])
        );
        assert_eq!(parse("sleep:oops"), None);
    }
}
