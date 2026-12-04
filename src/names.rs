//! Role and permission names given to a check, and the wildcard match.

/// One or more role or permission names.
///
/// A single string is split at `|` (`"admin|editor"`), like the PHP package. A list is taken as it is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Names(Vec<String>);

impl Names {
    /// The names of any list of string-like values (enums that implement `AsRef<str>` work too).
    #[must_use]
    pub fn of<I>(names: I) -> Self
    where
        I: IntoIterator,
        I::Item: AsRef<str>,
    {
        Self(names.into_iter().map(|name| name.as_ref().to_owned()).collect())
    }

    /// The names as a slice.
    #[must_use]
    pub fn as_slice(&self) -> &[String] {
        &self.0
    }

    /// The names as an owned list.
    #[must_use]
    pub fn into_vec(self) -> Vec<String> {
        self.0
    }

    /// Whether there are no names. An empty list passes any-of checks, like in the PHP package.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl From<&str> for Names {
    fn from(value: &str) -> Self {
        Self(value.split('|').map(str::to_owned).collect())
    }
}

impl From<String> for Names {
    fn from(value: String) -> Self {
        Self::from(value.as_str())
    }
}

impl From<&String> for Names {
    fn from(value: &String) -> Self {
        Self::from(value.as_str())
    }
}

impl From<Vec<String>> for Names {
    fn from(value: Vec<String>) -> Self {
        Self(value)
    }
}

impl From<Vec<&str>> for Names {
    fn from(value: Vec<&str>) -> Self {
        Self::of(value)
    }
}

impl<const N: usize> From<[&str; N]> for Names {
    fn from(value: [&str; N]) -> Self {
        Self::of(value)
    }
}

impl<const N: usize> From<[String; N]> for Names {
    fn from(value: [String; N]) -> Self {
        Self::of(value)
    }
}

impl From<&[&str]> for Names {
    fn from(value: &[&str]) -> Self {
        Self::of(value.iter())
    }
}

impl From<&[String]> for Names {
    fn from(value: &[String]) -> Self {
        Self::of(value.iter())
    }
}

/// Match `name` against `pattern`, where `*` matches any run of characters (like Laravel's `Str::is`). Case sensitive.
#[must_use]
pub fn wildcard_matches(pattern: &str, name: &str) -> bool {
    if !pattern.contains('*') {
        return pattern == name;
    }

    let parts: Vec<&str> = pattern.split('*').collect();
    let (first, rest) = parts
        .split_first()
        .map_or(("", &[][..]), |(first, rest)| (*first, rest));

    let Some(mut remaining) = name.strip_prefix(first) else {
        return false;
    };

    let Some((last, middle)) = rest.split_last() else {
        return remaining.is_empty();
    };

    for part in middle {
        match remaining.find(part) {
            Some(position) => remaining = &remaining[position + part.len()..],
            None => return false,
        }
    }

    remaining.len() >= last.len() && remaining.ends_with(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_string_is_split_at_pipes() {
        assert_eq!(Names::from("admin|editor").as_slice(), ["admin", "editor"]);
        assert_eq!(Names::from(["a|b", "c"]).as_slice(), ["a|b", "c"]);
    }

    #[test]
    fn wildcards_match_like_str_is() {
        assert!(wildcard_matches("posts.*", "posts.edit"));
        assert!(wildcard_matches("posts.*", "posts."));
        assert!(!wildcard_matches("posts.*", "post.edit"));
        assert!(wildcard_matches("*", "anything"));
        assert!(wildcard_matches("*-edit", "posts-edit"));
        assert!(wildcard_matches("a*b*c", "a--b--c"));
        assert!(!wildcard_matches("a*b*c", "a--c--b"));
        assert!(!wildcard_matches("a*a", "a"));
    }

    #[test]
    fn overlapping_prefix_and_suffix_do_not_match() {
        assert!(!wildcard_matches("ab*ba", "aba"));
        assert!(wildcard_matches("ab*ba", "abba"));
    }
}
