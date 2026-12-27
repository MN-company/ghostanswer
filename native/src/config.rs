//! Server switches. The AI features come on with their provider's key and need no switch;
//! anything that writes, sends or answers a call stays off until it is allowed.

/// Off unless the owner set it to 1: sending, calling, writing in the calendar.
pub fn allowed(name: &str) -> bool { std::env::var(name).as_deref() == Ok("1") }
/// AI features that run on OpenRouter: on with its key, off when
/// `V12_ENABLE_GEMINI`, the one switch for all AI, is 0.
pub fn ai() -> bool { with_key("OPENROUTER_API_KEY") }
/// What stays with Google: decisions and live calls.
pub fn google() -> bool { with_key("GEMINI_API_KEY") }
/// Variables that had another name before GhostAnswer: (name, old name).
/// An installation keeps working with the ones it already has.
const RENAMED: [(&str, &str); 7] = [
    ("GHOSTANSWER_BARK_DEVICE_KEY", "WACOPILOT_BARK_DEVICE_KEY"),
    ("GHOSTANSWER_PASSKEYS", "WACOPILOT_PASSKEYS"),
    ("GHOSTANSWER_OWNER_SETUP_SHA256", "WACOPILOT_OWNER_SETUP_SHA256"),
    ("GHOSTANSWER_OWNER_RECOVERY_SHA256", "WACOPILOT_OWNER_RECOVERY_SHA256"),
    ("GHOSTANSWER_OUTSIDE_PROJECT", "BEA_OUTSIDE_PROJECT"),
    ("GHOSTANSWER_OUTSIDE_ISSUER", "BEA_OUTSIDE_ISSUER"),
    ("GHOSTANSWER_MCP_TOKEN", "COPILOT_MCP_TOKEN"),
];
/// A variable by its new name, or else by its old one. Empty counts as unset.
pub fn renamed(name: &str) -> Option<String> { first_set(name, |n| std::env::var(n).ok()) }
fn first_set(name: &str, get: impl Fn(&str) -> Option<String>) -> Option<String> {
    let old = RENAMED.iter().find(|(new, _)| *new == name).map(|(_, old)| *old);
    debug_assert!(old.is_some(), "{name} has no old name");
    [Some(name), old].into_iter().flatten().find_map(|n| get(n).filter(|v| !v.trim().is_empty()))
}
fn with_key(key: &str) -> bool {
    unless_off(std::env::var("V12_ENABLE_GEMINI").ok().as_deref()) && crate::credentials::var(key).is_ok_and(|k| !k.trim().is_empty())
}
/// A typing mistake must not switch on what the owner meant to switch off.
fn unless_off(v: Option<&str>) -> bool { v.is_none_or(|v| matches!(v.trim(), "" | "1")) }

#[cfg(test)]
mod tests {
    #[test]
    fn the_new_name_wins_and_the_old_one_still_works() {
        for (new, old) in super::RENAMED {
            let read = |a: Option<&str>, b: Option<&str>| super::first_set(new, |n| if n == new { a } else if n == old { b } else { None }.map(str::to_owned));
            assert_eq!(read(Some("new"), Some("old")).as_deref(), Some("new"));
            assert_eq!(read(None, Some("old")).as_deref(), Some("old"));
            for empty in ["", " "] { assert_eq!(read(Some(empty), Some("old")).as_deref(), Some("old")); }
            assert_eq!(read(Some("new"), None).as_deref(), Some("new"));
            assert_eq!(read(None, None), None);
            assert_eq!(read(Some(""), Some("")), None);
        }
    }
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
