//! Collects what a pull request still has to answer, and from whom an agent hears it.
use serde::Deserialize;

use super::{Actor, Nodes, Pull, maintains};
use crate::text;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Thread {
    is_resolved: bool,
    /// Whether the lines that the thread is about have changed since.
    is_outdated: bool,
    path: String,
    line: Option<u64>,
    comments: Nodes<Comment>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    #[serde(flatten)]
    words: Words,
    /// When others could first read it, which for a comment of a review can be long after its creation.
    published_at: Option<String>,
    last_edited_at: Option<String>,
}

impl Comment {
    /// Whether the comment said before a time what it says now.
    fn stood(&self, time: Option<&str>) -> bool {
        let first = self.published_at.as_deref();
        first.is_some() && self.last_edited_at.as_deref().max(first) < time
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    #[serde(flatten)]
    words: Words,
    state: String,
    submitted_at: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Words {
    author: Option<Actor>,
    author_association: String,
    body_text: String,
}

/// Something on a pull request that needs an answer. Not all of it is reason enough for a run that nobody asked for.
pub struct Remark {
    pub text: String,
    pub asks: bool,
}

impl Pull {
    /// Tells what a person or a program is to the pull request, unless they are strangers.
    fn role(&self, words: &Words) -> Option<&'static str> {
        let id = |actor: &Option<Actor>| actor.as_ref().and_then(|actor| actor.database_id);
        let program = words
            .author
            .as_ref()
            .is_some_and(|actor| actor.kind == "Bot");
        if id(&words.author).is_some() && id(&words.author) == id(&self.author) {
            Some("the author")
        } else if maintains(&words.author_association) {
            Some("a maintainer")
        } else {
            // Only the owner of a repository can let one in.
            program.then_some("a program")
        }
    }

    /// Whether the author or a maintainer wrote the words.
    fn person(&self, words: &Words) -> bool {
        matches!(self.role(words), Some("the author" | "a maintainer"))
    }

    /// Picks the comments of a thread that may reach the agent: those of the author and of maintainers, and what stood there when the last of them answered. What a stranger wrote or changed later waits for an answer. A program counts at once, unless it may speak to such a stranger.
    fn heard<'a>(&self, comments: &'a [Comment]) -> Vec<&'a Comment> {
        let people = comments
            .iter()
            .filter(|comment| self.person(&comment.words));
        let last = people.filter_map(|comment| comment.published_at.as_deref());
        let last = last.max();
        let mut stranger = false;
        let heard = |comment: &&Comment| {
            if self.person(&comment.words) || comment.stood(last) {
                return true;
            }
            stranger |= self.role(&comment.words).is_none();
            !stranger
        };
        comments.iter().filter(heard).collect()
    }

    fn quote(&self, words: &Words) -> String {
        let login = words
            .author
            .as_ref()
            .map_or("someone", |actor| &actor.login);
        let role = self.role(words).unwrap_or("someone else");
        format!(
            "{login}, {role}, wrote:\n\n{}\n",
            text::clean(words.body_text.trim())
        )
    }

    /// Collects the open threads, and what came after the last commit. GitHub shows some maintainers as strangers, whose words count once the author answers.
    pub fn remarks(&self) -> Vec<Remark> {
        let last = self.commits.nodes.last();
        let last = last.map(|step| step.commit.committed_date.as_str());
        let new = |comment: &Comment| comment.published_at.as_deref() > last;
        let mut remarks = Vec::new();
        for thread in &self.review_threads.nodes {
            let comments = self.heard(&thread.comments.nodes);
            let recent = !thread.is_outdated || comments.iter().any(|comment| new(comment));
            if !thread.is_resolved && recent && !comments.is_empty() {
                let line = thread.line.map(|line| format!(", line {line}"));
                let quotes: Vec<_> = comments
                    .iter()
                    .map(|comment| self.quote(&comment.words))
                    .collect();
                let place = text::clean(&thread.path) + &line.unwrap_or_default();
                remarks.push(Remark {
                    text: format!("## On {place}\n\n{}", quotes.join("\n")),
                    asks: true,
                });
            }
        }
        let reviews =
            self.reviews.nodes.iter().filter(|review| {
                review.submitted_at.as_deref() > last && review.state != "DISMISSED"
            });
        let reviews =
            reviews.map(|review| ("## Review", &review.words, review.state != "APPROVED"));
        let comments = self.comments.nodes.iter().filter(|comment| new(comment));
        let comments = comments.map(|comment| {
            let asks = maintains(&comment.words.author_association);
            ("## Comment", &comment.words, asks)
        });
        for (heading, words, asks) in reviews.chain(comments) {
            // Programs write their reports here, and others call them with a word or two.
            let text = words.body_text.trim();
            let call = text.starts_with(['@', '/']) && text.split_whitespace().count() <= 2;
            if self.person(words) && !call && !text.is_empty() {
                remarks.push(Remark {
                    text: format!("{heading}\n\n{}", self.quote(words)),
                    asks,
                });
            }
        }
        remarks
    }
}
