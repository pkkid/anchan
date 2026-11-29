//! Test support shared by every crate.
//!
//! Property tests take their case count from [`proptest_cases`], never from a literal, so a
//! normal run stays fast and `SHADE_FULL_TESTS=1` turns every property test up at once.
//! `cargo xtask test-layout` checks this by looking for the name `proptest_cases`.

/// Cases per property test in a normal run.
pub const DEFAULT_CASES: u32 = 16;

/// Cases per property test when `SHADE_FULL_TESTS=1`.
pub const FULL_CASES: u32 = 1024;

/// The case count for a property test: [`FULL_CASES`] when `SHADE_FULL_TESTS=1`, otherwise
/// [`DEFAULT_CASES`].
pub fn proptest_cases() -> u32 {
    cases_for(std::env::var("SHADE_FULL_TESTS").ok().as_deref())
}

/// The case count for a given value of `SHADE_FULL_TESTS`.
fn cases_for(full: Option<&str>) -> u32 {
    if full == Some("1") {
        FULL_CASES
    } else {
        DEFAULT_CASES
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_tests_turn_the_case_count_up() {
        assert_eq!(cases_for(Some("1")), FULL_CASES);
        assert_eq!(cases_for(None), DEFAULT_CASES);
        assert_eq!(cases_for(Some("0")), DEFAULT_CASES);
        assert_eq!(cases_for(Some("")), DEFAULT_CASES);
    }

    #[test]
    fn default_stays_within_the_literal_limit() {
        const { assert!(DEFAULT_CASES <= 32) };
    }
}
