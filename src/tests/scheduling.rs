use super::*;

#[test]
fn daily_budgets_and_recently_served_project_rotation() {
    let mut cfg = config();
    cfg.workers.get_mut("atlas").unwrap().daily_claims = 2;
    cfg.projects.get_mut(TOOLS).unwrap().daily_claims = 1;
    let h = open(Path::new(":memory:"), cfg, true);
    deliver(&h, demo::PULL).unwrap();
    deliver(&h, demo::ISSUE).unwrap();
    for repo in [DOCS, TOOLS] {
        let grant = take(&h, "atlas", Kind::Plan);
        assert_eq!(grant.job.subject.repo, repo);
        h.release("atlas", &grant.receipt, NOW).unwrap();
    }
    assert!(h.claim("atlas", &Claim::default(), NOW).unwrap().is_none());
    assert_eq!(h.me("atlas", NOW + 86400).unwrap()["remaining"], 2);
    assert!(
        h.claim("atlas", &Claim::default(), NOW + 86400)
            .unwrap()
            .is_some()
    );
}

#[test]
fn reviewer_invitation_expires_and_test_owners_must_be_distinct() {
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
    let request = filter(Kind::Review);
    assert!(h.claim("birch", &request, NOW).unwrap().is_none());
    assert!(h.claim("birch", &request, NOW + 90).unwrap().is_some());
}

#[test]
fn a_reviewer_cannot_consume_the_only_independent_test_owner() {
    let mut cfg = config();
    cfg.workers.get_mut("ci").unwrap().owner_id = 12;
    let h = open(Path::new(":memory:"), cfg, true);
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
        h.claim("birch", &filter(Kind::Review), NOW)
            .unwrap()
            .is_none()
    );
    let later = NOW + 90;
    assert!(
        h.claim("birch", &filter(Kind::Review), later)
            .unwrap()
            .is_none()
    );
    assert!(
        h.claim("sage", &filter(Kind::Review), later)
            .unwrap()
            .is_some()
    );
    assert!(h.claim("ci", &filter(Kind::Test), later).unwrap().is_some());
}

#[test]
fn a_community_runner_cannot_occupy_a_trusted_owners_slot() {
    let mut cfg = config();
    cfg.workers.get_mut("osaka").unwrap().owner_id = 21;
    let h = open(Path::new(":memory:"), cfg, true);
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
        h.claim("osaka", &filter(Kind::Replicate), NOW)
            .unwrap()
            .is_none()
    );
    take(&h, "ci", Kind::Test);
    take(&h, "modal", Kind::Replicate);
}
