//! Where a window that is not maximised has to go so that it ends where the bar begins.

/// The new top and bottom of a window that reaches past `edge`, the line where the bar begins. `bar_on_top` says on
/// which side of that line the bar is. A window is made shorter, but not shorter than `min`: then it is moved as
/// well. `None` when it is clear of the bar already.
pub fn lift(top: i32, bottom: i32, edge: i32, bar_on_top: bool, min: i32) -> Option<(i32, i32)> {
    let keep = (bottom - top).min(min);
    match bar_on_top {
        false if bottom <= edge => None,
        false if edge - top >= keep => Some((top, edge)),
        false => Some((edge - keep, edge)),
        true if top >= edge => None,
        true if bottom - edge >= keep => Some((edge, bottom)),
        true => Some((edge, edge + keep)),
    }
}

#[cfg(test)]
mod tests {
    use super::lift;

    #[test]
    fn a_window_over_a_bar_at_the_bottom_ends_above_it() {
        assert_eq!(lift(0, 1080, 1020, false, 240), Some((0, 1020)));
        assert_eq!(lift(100, 1020, 1020, false, 240), None);
        assert_eq!(lift(900, 1300, 1020, false, 240), Some((780, 1020)), "too low to only get shorter");
        assert_eq!(lift(950, 1050, 1020, false, 240), Some((920, 1020)), "a small window keeps its height");
    }

    #[test]
    fn a_window_under_a_bar_at_the_top_starts_below_it() {
        assert_eq!(lift(0, 800, 60, true, 240), Some((60, 800)));
        assert_eq!(lift(60, 800, 60, true, 240), None);
        assert_eq!(lift(-300, 100, 60, true, 240), Some((60, 300)));
    }
}
