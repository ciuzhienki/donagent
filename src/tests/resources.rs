use super::*;
use crate::{Command, Options};
use clap::Parser;

fn manager(job: crate::protocol::Job, args: &[&str]) -> Answer {
    let cmd = Options::try_parse_from(["syndic", "manage"].into_iter().chain(args.iter().copied()))
        .unwrap();
    let Command::Manage(policy) = cmd.action else {
        panic!("Expected manager");
    };
    policy.handle(job).unwrap()
}

#[test]
fn two_independent_trusted_results_can_resolve_a_dispute() {
    for passed in [true, false] {
        let mut cfg = config();
        cfg.projects
            .get_mut(DOCS)
            .unwrap()
            .trusted
            .insert("modal".into());
        let h = open(Path::new(":memory:"), cfg, true);
        deliver(&h, demo::PULL).unwrap();
        let plan = take(&h, "atlas", Kind::Plan);
        let answer = manager(plan.job, &["--reviewer", "sage"]);
        assert_eq!(
            answer.output,
            Output::PlanPull {
                reviewer: "sage".into()
            }
        );
        h.submit(
            "atlas",
            &Report {
                answer,
                receipt: plan.receipt,
            },
            NOW,
        )
        .unwrap();
        act(&h, "sage", Kind::Review, Output::Review { approved: true });
        act(
            &h,
            "colab",
            Kind::Replicate,
            Output::Test {
                suite: "docs".into(),
                passed: false,
            },
        );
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
        for name in ["ci", "colab", "osaka"] {
            assert!(
                h.claim(name, &filter(Kind::Confirm), NOW)
                    .unwrap()
                    .is_none()
            );
        }
        let confirm = take(&h, "modal", Kind::Confirm);
        assert!(confirm.job.reports.is_empty());
        h.submit(
            "modal",
            &report(
                &confirm,
                Output::Test {
                    suite: "docs".into(),
                    passed,
                },
            ),
            NOW,
        )
        .unwrap();
        let decide = take(&h, "atlas", Kind::Decide);
        let answer = manager(decide.job, &["--request-merge"]);
        let status = h
            .submit(
                "atlas",
                &Report {
                    answer,
                    receipt: decide.receipt,
                },
                NOW,
            )
            .unwrap();
        assert_eq!(
            status["status"],
            if passed {
                "queued"
            } else {
                "changes_requested"
            }
        );
    }
}

#[test]
fn default_manager_does_not_request_a_write() {
    for reject in [true, false] {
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
        act(
            &h,
            "sage",
            Kind::Review,
            Output::Review { approved: !reject },
        );
        act(
            &h,
            "ci",
            Kind::Test,
            Output::Test {
                suite: "docs".into(),
                passed: true,
            },
        );
        let answer = manager(take(&h, "atlas", Kind::Decide).job, &[]);
        assert_eq!(
            answer.output,
            Output::Decision {
                action: if reject {
                    Action::RequestChanges
                } else {
                    Action::Manual
                }
            }
        );
    }
}

#[test]
fn a_worker_can_pause_and_resume_without_forfeiting_a_lease() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.sqlite3");
    let h = open(&path, config(), false);
    deliver(&h, demo::ISSUE).unwrap();
    let task = take(&h, "atlas", Kind::Plan);
    h.budget("atlas", 0).unwrap();
    drop(h);
    let h = open(&path, config(), false);
    assert_eq!(h.me("atlas", NOW).unwrap()["daily_claims"], 0);
    assert!(h.budget("atlas", 26).is_err());
    h.release("atlas", &task.receipt, NOW).unwrap();
    assert!(h.claim("atlas", &Claim::default(), NOW).unwrap().is_none());
    h.budget("atlas", 2).unwrap();
    assert_eq!(h.me("atlas", NOW).unwrap()["remaining"], 1);
    take(&h, "atlas", Kind::Plan);
    assert_eq!(h.me("atlas", NOW).unwrap()["remaining"], 0);
}

#[test]
fn elected_manager_can_be_replaced_after_the_invitation_window() {
    let mut cfg = config();
    cfg.projects
        .get_mut(DOCS)
        .unwrap()
        .managers
        .insert("birch".into());
    let h = open(Path::new(":memory:"), cfg, true);
    deliver(&h, demo::PULL).unwrap();
    let status = h.status("atlas", 1).unwrap();
    let first = status["tasks"][0]["invited"].as_str().unwrap();
    let other = if first == "atlas" { "birch" } else { "atlas" };
    assert!(
        h.claim(other, &filter(Kind::Plan), NOW + 89)
            .unwrap()
            .is_none()
    );
    assert!(
        h.claim(other, &filter(Kind::Plan), NOW + 90)
            .unwrap()
            .is_some()
    );
    assert!(
        h.claim(first, &filter(Kind::Plan), NOW + 90)
            .unwrap()
            .is_none()
    );
}

#[test]
fn history_survives_replacement_without_exposing_receipts() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("private.sqlite3");
    let h = open(&path, config(), false);
    deliver(&h, demo::PULL).unwrap();
    let grant = take(&h, "atlas", Kind::Plan);
    let newer = changed(demo::PULL, |v| v["action"] = json!("closed"));
    deliver(&h, &newer).unwrap();
    let view = crate::store::inspect(&path, Some(1)).unwrap();
    assert_eq!(view["current"], false);
    assert!(!view.to_string().contains(&grant.receipt.token));
    assert!(h.status("atlas", 1).is_err());
    #[cfg(unix)]
    {
        use std::os::unix::fs::{PermissionsExt, symlink};
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let link = dir.path().join("symlink");
        symlink(&path, &link).unwrap();
        assert!(crate::store::inspect(&link, Some(1)).is_err());
    }
}

#[test]
fn manager_draw_skips_busy_paused_and_conflicting_owners() {
    for excluded in ["paused", "busy", "conflict"] {
        let mut cfg = config();
        cfg.projects
            .get_mut(DOCS)
            .unwrap()
            .managers
            .insert("birch".into());
        if excluded == "conflict" {
            cfg.workers.get_mut("ci").unwrap().owner_id = 11;
        }
        let h = open(Path::new(":memory:"), cfg, true);
        if excluded == "paused" {
            h.budget("atlas", 0).unwrap();
        } else if excluded == "busy" {
            deliver(&h, demo::ISSUE).unwrap();
            take(&h, "atlas", Kind::Plan);
        }
        let id = deliver(&h, demo::PULL).unwrap()["case_id"]
            .as_i64()
            .unwrap();
        let view = h.status("birch", id).unwrap();
        assert_eq!(view["tasks"][0]["invited"], "birch");
        assert_eq!(view["subject"]["author_id"], 88);
        assert_eq!(take(&h, "birch", Kind::Plan).receipt.case_id, id);
        let view = h.status("birch", id).unwrap();
        assert_eq!(view["tasks"][0]["expires_at"], NOW + 900);
    }
}

#[test]
fn a_paused_team_can_resume_without_waiting_out_an_invitation() {
    let h = hub();
    h.budget("atlas", 0).unwrap();
    deliver(&h, demo::ISSUE).unwrap();
    assert!(h.status("atlas", 1).unwrap()["tasks"][0]["invited"].is_null());
    h.budget("atlas", 2).unwrap();
    take(&h, "atlas", Kind::Plan);
}
