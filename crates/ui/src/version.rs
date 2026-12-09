// The build version shown in the inspector. `build.rs` includes this file so
// the same rule is compiled into the server and can be tested.

/// `v1.2.3-4-gabc` when git described a tag, otherwise `v` + the crate version.
pub fn pick(described: Option<&str>, cargo_version: &str) -> String {
    match described {
        Some(text) if text.starts_with('v') => text.to_owned(),
        _ => format!("v{cargo_version}"),
    }
}

#[cfg(test)]
mod tests {
    use super::pick;

    #[test]
    fn a_git_description_wins() {
        assert_eq!(pick(Some("v1.2.3-4-gabc1234"), "0.1.0"), "v1.2.3-4-gabc1234");
    }

    #[test]
    fn without_git_the_cargo_version_is_prefixed() {
        assert_eq!(pick(None, "0.1.0"), "v0.1.0");
    }

    #[test]
    fn a_plain_hash_from_describe_is_not_a_version() {
        assert_eq!(pick(Some("abc1234"), "0.1.0"), "v0.1.0");
    }
}
