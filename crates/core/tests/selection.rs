use score2ebook_core::selection::PageSelection;

#[test]
fn a_single_page_selects_only_that_page() {
    let selection = PageSelection::parse("3").unwrap();
    assert!(selection.contains(2));
    assert!(!selection.contains(1));
    assert!(!selection.contains(3));
}

#[test]
fn ranges_and_lists_combine() {
    let selection = PageSelection::parse("2,4-5").unwrap();
    assert!(selection.contains(1));
    assert!(!selection.contains(2));
    assert!(selection.contains(3));
    assert!(selection.contains(4));
    assert!(!selection.contains(5));
}

#[test]
fn an_open_range_runs_to_the_end() {
    let selection = PageSelection::parse("100-").unwrap();
    assert!(!selection.contains(98));
    assert!(selection.contains(99));
    assert!(selection.contains(10_000));
}

#[test]
fn zero_reversed_empty_and_non_numeric_tokens_are_errors() {
    for spec in ["0", "5-2", "", "1,,2", "x", "1-x", "-5"] {
        assert!(PageSelection::parse(spec).is_err(), "{spec:?} should fail");
    }
}

#[test]
fn overlapping_ranges_do_not_gain_extra_pages() {
    let selection = PageSelection::parse("1-3,2-4").unwrap();
    for index in 0..4 {
        assert!(selection.contains(index));
    }
    assert!(!selection.contains(4));
}

#[test]
fn validation_rejects_pages_past_the_document() {
    assert!(PageSelection::parse("3,5-6").unwrap().validate(6).is_ok());
    assert!(PageSelection::parse("3,5-6").unwrap().validate(4).is_err());
    assert!(PageSelection::parse("7-").unwrap().validate(6).is_err());
    assert!(PageSelection::parse("1-").unwrap().validate(6).is_ok());
}

#[test]
fn a_selection_can_be_built_from_zero_based_indices() {
    let selection = score2ebook_core::selection::PageSelection::from_indices(&[0, 1, 3, 7, 8, 9]);
    assert!(selection.contains(0));
    assert!(selection.contains(1));
    assert!(selection.contains(3));
    assert!(!selection.contains(2));
    assert!(selection.contains(7));
    assert!(selection.contains(9));
    assert!(!selection.contains(10));
    assert!(selection.contains(10) == false);
}
