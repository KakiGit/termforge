//! Environment overrides with legacy-name fallbacks.

use std::env;
use std::ffi::OsString;

/// Read `name`, falling back to `legacy` when `name` is unset or empty.
pub(crate) fn var(name: &str, legacy: &str) -> Option<OsString> {
    non_empty(env::var_os(name)).or_else(|| non_empty(env::var_os(legacy)))
}

/// Read `name` as a lossy string, falling back to `legacy`.
pub(crate) fn string(name: &str, legacy: &str) -> Option<String> {
    var(name, legacy).map(|value| value.to_string_lossy().into_owned())
}

fn non_empty(value: Option<OsString>) -> Option<OsString> {
    value.filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_values_are_ignored() {
        assert_eq!(non_empty(Some(OsString::new())), None);
        assert_eq!(non_empty(Some(OsString::from("half"))), Some("half".into()));
    }
}
