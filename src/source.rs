// Where a build's AGPL source is: the public repository at the tag the build was made from
// (NOTICE.md, "Source"). `build.rs` includes this file to compute the link at compile time, and
// the library compiles it as `shapestudio_bambu::source` for its tests, so both agree.
//
// No inner doc comments or attributes here: `include!` in build.rs can't take them.

/// The public repository every build's source offer points at.
pub const REPOSITORY: &str = "https://github.com/Nearly-Done/shape-studio-bambu";

/// The environment variable that names the tag a build is made from. `make` sets it from
/// `git describe --tags --exact-match`; empty or unset means an untagged development build.
pub const TAG_VAR: &str = "SHAPESTUDIO_BAMBU_TAG";

/// The source link for a build made from `tag`: `<REPOSITORY>/tree/<tag>`. An untagged build
/// (no tag, or an empty one) links the repository itself, since there is no tag to name. A tag
/// that isn't safe in a URL path is refused, so a bad tag fails the build instead of shipping a
/// broken link.
pub fn source_url(tag: Option<&str>) -> Result<String, String> {
    let tag = match tag.map(str::trim) {
        None | Some("") => return Ok(REPOSITORY.to_string()),
        Some(t) => t,
    };
    let safe = tag.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'));
    if !safe || tag.starts_with('.') || tag.contains("..") {
        return Err(format!(
            "{TAG_VAR}={tag:?} is not a tag this build can link to: use letters, digits, '.', '-', '_' or '+'"
        ));
    }
    Ok(format!("{REPOSITORY}/tree/{tag}"))
}
