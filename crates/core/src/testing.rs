//! Test support shared by every crate.
//!
//! Property tests take their case count from [`proptest_cases`], never from a literal, so a
//! normal run stays fast, `SHADE_FULL_TESTS=1` (the gate) turns every property test up at once
//! and `SHADE_DEEP_TESTS=1` (the deep gate) turns them up further.
//! `cargo xtask test-layout` checks this by looking for the name `proptest_cases`.

/// Cases per property test in a normal run.
pub const DEFAULT_CASES: u32 = 16;

/// Cases per property test when `SHADE_FULL_TESTS=1`: what `cargo xtask ci` runs.
pub const FULL_CASES: u32 = 256;

/// Cases per property test when `SHADE_DEEP_TESTS=1`: what `cargo xtask ci --deep` runs.
pub const DEEP_CASES: u32 = 1024;

/// The case count for a property test: [`DEEP_CASES`] when `SHADE_DEEP_TESTS=1`, else
/// [`FULL_CASES`] when `SHADE_FULL_TESTS=1`, otherwise [`DEFAULT_CASES`].
pub fn proptest_cases() -> u32 {
    cases_for(
        std::env::var("SHADE_FULL_TESTS").ok().as_deref(),
        std::env::var("SHADE_DEEP_TESTS").ok().as_deref(),
    )
}

/// Whether this is a deep run (`SHADE_DEEP_TESTS=1`), for tests that sample a large table
/// in a normal run and walk all of it in a deep one.
pub fn deep_tests() -> bool {
    std::env::var("SHADE_DEEP_TESTS").ok().as_deref() == Some("1")
}

/// The case count for given values of `SHADE_FULL_TESTS` and `SHADE_DEEP_TESTS`.
fn cases_for(full: Option<&str>, deep: Option<&str>) -> u32 {
    if deep == Some("1") {
        DEEP_CASES
    } else if full == Some("1") {
        FULL_CASES
    } else {
        DEFAULT_CASES
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_and_deep_tests_turn_the_case_count_up() {
        assert_eq!(cases_for(Some("1"), None), FULL_CASES);
        assert_eq!(cases_for(None, None), DEFAULT_CASES);
        assert_eq!(cases_for(Some("0"), None), DEFAULT_CASES);
        assert_eq!(cases_for(Some(""), None), DEFAULT_CASES);
        assert_eq!(cases_for(Some("1"), Some("1")), DEEP_CASES);
        assert_eq!(cases_for(None, Some("1")), DEEP_CASES);
        assert_eq!(cases_for(Some("1"), Some("0")), FULL_CASES);
    }

    #[test]
    fn default_stays_within_the_literal_limit() {
        const { assert!(DEFAULT_CASES <= 32) };
    }
}
