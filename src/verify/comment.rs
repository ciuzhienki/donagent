//! Puts a grade into words for the page of a pull request. What people should read is open, and the details are folded away.
use super::quote;
use crate::policy::Evidence;

/// The last words, with the place that explains the rest.
pub const END: &str = "\nThis shows where the change comes from, not whether it is right. [How to read it](https://github.com/ciuzhienki/donagent/blob/main/docs/maintainers.md#review-a-pull-request)\n";

/// Folds details away below a title.
pub fn fold(title: &str, details: &str) -> String {
    format!("\n<details>\n<summary>{title}</summary>\n\n{details}\n</details>\n")
}

/// Who vouches for records of a grade.
pub const fn vouched(evidence: Evidence) -> &'static str {
    match evidence {
        Evidence::Attested => "GitHub signed the record of each run",
        Evidence::Recorded => "GitHub keeps the record of each run, without a signature",
        Evidence::Reported => {
            "no commit of the workflow is approved, so a changed workflow could have made the record"
        }
    }
}

/// Lists the reasons under one of the two questions.
pub fn judged(question: &str, good: &str, bad: &str, reasons: &[String]) -> String {
    let answer = if reasons.is_empty() { good } else { bad };
    let mut text = format!("- **{question}:** {answer}\n");
    for reason in reasons {
        text += &format!("  - {}\n", quote(reason));
    }
    text
}
