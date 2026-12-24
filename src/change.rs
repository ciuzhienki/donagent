//! The identity of a change: the files before and after it. Anyone can compute it from a commit, so a record needs no link to the pull request, and a new commit message does not break it.
use aws_lc_rs::digest::{SHA256, digest};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Repository {
    pub name: String,
    /// The number of the repository on GitHub, which a new name does not change.
    pub id: u64,
}

/// The text whose SHA-256 hash GitHub signs.
pub fn subject(repository: u64, base: &str, tree: &str) -> String {
    format!("donagent change v1\nrepository {repository}\nbase {base}\ntree {tree}\n")
}

pub fn sha256(bytes: impl AsRef<[u8]>) -> String {
    hex::encode(digest(&SHA256, bytes.as_ref()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_subject_changes_with_each_part() {
        let hash = |id, base, tree| sha256(subject(id, base, tree));
        let first = hash(1, "b", "t");
        assert!(crate::policy::hex(&first, 64));
        for other in [hash(2, "b", "t"), hash(1, "c", "t"), hash(1, "b", "u")] {
            assert_ne!(first, other);
        }
    }
}
