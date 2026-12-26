use std::collections::{BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

use super::scan::{fits_windows, Entry, Stamp};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Agreed {
    pub id: String,
}

pub type Base = HashMap<String, Agreed>;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Direction {
    #[default]
    Both,
    Send,
    Receive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Choice {
    Here,
    There,
    Both,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Why {
    BothChanged,
    BothNew,
    DeletedHere,
    DeletedThere,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Old {
    pub on_disk: String,
    pub stamp: Stamp,
}

impl From<&Entry> for Old {
    fn from(entry: &Entry) -> Self {
        Self {
            on_disk: entry.on_disk().to_string(),
            stamp: entry.stamp(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Copy {
    pub path: String,
    pub from: Entry,
    pub replaces: Option<Old>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Removal {
    pub path: String,
    pub old: Old,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Conflict {
    pub path: String,
    pub why: Why,
    pub here: Option<Entry>,
    pub there: Option<Entry>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub send: Vec<Copy>,
    pub receive: Vec<Copy>,
    pub remove_here: Vec<Removal>,
    pub remove_there: Vec<Removal>,
    pub conflicts: Vec<Conflict>,
    pub impossible: Vec<String>,
    #[serde(skip)]
    pub settled: Vec<(String, String)>,
    #[serde(skip)]
    pub dropped: Vec<String>,
}

impl Plan {
    pub fn is_empty(&self) -> bool {
        self.send.is_empty()
            && self.receive.is_empty()
            && self.remove_here.is_empty()
            && self.remove_there.is_empty()
            && self.conflicts.is_empty()
    }

    pub fn removes_a_lot(&self, base: usize) -> bool {
        let removed = self.remove_here.len().max(self.remove_there.len());
        (removed > 1 && removed >= base) || (removed > 20 && removed * 4 > base)
    }

    pub fn removals(&self) -> usize {
        self.remove_here.len() + self.remove_there.len()
    }

    pub fn only(&mut self, direction: Direction) {
        match direction {
            Direction::Both => {}
            Direction::Send => {
                self.receive.clear();
                self.remove_here.clear();
            }
            Direction::Receive => {
                self.send.clear();
                self.remove_there.clear();
            }
        }
    }
}

fn copy(from: &Entry, over: Option<&Entry>) -> Copy {
    Copy {
        path: from.path.clone(),
        from: from.clone(),
        replaces: over.map(Old::from),
    }
}

fn removal(entry: &Entry) -> Removal {
    Removal {
        path: entry.path.clone(),
        old: entry.into(),
    }
}

pub struct Sides<'a> {
    pub here: &'a [Entry],
    pub there: &'a [Entry],
    pub there_is_windows: bool,
    pub here_is_windows: bool,
}

pub fn plan(
    base: &Base,
    sides: &Sides<'_>,
    gone_here: &dyn Fn(&str) -> bool,
    gone_there: &dyn Fn(&str) -> bool,
) -> Plan {
    let index = |entries: &'_ [Entry]| -> HashMap<String, usize> {
        entries
            .iter()
            .enumerate()
            .map(|(at, e)| (e.path.clone(), at))
            .collect()
    };
    let (here_at, there_at) = (index(sides.here), index(sides.there));
    let paths: BTreeSet<&str> = base
        .keys()
        .map(String::as_str)
        .chain(sides.here.iter().map(|e| e.path.as_str()))
        .chain(sides.there.iter().map(|e| e.path.as_str()))
        .collect();
    let mut out = Plan::default();
    for path in paths {
        let here = here_at.get(path).map(|at| &sides.here[*at]);
        let there = there_at.get(path).map(|at| &sides.there[*at]);
        let agreed = base.get(path).map(|a| a.id.as_str());
        match (here, there) {
            (None, None) => out.dropped.push(path.to_string()),
            (Some(h), Some(t)) if h.id == t.id => {
                out.settled.push((path.to_string(), h.id.clone()));
            }
            (Some(h), Some(t)) => match agreed {
                Some(a) if a == t.id => out.send.push(copy(h, Some(t))),
                Some(a) if a == h.id => out.receive.push(copy(t, Some(h))),
                _ => out.conflicts.push(Conflict {
                    path: path.to_string(),
                    why: if agreed.is_some() {
                        Why::BothChanged
                    } else {
                        Why::BothNew
                    },
                    here: Some(h.clone()),
                    there: Some(t.clone()),
                }),
            },
            (Some(h), None) if !gone_there(path) => out.dropped.push(h.path.clone()),
            (Some(h), None) => match agreed {
                Some(a) if a == h.id => out.remove_here.push(removal(h)),
                Some(_) => out.conflicts.push(Conflict {
                    path: path.to_string(),
                    why: Why::DeletedThere,
                    here: Some(h.clone()),
                    there: None,
                }),
                None if sides.there_is_windows && !fits_windows(path) => {
                    out.impossible.push(path.to_string());
                }
                None => out.send.push(copy(h, None)),
            },
            (None, Some(t)) if !gone_here(path) => out.dropped.push(t.path.clone()),
            (None, Some(t)) => match agreed {
                Some(a) if a == t.id => out.remove_there.push(removal(t)),
                Some(_) => out.conflicts.push(Conflict {
                    path: path.to_string(),
                    why: Why::DeletedHere,
                    here: None,
                    there: Some(t.clone()),
                }),
                None if sides.here_is_windows && !fits_windows(path) => {
                    out.impossible.push(path.to_string());
                }
                None => out.receive.push(copy(t, None)),
            },
        }
    }
    out
}

pub fn other_name(path: &str, owner: &str) -> String {
    let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem, format!(".{extension}")),
        _ => (name, String::new()),
    };
    let owner: String = owner
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' {
                c
            } else {
                ' '
            }
        })
        .collect();
    let owner = owner.split_whitespace().collect::<Vec<_>>().join(" ");
    let name = format!("{stem} ({owner}){extension}");
    if folder.is_empty() {
        name
    } else {
        format!("{folder}/{name}")
    }
}

pub fn resolve(
    plan: &mut Plan,
    choices: &HashMap<String, Choice>,
    all: Option<Choice>,
) -> Vec<(String, Conflict)> {
    let mut both = Vec::new();
    plan.conflicts.retain(|conflict| {
        let Some(choice) = choices.get(&conflict.path).copied().or(all) else {
            return true;
        };
        match (choice, &conflict.here, &conflict.there) {
            (Choice::Here, Some(h), t) => plan.send.push(copy(h, t.as_ref())),
            (Choice::There, h, Some(t)) => plan.receive.push(copy(t, h.as_ref())),
            (Choice::Here, None, Some(t)) => plan.remove_there.push(removal(t)),
            (Choice::There, Some(h), None) => plan.remove_here.push(removal(h)),
            (Choice::Both, Some(h), None) => plan.send.push(copy(h, None)),
            (Choice::Both, None, Some(t)) => plan.receive.push(copy(t, None)),
            (Choice::Both, Some(_), Some(_)) => {
                both.push((conflict.path.clone(), conflict.clone()));
            }
            (_, None, None) => {}
        }
        false
    });
    both
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(path: &str, id: &str) -> Entry {
        Entry {
            path: path.into(),
            real: None,
            size: 1,
            modified_ns: 1,
            id: id.into(),
            exec: None,
        }
    }

    fn base(items: &[(&str, &str)]) -> Base {
        items
            .iter()
            .map(|(p, id)| ((*p).to_string(), Agreed { id: (*id).into() }))
            .collect()
    }

    fn run(b: &[(&str, &str)], h: &[(&str, &str)], t: &[(&str, &str)]) -> Plan {
        let list = |items: &[(&str, &str)]| -> Vec<Entry> {
            items.iter().map(|(p, id)| entry(p, id)).collect()
        };
        plan(
            &base(b),
            &Sides {
                here: &list(h),
                there: &list(t),
                there_is_windows: true,
                here_is_windows: false,
            },
            &|_| true,
            &|_| true,
        )
    }

    fn sent(plan: &Plan) -> Vec<&str> {
        plan.send.iter().map(|c| c.path.as_str()).collect()
    }

    #[test]
    fn every_combination_of_changes_has_one_answer() {
        let same = run(&[("a", "1")], &[("a", "1")], &[("a", "1")]);
        assert!(same.is_empty());
        let edited_here = run(&[("a", "1")], &[("a", "2")], &[("a", "1")]);
        assert_eq!(sent(&edited_here), vec!["a"]);
        assert!(edited_here.receive.is_empty());
        let edited_there = run(&[("a", "1")], &[("a", "1")], &[("a", "2")]);
        assert_eq!(edited_there.receive.len(), 1);
        assert!(edited_there.send.is_empty());
        let same_edit = run(&[("a", "1")], &[("a", "2")], &[("a", "2")]);
        assert!(same_edit.is_empty());
        assert_eq!(same_edit.settled, vec![("a".into(), "2".into())]);
        let both = run(&[("a", "1")], &[("a", "2")], &[("a", "3")]);
        assert_eq!(both.conflicts[0].why, Why::BothChanged);
        assert!(both.send.is_empty() && both.receive.is_empty());
        let deleted_here = run(&[("a", "1")], &[], &[("a", "1")]);
        assert_eq!(deleted_here.remove_there.len(), 1);
        let deleted_there = run(&[("a", "1")], &[("a", "1")], &[]);
        assert_eq!(deleted_there.remove_here.len(), 1);
        let deleted_both = run(&[("a", "1")], &[], &[]);
        assert!(deleted_both.is_empty());
        assert_eq!(deleted_both.dropped, vec!["a".to_string()]);
        let kept = run(&[("a", "1")], &[("a", "2")], &[]);
        assert_eq!(kept.conflicts[0].why, Why::DeletedThere);
        assert!(kept.remove_here.is_empty());
        let kept = run(&[("a", "1")], &[], &[("a", "2")]);
        assert_eq!(kept.conflicts[0].why, Why::DeletedHere);
        assert!(kept.remove_there.is_empty());
    }

    #[test]
    fn a_first_sync_never_deletes_or_replaces() {
        let plan = run(&[], &[("a", "1"), ("b", "1")], &[("b", "2"), ("c", "1")]);
        assert_eq!(sent(&plan), vec!["a"]);
        assert_eq!(plan.receive[0].path, "c");
        assert_eq!(plan.conflicts[0].why, Why::BothNew);
        assert!(plan.remove_here.is_empty() && plan.remove_there.is_empty());
    }

    #[test]
    fn a_file_that_became_ignored_is_not_deleted_on_the_other_side() {
        let list = [entry("logs/a", "1")];
        let plan = plan(
            &base(&[("logs/a", "1")]),
            &Sides {
                here: &[],
                there: &list,
                there_is_windows: false,
                here_is_windows: false,
            },
            &|_| false,
            &|_| true,
        );
        assert!(plan.is_empty());
        assert_eq!(plan.dropped, vec!["logs/a".to_string()]);
    }

    #[test]
    fn names_windows_cannot_store_are_reported() {
        let plan = run(&[], &[("a:b.txt", "1"), ("ok.txt", "1")], &[]);
        assert_eq!(sent(&plan), vec!["ok.txt"]);
        assert_eq!(plan.impossible, vec!["a:b.txt".to_string()]);
    }

    #[test]
    fn choices_settle_conflicts_one_by_one_or_all_at_once() {
        let make = || {
            run(
                &[("a", "1"), ("b", "1"), ("c", "1")],
                &[("a", "2"), ("b", "2"), ("c", "2")],
                &[("a", "3"), ("b", "3")],
            )
        };
        let mut plan = make();
        assert_eq!(plan.conflicts.len(), 3);
        let one = HashMap::from([("a".to_string(), Choice::Here)]);
        assert!(resolve(&mut plan, &one, None).is_empty());
        assert_eq!(sent(&plan), vec!["a"]);
        assert!(plan.send[0].replaces.is_some());
        assert_eq!(plan.conflicts.len(), 2);
        let mut plan = make();
        resolve(&mut plan, &HashMap::new(), Some(Choice::There));
        assert_eq!(plan.receive.len(), 2);
        assert_eq!(plan.remove_here.len(), 1);
        let mut plan = make();
        let both = resolve(&mut plan, &HashMap::new(), Some(Choice::Both));
        assert_eq!(both.len(), 2);
        assert_eq!(sent(&plan), vec!["c"]);
    }

    #[test]
    fn one_way_projects_never_touch_the_source() {
        let make = || {
            run(
                &[("a", "1"), ("b", "1"), ("c", "1")],
                &[("a", "2"), ("b", "1"), ("c", "1"), ("d", "1")],
                &[("a", "1"), ("b", "2"), ("e", "1")],
            )
        };
        let mut plan = make();
        plan.only(Direction::Send);
        assert_eq!(sent(&plan), vec!["a", "d"]);
        assert!(plan.receive.is_empty() && plan.remove_here.is_empty());
        let mut plan = make();
        plan.only(Direction::Receive);
        assert!(plan.send.is_empty() && plan.remove_there.is_empty());
        assert_eq!(plan.receive.len(), 2);
        assert_eq!(plan.remove_here.len(), 1);
    }

    #[test]
    fn large_deletions_are_noticed() {
        let names: Vec<String> = (0..40).map(|i| format!("f{i}")).collect();
        let before: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), "1")).collect();
        let plan = run(&before, &before[..10], &before);
        assert!(plan.removes_a_lot(before.len()));
        let plan = run(&before, &before[..38], &before);
        assert!(!plan.removes_a_lot(before.len()));
        let few = &before[..3];
        let plan = run(few, &[], few);
        assert!(plan.removes_a_lot(few.len()));
        let one = &before[..1];
        assert!(!run(one, &[], one).removes_a_lot(1));
    }

    #[test]
    fn the_second_copy_has_a_readable_name() {
        assert_eq!(
            other_name("a/b.txt", "OFFICE-LAPTOP"),
            "a/b (OFFICE-LAPTOP).txt"
        );
        assert_eq!(other_name("Makefile", "My/PC: 1"), "Makefile (My PC 1)");
        assert_eq!(other_name(".env", "PC"), ".env (PC)");
    }
}
