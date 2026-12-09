use score2ebook_ui::display::{match_display, parse_screen, parse_xrandr, Display, Screen};

const MACBOOK: Display = Display {
    mm_w: 301.0,
    mm_h: 195.0,
    px_w: 2704,
    px_h: 1756,
    css_w: 1352,
    css_h: 878,
};

const EXTERNAL: Display = Display {
    mm_w: 478.0,
    mm_h: 268.0,
    px_w: 1920,
    px_h: 1080,
    css_w: 1920,
    css_h: 1080,
};

#[test]
fn matches_by_backing_pixels_under_zoom() {
    let screen = Screen {
        width: 1136.0,
        height: 738.0,
        dpr: 2.38,
    };
    assert_eq!(match_display(&[MACBOOK, EXTERNAL], screen), Some(MACBOOK));
}

#[test]
fn matches_by_logical_points_when_the_dpr_is_one() {
    let screen = Screen {
        width: 1920.0,
        height: 1080.0,
        dpr: 1.0,
    };
    assert_eq!(match_display(&[MACBOOK, EXTERNAL], screen), Some(EXTERNAL));
}

#[test]
fn falls_back_to_a_unique_aspect() {
    let screen = Screen {
        width: 1000.0,
        height: 562.5,
        dpr: 1.0,
    };
    assert_eq!(match_display(&[MACBOOK, EXTERNAL], screen), Some(EXTERNAL));
}

#[test]
fn ambiguous_displays_are_not_guessed() {
    let same_aspect = Display {
        mm_w: 600.0,
        mm_h: 340.0,
        px_w: 2560,
        px_h: 1440,
        css_w: 2560,
        css_h: 1440,
    };
    let screen = Screen {
        width: 1000.0,
        height: 562.5,
        dpr: 1.0,
    };
    assert_eq!(match_display(&[EXTERNAL, same_aspect], screen), None);
}

#[test]
fn a_single_display_always_matches() {
    let screen = Screen {
        width: 1024.0,
        height: 768.0,
        dpr: 1.0,
    };
    assert_eq!(match_display(&[MACBOOK], screen), Some(MACBOOK));
    assert_eq!(match_display(&[], screen), None);
}

#[test]
fn a_display_without_a_physical_size_is_ignored() {
    let virtual_display = Display {
        mm_w: 0.0,
        mm_h: 0.0,
        px_w: 1352,
        px_h: 878,
        css_w: 1352,
        css_h: 878,
    };
    let screen = Screen {
        width: 1352.0,
        height: 878.0,
        dpr: 1.0,
    };
    assert_eq!(
        match_display(&[virtual_display, EXTERNAL], screen),
        Some(EXTERNAL)
    );
    assert_eq!(match_display(&[virtual_display], screen), None);
}

#[test]
fn identical_displays_resolve_to_the_shared_size() {
    let twin = EXTERNAL;
    let screen = Screen {
        width: 1920.0,
        height: 1080.0,
        dpr: 1.0,
    };
    assert_eq!(match_display(&[EXTERNAL, twin], screen), Some(EXTERNAL));
}

#[test]
fn the_screen_query_needs_all_three_values() {
    assert_eq!(
        parse_screen("w=1352&h=878&dpr=2"),
        Some(Screen {
            width: 1352.0,
            height: 878.0,
            dpr: 2.0,
        })
    );
    assert_eq!(parse_screen("w=1352&h=878"), None);
    assert_eq!(parse_screen(""), None);
    assert_eq!(parse_screen("w=x&h=878&dpr=2"), None);
}

#[test]
fn parses_the_connected_outputs_of_xrandr() {
    let text = "Screen 0: minimum 8 x 8, current 4480 x 1440, maximum 32767 x 32767
DP-1 disconnected primary (normal left inverted right x axis y axis)
eDP-1 connected 1920x1080+0+0 (normal left inverted right x axis y axis) 344mm x 194mm
   1920x1080     60.00*+
HDMI-1 connected 2560x1440+1920+0 (normal left inverted right x axis y axis) 597mm x 336mm
   2560x1440     59.95*+
";
    let displays = parse_xrandr(text);
    assert_eq!(
        displays,
        vec![
            Display {
                mm_w: 344.0,
                mm_h: 194.0,
                px_w: 1920,
                px_h: 1080,
                css_w: 1920,
                css_h: 1080,
            },
            Display {
                mm_w: 597.0,
                mm_h: 336.0,
                px_w: 2560,
                px_h: 1440,
                css_w: 2560,
                css_h: 1440,
            },
        ]
    );
}

#[test]
fn parses_the_windows_wmi_lines() {
    let text = "34 19 1920 1080\n60 34 2560 1440\nmalformed\n";
    let displays = score2ebook_ui::display::parse_windows_displays(text);
    assert_eq!(
        displays,
        vec![
            Display {
                mm_w: 340.0,
                mm_h: 190.0,
                px_w: 1920,
                px_h: 1080,
                css_w: 1920,
                css_h: 1080,
            },
            Display {
                mm_w: 600.0,
                mm_h: 340.0,
                px_w: 2560,
                px_h: 1440,
                css_w: 2560,
                css_h: 1440,
            },
        ]
    );
}
