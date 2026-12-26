//! Server switches. The AI features come on with their provider's key and need no switch;
//! anything that writes, sends or answers a call stays off until it is allowed.

/// Off unless the owner set it to 1: sending, calling, writing in the calendar.
pub fn allowed(name: &str) -> bool { std::env::var(name).as_deref() == Ok("1") }
/// AI features that run on OpenRouter: on with its key, off when
/// `V12_ENABLE_GEMINI`, the one switch for all AI, is 0.
pub fn ai() -> bool { with_key("OPENROUTER_API_KEY") }
/// What stays with Google: decisions and live calls.
pub fn google() -> bool { with_key("GEMINI_API_KEY") }
fn with_key(key: &str) -> bool {
    unless_off(std::env::var("V12_ENABLE_GEMINI").ok().as_deref()) && crate::credentials::var(key).is_ok_and(|k| !k.trim().is_empty())
}
/// A typing mistake must not switch on what the owner meant to switch off.
fn unless_off(v: Option<&str>) -> bool { v.is_none_or(|v| matches!(v.trim(), "" | "1")) }

#[cfg(test)]
mod tests {
    #[test]
    fn only_silence_or_one_means_on() {
        for v in [None, Some(""), Some("1"), Some(" 1 ")] { assert!(super::unless_off(v)); }
        for v in ["0", "off", "no", "false"] { assert!(!super::unless_off(Some(v))); }
    }
    #[test]
    fn nothing_that_acts_is_on_by_itself() {
        for v in ["V12_ENABLE_WRITES", "V12_ENABLE_AUTOPILOT", "V12_AUTO_ANSWER"] { assert!(!super::allowed(v)); }
        assert!(!super::ai() && !super::google());
    }
}
