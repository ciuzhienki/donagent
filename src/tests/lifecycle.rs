use super::*;
use crate::case::State;
use std::sync::Barrier;

fn plan_issue(level: u8, trusted: bool) -> Output {
    Output::PlanIssue {
        min_level: level,
        trusted_only: trusted,
    }
}

fn decision(action: Action) -> Output {
    Output::Decision { action }
}

#[test]
fn signature_delivery_and_payload_are_checked_before_work() {
    let h = hub();
    let valid = demo::sign(&key("SYNDIC_WEBHOOK_SECRET"), demo::ISSUE);
    for bad in ["", "sha256=not-hex", "sha1=abcd"] {
        assert!(h.webhook("one", "issues", bad, demo::ISSUE, NOW).is_err());
    }
    assert!(h.webhook("one", "issues", &valid, demo::PULL, NOW).is_err());
    assert!(h.webhook("", "issues", &valid, demo::ISSUE, NOW).is_err());
    assert_eq!(
        h.webhook("one", "issues", &valid, demo::ISSUE, NOW)
            .unwrap()["case_id"],
        1
    );
    for id in ["one", "two"] {
        assert_eq!(
            h.webhook(id, "issues", &valid, demo::ISSUE, NOW).unwrap()["status"],
            "duplicate"
        );
    }
    let data = changed(demo::ISSUE, |v| {
        v["issue"]["updated_at"] = json!("2020-01-01T00:00:00Z")
    });
    assert_eq!(deliver(&h, &data).unwrap()["status"], "stale");
    let grant = take(&h, "atlas", Kind::Plan);
    assert_eq!(grant.receipt.case_id, 1);
    assert!(h.claim("atlas", &Claim::default(), NOW).unwrap().is_none());
}

#[test]
fn accepted_proposal_never_schedules_a_merge() {
    let h = hub();
    deliver(&h, demo::ISSUE).unwrap();
    assert!(
        h.claim("guest", &filter(Kind::Plan), NOW)
            .unwrap()
            .is_none()
    );
    act(&h, "atlas", Kind::Plan, plan_issue(1, false));
    let work = take(&h, "guest", Kind::Work);
    assert_eq!(work.job.reports.len(), 1);
    let answer = report(
        &work,
        Output::Proposal {
            pull_number: Some(22),
            patch: None,
        },
    );
    assert!(h.submit("sage", &answer, NOW).is_err());
    let mut bad = answer.clone();
    bad.receipt.token = auth::secret().unwrap();
    assert!(h.submit("guest", &bad, NOW).is_err());
    assert!(
        h.submit(
            "guest",
            &report(&work, Output::Review { approved: true }),
            NOW
        )
        .is_err()
    );
    assert_eq!(h.submit("guest", &answer, NOW).unwrap()["duplicate"], false);
    assert_eq!(h.submit("guest", &answer, NOW).unwrap()["duplicate"], true);
    let mut replacement = answer;
    replacement.answer.summary = "Different result".into();
    assert!(h.submit("guest", &replacement, NOW).is_err());
    let manage = take(&h, "atlas", Kind::Decide);
    assert!(!manage.job.reports[1].trusted);
    assert!(
        h.submit("atlas", &report(&manage, decision(Action::Merge)), NOW)
            .is_err()
    );
    assert_eq!(
        h.submit(
            "atlas",
            &report(&manage, decision(Action::AcceptProposal)),
            NOW
        )
        .unwrap()["status"],
        "accepted"
    );
    assert!(h.next_merge(NOW).unwrap().is_none());
    assert!(h.status("guest", 1).unwrap().get("reports").is_none());
    assert!(h.status("sage", 1).is_err());
}

#[test]
fn capability_and_per_project_trust_are_independent() {
    for (level, trusted) in [(1, true), (2, false)] {
        let h = hub();
        deliver(&h, demo::ISSUE).unwrap();
        act(&h, "atlas", Kind::Plan, plan_issue(level, trusted));
        assert!(
            h.claim("guest", &filter(Kind::Work), NOW)
                .unwrap()
                .is_none()
        );
        assert!(
            h.claim("atlas", &filter(Kind::Work), NOW)
                .unwrap()
                .is_none()
        );
        take(&h, "sage", Kind::Work);
    }
    let h = hub();
    let pr = changed(demo::PULL, |v| {
        v["repository"]["id"] = json!(1002);
        v["repository"]["full_name"] = json!(TOOLS);
    });
    deliver(&h, &pr).unwrap();
    act(
        &h,
        "atlas",
        Kind::Plan,
        Output::PlanPull {
            reviewer: "sage".into(),
        },
    );
    assert!(h.claim("ci", &filter(Kind::Test), NOW).unwrap().is_none());
    take(&h, "osaka", Kind::Test);
    take(&h, "ci", Kind::Replicate);
    assert!(
        h.claim(
            "colab",
            &Claim {
                repo: Some(TOOLS.into()),
                kinds: vec![]
            },
            NOW
        )
        .is_err()
    );
}

