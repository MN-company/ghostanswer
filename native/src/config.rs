//! Server switches. The AI features come on with their provider's key and need no switch;
//! anything that writes, sends or answers a call stays off until it is allowed.

/// On unless the owner set it to 0.
pub fn on(name: &str) -> bool { unless_off(std::env::var(name).ok().as_deref()) }
/// Off unless the owner set it to 1: sending, calling, writing in the calendar.
pub fn allowed(name: &str) -> bool { std::env::var(name).as_deref() == Ok("1") }
/// An AI feature that runs on OpenRouter: on with its key, off when it or
/// `V12_ENABLE_GEMINI`, the switch for all AI, is 0.
pub fn ai(name: &str) -> bool { with_key("OPENROUTER_API_KEY", name) }
/// What stays with Google: decisions and live calls.
pub fn google(name: &str) -> bool { with_key("GEMINI_API_KEY", name) }
fn with_key(key: &str, name: &str) -> bool {
    on("V12_ENABLE_GEMINI") && on(name) && crate::credentials::var(key).is_ok_and(|k| !k.trim().is_empty())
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
        for v in ["V12_ENABLE_WRITES", "V12_ENABLE_AUTOPILOT", "V12_AUTO_ANSWER", "V12_ENABLE_ICLOUD_WRITES"] { assert!(!super::allowed(v)); }
        assert!(!super::ai("V12_ENABLE_GEMINI") && !super::google("V12_ENABLE_GEMINI"));
    }
}
