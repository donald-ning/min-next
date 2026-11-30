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

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Step {
    Keys(Vec<String>),
    Type(String),
    /// Same code path as clicking the active tab (Min's editor gesture).
    FocusLocation,
    /// Run JavaScript in the active tab (`eval:<base64>` to keep the parser
    /// simple); used for page-level probes.
    Eval(String),
    /// Resize the host window (diagnostics): `resize:900x600`.
    Resize(f32, f32),
    /// Post a synthetic host shortcut through AppKit: `post:cmd-t`.
    Post(String),
    Sleep(u32),
    Quit,
}

/// Delay between scripted steps (formerly 30 host ticks at 8 ms).
const STEP_GAP: std::time::Duration = std::time::Duration::from_millis(240);

#[derive(Debug)]
pub(crate) struct Script {
    steps: std::vec::IntoIter<Step>,
    next_at: std::time::Duration,
    finished: bool,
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
            next_at: STEP_GAP, // let the window finish its first frames
            finished: false,
        })
    }

    /// Returns the step due at `elapsed`, then schedules the next one.
    pub(crate) fn poll(&mut self, elapsed: std::time::Duration) -> Option<Step> {
        if self.finished || elapsed < self.next_at {
            return None;
        }
        let Some(step) = self.steps.next() else {
            // Nothing left: stop asking the host loop to wake for the script.
            self.finished = true;
            return None;
        };
        let delay = match &step {
            Step::Sleep(ms) => std::time::Duration::from_millis(u64::from(*ms)),
            _ => STEP_GAP,
        };
        self.next_at = elapsed + delay;
        Some(step)
    }

    /// Time until the next scripted step is due, or `None` once it finished.
    pub(crate) fn next_in(&self, elapsed: std::time::Duration) -> Option<std::time::Duration> {
        (!self.finished).then(|| self.next_at.saturating_sub(elapsed))
    }
}

/// Runs diagnostic steps that need only the host window.
pub(crate) fn run_window_step(step: Step, window: &mut gpui_kit::Window) {
    match step {
        Step::Resize(width, height) => {
            tracing::info!("[script] resize {width}x{height}");
            window.resize(gpui_kit::size(gpui_kit::px(width), gpui_kit::px(height)));
        }
        Step::Post(token) => {
            tracing::info!("[script] post {token}");
            #[cfg(all(feature = "cef", target_os = "macos"))]
            let posted = crate::appkit::post_test_shortcut(&token);
            #[cfg(not(all(feature = "cef", target_os = "macos")))]
            let posted = false;
            tracing::info!("[script] posted {token}: {posted}");
        }
        _ => {}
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
        } else if let Some(size) = part.strip_prefix("resize:") {
            let (width, height) = size.split_once('x')?;
            steps.push(Step::Resize(width.parse().ok()?, height.parse().ok()?));
        } else if let Some(token) = part.strip_prefix("post:") {
            steps.push(Step::Post(token.to_string()));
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
    fn schedules_steps_by_elapsed_time() {
        let mut script = Script {
            steps: parse("type:x;sleep:500;quit").unwrap().into_iter(),
            next_at: STEP_GAP,
            finished: false,
        };
        let start = std::time::Duration::ZERO;
        assert_eq!(script.next_in(start), Some(STEP_GAP));
        assert_eq!(
            script.poll(std::time::Duration::from_millis(239)),
            None,
            "steps wait for the first frames"
        );
        assert_eq!(script.poll(STEP_GAP), Some(Step::Type("x".into())));
        assert_eq!(script.next_in(STEP_GAP), Some(STEP_GAP));
        assert_eq!(script.poll(STEP_GAP + STEP_GAP), Some(Step::Sleep(500)));
        assert_eq!(
            script.next_in(STEP_GAP + STEP_GAP),
            Some(std::time::Duration::from_millis(500))
        );
        let done = STEP_GAP + STEP_GAP + std::time::Duration::from_millis(500);
        assert_eq!(script.poll(done), Some(Step::Quit));
        assert_eq!(script.poll(done + STEP_GAP), None);
        assert_eq!(
            script.next_in(done + STEP_GAP),
            None,
            "an exhausted script must not keep waking the loop"
        );
    }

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
        assert_eq!(
            parse("resize:900x600"),
            Some(vec![Step::Resize(900.0, 600.0)])
        );
        assert_eq!(parse("resize:oops"), None);
        assert_eq!(parse("sleep:oops"), None);
    }
}
