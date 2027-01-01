use serde_json::json;

use super::*;
use crate::core::assist::db::AssistDb;

fn artifact_criterion(id: &str, path: &str, contains: &str) -> Criterion {
    Criterion {
        id: id.into(),
        version: 1,
        kind: CriterionKind::Artifact,
        severity: Severity::Required,
        title: format!("{path} contains {contains}"),
        spec: json!({ "path": path, "contains": [contains] }),
        origin: Origin::User,
        acceptance: Acceptance::Auto,
    }
}

#[test]
fn a28_the_missions_migration_applies_over_an_old_file_and_keeps_its_data() {
    use crate::core::assist::db::Migration;
    let dir = std::env::temp_dir().join(format!("omniget-mig-{}", crate::core::assist::new_id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("assist.db");
    let old: Vec<Migration> = crate::core::assist::db::all_migrations()
        .into_iter()
        .filter(|m| m.module != "missions")
        .collect();
    {
        let db = AssistDb::open_with(&path, &old).unwrap();
        db.with(|c| c.execute("INSERT INTO bots_skill_bindings(bot_id, skill, hash, created_at, updated_at) VALUES ('b','s','h',1,1)", [])).unwrap();
    }
    let mut broken = old.clone();
    broken.push(Migration {
        module: "missions",
        version: 1,
        sql: "CREATE TABLE missions_missions(id TEXT); INSERT INTO nowhere VALUES (1);",
    });
    assert!(AssistDb::open_with(&path, &broken).is_err());
    let db = AssistDb::open(&path).unwrap();
    let n: i64 = db
        .with(|c| c.query_row("SELECT count(*) FROM bots_skill_bindings", [], |r| r.get(0)))
        .unwrap();
    assert_eq!(n, 1);
    let backups = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().contains(".bak-"))
        .count();
    assert!(backups >= 1);
    let d = create(
        &db,
        NewMission {
            objective: "x".into(),
            criteria: vec![artifact_criterion("c1", "a", "b")],
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(d.mission.state, MissionState::Draft);
}

#[test]
fn a_mission_that_delivers_a_folder_ends_checked() {
    let dir = tempfile::tempdir().unwrap();
    // macOS temp folders sit behind a symlink, which the confined reader refuses.
    let root = dir.path().canonicalize().unwrap().join("work");
    let made = root.join("site").join("maçã");
    std::fs::create_dir_all(&made).unwrap();
    std::fs::write(root.join("site").join("index.html"), "<h1>ready</h1>").unwrap();
    std::fs::write(made.join("photo.txt"), "x").unwrap();
    let db = AssistDb::open(&dir.path().join("assist.db")).unwrap();
    let wanted = Criterion {
        id: "c1".into(),
        version: 1,
        kind: CriterionKind::Command,
        severity: Severity::Required,
        title: "the site is there".into(),
        spec: json!({ "command": "git --version", "artifacts": ["site"] }),
        origin: Origin::User,
        acceptance: Acceptance::Auto,
    };
    let mission = create(
        &db,
        NewMission {
            objective: "a site".into(),
            criteria: vec![wanted],
            ..Default::default()
        },
    )
    .unwrap()
    .mission;
    for state in [MissionState::Queued, MissionState::Running] {
        transition(&db, &mission.id, state, "test", None).unwrap();
    }
    for task in tasks(&db, &mission.id).unwrap() {
        claim(&db, &task.id, "worker", 60_000, now_ms()).unwrap();
        task_started(&db, &task.id, "worker", "job").unwrap();
        let end = TaskEnd::Done {
            result: "made the site".into(),
        };
        finish_task(&db, &task.id, "worker", end).unwrap();
    }
    let now = |c: &Criterion| verify::digest_for(Some(&root), c);
    let check = || {
        let criterion = &criteria(&db, &mission.id, None).unwrap()[0];
        let ran = crate::core::process::std_command("git")
            .arg("--version")
            .output()
            .unwrap();
        let outcome = verify::command_outcome(
            ran.status.code().map(i64::from),
            false,
            &String::from_utf8_lossy(&ran.stdout),
            now(criterion).expect("the folder can be read"),
            "git --version",
        );
        assert_eq!(outcome.status, "pass", "{}", outcome.evidence);
        let receipt = NewReceipt {
            mission_id: mission.id.clone(),
            criterion_id: criterion.id.clone(),
            criterion_version: criterion.version,
            task_id: None,
            run_id: None,
            artifact_ref: outcome.artifact_ref,
            artifact_digest: outcome.digest,
            verifier: "command".into(),
            verifier_version: verify::VERIFIER_VERSION.into(),
            status: outcome.status,
            exit_code: None,
            confidence: None,
            evidence: outcome.evidence,
        };
        record_receipt(&db, receipt).unwrap();
    };
    check();
    std::fs::write(made.join("late.txt"), "changed after the check").unwrap();
    assert_eq!(
        complete(&db, &mission.id, &now).unwrap().0.state,
        MissionState::Running
    );
    check();
    assert_eq!(
        complete(&db, &mission.id, &now).unwrap().0.state,
        MissionState::Succeeded
    );
}
