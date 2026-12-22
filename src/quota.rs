//! What a subscription has left, as each reply of its provider says. A plan has no limit for one run, so the proxy stops before a run takes the part that the person keeps.
use axum::http::{HeaderMap, HeaderName, HeaderValue};

const PREFIX: &str = "anthropic-ratelimit-unified-";

/// Reads the part of a limit that is used, where 1 is all of it, or no number if it says something else. The names of the limits start with their time, as in `5h` and `7d`. Others are about credits that cost extra.
fn used<'a>((name, value): (&'a HeaderName, &'a HeaderValue)) -> Option<(&'a str, f64)> {
    let limit = name
        .as_str()
        .strip_prefix(PREFIX)?
        .strip_suffix("-utilization")?;
    let timed = limit.starts_with(|c: char| c.is_ascii_digit());
    let used = value.to_str().ok().and_then(|used| used.parse().ok());
    timed.then_some((limit, used.unwrap_or(f64::NAN)))
}

/// Whether the provider turned a request away because the plan is used up.
pub fn refused(headers: &HeaderMap) -> bool {
    let status = headers.get(format!("{PREFIX}status"));
    status.is_some_and(|status| status == "rejected")
}

/// Says why a run may not go on after a reply, if so. `keep` is the percent of each limit that stays with the person.
pub fn spent(headers: &HeaderMap, keep: u8) -> Option<String> {
    let extra = headers.get(format!("{PREFIX}overage-in-use"));
    if extra.is_some_and(|extra| extra == "true") {
        return Some("the plan is used up, and more requests would cost extra".into());
    }
    let mut limits = headers.iter().filter_map(used).peekable();
    if limits.peek().is_none() {
        // The names tell what to look for if the provider changes them. The log gets no numbers, as others may read it.
        let names = headers.keys().map(HeaderName::as_str);
        let names: Vec<_> = names.filter(|name| name.contains("ratelimit")).collect();
        eprintln!("the headers about limits are {names:?}");
        return Some("the provider does not say how much of the plan is left".into());
    }
    let most = 1.0 - f64::from(keep) / 100.0;
    let (limit, _) = limits.find(|(_, used)| used.is_nan() || *used >= most)?;
    Some(format!(
        "the plan has {keep} percent or less left of its {limit} limit, which the run may not use"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(values: &[(&str, &str)]) -> HeaderMap {
        let named = |(name, value): &(&str, &str)| {
            let name = format!("{PREFIX}{name}").parse::<HeaderName>().unwrap();
            (name, value.parse::<HeaderValue>().unwrap())
        };
        values.iter().map(named).collect()
    }

    #[test]
    fn a_run_stops_before_the_part_that_the_person_keeps() {
        for (values, keep, reason) in [
            (
                vec![("5h-utilization", "0.79"), ("7d-utilization", "0.1")],
                20,
                None,
            ),
            (vec![("5h-utilization", "0.8")], 20, Some("5h limit")),
            (
                vec![("5h-utilization", "0.1"), ("7d-utilization", "0.86")],
                20,
                Some("7d limit"),
            ),
            (vec![("7d-utilization", "0.86")], 5, None),
            (vec![("5h-utilization", "0.99")], 0, None),
            (vec![("5h-utilization", "1.02")], 0, Some("5h limit")),
            (vec![("7d_x-utilization", "0.9")], 20, Some("7d_x limit")),
            // Another scale than expected, or no number at all, must not look like much is left.
            (vec![("5h-utilization", "53")], 20, Some("5h limit")),
            (vec![("5h-utilization", "NaN")], 20, Some("5h limit")),
            (
                vec![("5h-utilization", "0.1"), ("7d-utilization", "exceeded")],
                20,
                Some("7d limit"),
            ),
            (
                vec![("overage-utilization", "0"), ("grace-5h-utilization", "0")],
                20,
                Some("does not say"),
            ),
            (
                vec![("5h-utilization", "0.1"), ("overage-in-use", "true")],
                20,
                Some("cost extra"),
            ),
            (vec![], 20, Some("does not say")),
        ] {
            let text = spent(&headers(&values), keep);
            let found = text.as_deref().unwrap_or_default();
            assert_eq!(text.is_some(), reason.is_some(), "{values:?}: {found}");
            assert!(found.contains(reason.unwrap_or_default()), "{found}");
        }
    }

    #[test]
    fn only_a_used_up_plan_counts_as_refused() {
        for (status, expected) in [("rejected", true), ("allowed_warning", false)] {
            assert_eq!(refused(&headers(&[("status", status)])), expected);
        }
        assert!(!refused(&headers(&[("5h-status", "rejected")])));
    }
}
