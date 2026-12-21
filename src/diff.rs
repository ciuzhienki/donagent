//! Shared document policy for the local check, model reviewer, and final GitHub read.
use serde::{Deserialize, Serialize};

use crate::config::document;

#[derive(Deserialize, Serialize)]
pub struct FilePatch {
    pub filename: String,
    pub status: String,
    pub additions: u32,
    pub deletions: u32,
    pub patch: Option<String>,
}

impl FilePatch {
    pub fn is_clean(&self) -> bool {
        if !document(&self.filename) || self.status != "modified" {
            return false;
        }
        let Some(patch) = &self.patch else {
            return false;
        };
        // Check raw content before it is JSON escaped for the model.
        if !syndic_check::safe_text(patch) {
            return false;
        }
        let (mut added, mut removed) = (0, 0);
        for line in patch.lines() {
            if let Some(line) = line.strip_prefix('+') {
                added += 1;
                if line.trim_end() != line
                    || ["<<<<<<<", "=======", ">>>>>>>"]
                        .iter()
                        .any(|m| line.trim_start().starts_with(m))
                {
                    return false;
                }
            } else if line.starts_with('-') {
                removed += 1;
            }
        }
        added == self.additions && removed == self.deletions && (added > 0 || removed > 0)
    }
}