#[test]
fn author_and_owners_cannot_review_their_own_work() {
    let h = hub();
    let data = changed(demo::ISSUE, |v| v["issue"]["user"]["id"] = json!(11));
    assert_eq!(deliver(&h, &data).unwrap()["status"], "manual");
    for owner in [11, 88] {
        let mut cfg = config();
        cfg.workers.get_mut("sage").unwrap().owner_id = owner;
        let h = open(Path::new(":memory:"), cfg, true);
        deliver(&h, demo::PULL).unwrap();
        let plan = take(&h, "atlas", Kind::Plan);
        assert!(!plan.job.reviewers.contains(&"sage".into()));
        for reviewer in ["sage", "atlas", "guest", "ci"] {
            assert!(
                h.submit(
                    "atlas",
                    &report(
                        &plan,
                        Output::PlanPull {
                            reviewer: reviewer.into()
                        }
                    ),
                    NOW
                )
                .is_err()
            );
        }
    }
}

#[test]
fn expired_claim_is_fenced_and_budget_is_not_refunded() {
    let h = hub();
    deliver(&h, demo::ISSUE).unwrap();
    let grant = take(&h, "atlas", Kind::Plan);
    let due = grant.expires_at;
    assert!(
        h.submit("atlas", &report(&grant, plan_issue(1, false)), due)
            .is_err()
    );
    let new = h.claim("atlas", &filter(Kind::Plan), due).unwrap().unwrap();
    assert_ne!(grant.receipt.token, new.receipt.token);
    assert!(h.release("atlas", &grant.receipt, due).is_err());
    h.release("atlas", &new.receipt, due).unwrap();
    assert_eq!(h.me("atlas", due).unwrap()["remaining"], 23);
    let last = h.claim("atlas", &filter(Kind::Plan), due).unwrap().unwrap();
    assert!(
        h.claim("atlas", &Claim::default(), last.expires_at)
            .unwrap()
            .is_none()
    );
    assert_eq!(h.status("atlas", 1).unwrap()["state"], "manual");
}

#[test]
fn fresh_sha_invalidates_prior_work_and_blocks_late_deliveries() {
    let h = hub();
    approved(&h);
    let old = take(&h, "atlas", Kind::Decide);
    let payload = changed(demo::PULL, |v| {
        v["action"] = json!("synchronize");
        v["pull_request"]["updated_at"] = json!("2026-06-01T09:01:00Z");
        v["pull_request"]["head"]["sha"] = json!("c".repeat(40));
    });
    assert_eq!(deliver(&h, &payload).unwrap()["case_id"], 2);
    assert!(
        h.submit("atlas", &report(&old, decision(Action::Merge)), NOW)
            .is_err()
    );
    let next = take(&h, "atlas", Kind::Plan);
    assert!(next.job.reports.is_empty());
    assert_eq!(next.job.subject.pull.unwrap().head, "c".repeat(40));
    let ambiguous = changed(&payload, |v| {
        v["pull_request"]["title"] = json!("Another description")
    });
    assert_eq!(deliver(&h, &ambiguous).unwrap()["status"], "manual");
}

#[test]
fn impossible_issue_plan_and_missing_trusted_testers_are_handed_off() {
    let h = hub();
    deliver(&h, demo::ISSUE).unwrap();
    assert_eq!(
        act(&h, "atlas", Kind::Plan, plan_issue(3, true))["status"],
        "manual"
    );
    let mut cfg = config();
    cfg.workers.get_mut("ci").unwrap().daily_claims = 0;
    let h = open(Path::new(":memory:"), cfg, true);
    deliver(&h, demo::PULL).unwrap();
    assert!(
        h.claim("atlas", &filter(Kind::Plan), NOW)
            .unwrap()
            .is_none()
    );
    assert_eq!(h.status("atlas", 1).unwrap()["state"], "manual");
}

