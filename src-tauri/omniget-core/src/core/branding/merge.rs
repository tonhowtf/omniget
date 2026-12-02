use std::collections::{HashMap, HashSet};

use serde_json::Value;

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Plan {
    pub pull: Vec<Value>,
    pub push: Vec<Value>,
    pub drop_local: Vec<String>,
    pub delete_remote: Vec<String>,
}

fn stamp(b: &Value) -> &str {
    b["alterado"].as_str().unwrap_or("")
}

fn remote_brand(item: &Value) -> Option<Value> {
    let id = item["id"].as_str()?;
    let mut dados = item.get("dados").filter(|d| d.is_object())?.clone();
    dados["id"] = Value::String(id.to_string());
    if let Some(key) = item["chaveMcp"].as_str() {
        dados["chaveMcp"] = Value::String(key.to_string());
    }
    if dados["alterado"].as_str().is_none() {
        dados["alterado"] = item["atualizado"].clone();
    }
    Some(dados)
}

// Newer `alterado` wins; a brand gone from one side is deleted only when the other side never changed it since the last sync.
pub fn plan(
    local: &[Value],
    synced: &HashMap<String, String>,
    tombstones: &[String],
    remote: &[Value],
) -> Plan {
    let mut out = Plan::default();
    let dead: HashSet<&str> = tombstones.iter().map(String::as_str).collect();
    let by_id: HashMap<&str, &Value> = local
        .iter()
        .filter_map(|b| Some((b["id"].as_str()?, b)))
        .collect();
    let mut seen = HashSet::new();
    for item in remote {
        let Some(r) = remote_brand(item) else {
            continue;
        };
        let id = r["id"].as_str().unwrap_or_default().to_string();
        seen.insert(id.clone());
        if dead.contains(id.as_str()) {
            let untouched = synced.get(&id).is_none_or(|s| s.as_str() >= stamp(&r));
            if untouched {
                out.delete_remote.push(id);
            } else {
                out.pull.push(r);
            }
            continue;
        }
        match by_id.get(id.as_str()) {
            None => out.pull.push(r),
            Some(l) => {
                let (lt, rt) = (stamp(l), stamp(&r));
                if rt > lt
                    || (rt == lt
                        && l.get("chaveMcp") != r.get("chaveMcp")
                        && r.get("chaveMcp").is_some())
                {
                    out.pull.push(r);
                } else if lt > rt {
                    out.push.push((*l).clone());
                }
            }
        }
    }
    for l in local {
        let Some(id) = l["id"].as_str() else { continue };
        if seen.contains(id) {
            continue;
        }
        if synced.get(id).is_some_and(|s| s == stamp(l)) {
            out.drop_local.push(id.to_string());
        } else {
            out.push.push(l.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn b(id: &str, at: &str) -> Value {
        json!({"id": id, "nome": id, "alterado": at})
    }

    fn r(id: &str, at: &str) -> Value {
        json!({"id": id, "chaveMcp": format!("bkb_{id}"), "atualizado": at, "dados": {"nome": id, "alterado": at}})
    }

    #[test]
    fn newer_side_wins() {
        let local = [b("a", "2026-11-02"), b("b", "2026-11-01")];
        let remote = [r("a", "2026-11-01"), r("b", "2026-11-02")];
        let p = plan(&local, &HashMap::new(), &[], &remote);
        assert_eq!(p.push.len(), 1);
        assert_eq!(p.push[0]["id"], "a");
        assert_eq!(p.pull.len(), 1);
        assert_eq!(p.pull[0]["id"], "b");
        assert_eq!(p.pull[0]["chaveMcp"], "bkb_b");
    }

    #[test]
    fn new_on_either_side_is_copied() {
        let p = plan(&[b("mine", "1")], &HashMap::new(), &[], &[r("theirs", "1")]);
        assert_eq!(p.push[0]["id"], "mine");
        assert_eq!(p.pull[0]["id"], "theirs");
        assert!(p.drop_local.is_empty() && p.delete_remote.is_empty());
    }

    #[test]
    fn deleted_elsewhere_only_when_untouched() {
        let synced = HashMap::from([
            ("a".to_string(), "1".to_string()),
            ("b".to_string(), "1".to_string()),
        ]);
        let p = plan(&[b("a", "1"), b("b", "2")], &synced, &[], &[]);
        assert_eq!(p.drop_local, vec!["a".to_string()]);
        assert_eq!(p.push[0]["id"], "b");
    }

    #[test]
    fn local_delete_reaches_remote_unless_edited_there() {
        let synced = HashMap::from([
            ("a".to_string(), "1".to_string()),
            ("b".to_string(), "1".to_string()),
        ]);
        let tomb = ["a".to_string(), "b".to_string()];
        let p = plan(&[], &synced, &tomb, &[r("a", "1"), r("b", "2")]);
        assert_eq!(p.delete_remote, vec!["a".to_string()]);
        assert_eq!(p.pull[0]["id"], "b");
    }

    #[test]
    fn equal_stamps_do_nothing() {
        let mut l = b("a", "1");
        l["chaveMcp"] = json!("bkb_a");
        let p = plan(&[l], &HashMap::new(), &[], &[r("a", "1")]);
        assert_eq!(p, Plan::default());
    }
}
