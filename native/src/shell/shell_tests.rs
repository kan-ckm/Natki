use super::*;

#[test]
fn sticky_bar_right_inset_clears_window_controls_only_when_overlapping() {
    // right pane closed: main reaches win_w - OUTER_GAP (8px) under the floating controls pill
    let inset = sticky_bar_right_inset(1280.0 - OUTER_GAP, 1280.0, true, 24.0);
    assert!(1280.0 - OUTER_GAP - inset <= 1280.0 - window_controls::LEFT_FROM_RIGHT - 12.0);
    // right pane open: main ends far left of the pill, so normal gutter applies
    assert_eq!(sticky_bar_right_inset(860.0, 1280.0, true, 24.0), 24.0);
    // macOS / mobile have no top-right floating pill
    assert_eq!(sticky_bar_right_inset(1272.0, 1280.0, false, 24.0), 24.0);
}

#[test]
fn morph_transform_aligns_inset_main_at_both_ends() {
    let main = Rect::new(220.0, 12.0, 1600.0, 960.0);
    let from = Rect::new(260.0, 200.0, 150.0, 150.0);

    let (end_scale, end_offset) = morph_transform(main, main);
    assert!((end_scale - 1.0).abs() < 1e-5);
    assert!(end_offset.0.abs() < 1e-3 && end_offset.1.abs() < 1e-3);

    let (start_scale, start_offset) = morph_transform(main, from);
    let main_cx = main.x + main.w * 0.5;
    let main_cy = main.y + main.h * 0.5;
    let mapped_cx = main_cx * start_scale + start_offset.0;
    let mapped_cy = main_cy * start_scale + start_offset.1;
    assert!((mapped_cx - (from.x + from.w * 0.5)).abs() < 1e-3);
    assert!((mapped_cy - (from.y + from.h * 0.5)).abs() < 1e-3);
}