#[test]
fn conflicts_failures_and_advisory_reports_never_grant_merge_rights() {
    for failed in [Kind::Review, Kind::Replicate, Kind::Test] {
        let h = hub();
        deliver(&h, demo::PULL).unwrap();
        act(
            &h,
            "atlas",
            Kind::Plan,
            Output::PlanPull {
                reviewer: "sage".into(),
            },
        );
        assert!(
            h.claim("osaka", &filter(Kind::Test), NOW)
                .unwrap()
                .is_none()
        );
        act(
            &h,
            "osaka",
            Kind::Replicate,
            Output::Test {
                suite: "docs".into(),
                passed: failed != Kind::Replicate,
            },
        );
        act(
            &h,
            "sage",
            Kind::Review,
            Output::Review {
                approved: failed != Kind::Review,
            },
        );
        assert!(
            h.claim("atlas", &filter(Kind::Decide), NOW)
                .unwrap()
                .is_none()
        );
        let test = take(&h, "ci", Kind::Test);
        assert!(test.job.reports.is_empty());
        assert!(
            h.submit(
                "ci",
                &report(
                    &test,
                    Output::Test {
                        suite: "wrong".into(),
                        passed: true
                    }
                ),
                NOW
            )
            .is_err()
        );
        h.submit(
            "ci",
            &report(
                &test,
                Output::Test {
                    suite: "docs".into(),
                    passed: failed != Kind::Test,
                },
            ),
            NOW,
        )
        .unwrap();
        let manager = take(&h, "atlas", Kind::Decide);
        assert!(
            h.submit("atlas", &report(&manager, decision(Action::Merge)), NOW)
                .is_err()
        );
        assert_eq!(
            h.submit(
                "atlas",
                &report(&manager, decision(Action::RequestChanges)),
                NOW
            )
            .unwrap()["status"],
            "changes_requested"
        );
        assert!(h.next_merge(NOW).unwrap().is_none());
    }
}

#[test]
fn optional_replica_waits_only_until_its_lease_expires() {
    let h = hub();
    deliver(&h, demo::PULL).unwrap();
    act(
        &h,
        "atlas",
        Kind::Plan,
        Output::PlanPull {
            reviewer: "sage".into(),
        },
    );
    let extra = take(&h, "colab", Kind::Replicate);
    act(&h, "sage", Kind::Review, Output::Review { approved: true });
    act(
        &h,
        "ci",
        Kind::Test,
        Output::Test {
            suite: "docs".into(),
            passed: true,
        },
    );
    assert!(
        h.claim("atlas", &filter(Kind::Decide), NOW)
            .unwrap()
            .is_none()
    );
    assert!(
        h.claim("atlas", &filter(Kind::Decide), extra.expires_at)
            .unwrap()
            .is_some()
    );
}

#[test]
fn sqlite_serializes_competing_processes() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("shared.sqlite3");
    let a = open(&db, config(), true);
    let b = open(&db, config(), true);
    deliver(&a, demo::ISSUE).unwrap();
    act(&a, "atlas", Kind::Plan, plan_issue(1, false));
    let barrier = Arc::new(Barrier::new(2));
    let threads = [(a, "guest"), (b, "sage")].map(|(h, name)| {
        let barrier = barrier.clone();
        std::thread::spawn(move || {
            barrier.wait();
            h.claim(name, &filter(Kind::Work), NOW).unwrap().is_some()
        })
    });
    assert_eq!(
        threads
            .into_iter()
            .map(|t| t.join().unwrap())
            .filter(|v| *v)
            .count(),
        1
    );
}

#[test]
fn outbox_fences_old_generations_and_does_not_repeat_unknown_writes() {
    let h = hub();
    queue(&h);
    let a = h.next_merge(NOW).unwrap().unwrap();
    assert!(h.next_merge(NOW + 119).unwrap().is_none());
    let b = h.next_merge(NOW + 120).unwrap().unwrap();
    assert!(
        !h.move_merge(&a, State::Verifying, State::Sending, "", NOW + 120)
            .unwrap()
    );
    assert!(
        h.move_merge(&b, State::Verifying, State::Sending, "", NOW + 120)
            .unwrap()
    );
    assert!(h.next_merge(NOW + 240).unwrap().is_none());
    assert_eq!(h.status("atlas", 1).unwrap()["state"], "uncertain");
}

#[test]
fn policy_revocation_applies_to_persisted_approvals() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.sqlite3");
    let h = open(&path, config(), true);
    queue(&h);
    drop(h);
    let mut cfg = config();
    cfg.projects.get_mut(DOCS).unwrap().trusted.remove("sage");
    let h = open(&path, cfg, true);
    assert!(h.next_merge(NOW).unwrap().is_none());
    assert_eq!(h.status("atlas", 1).unwrap()["state"], "manual");
}
