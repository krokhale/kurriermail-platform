//! Creation references apply only to typed record IDs, never arbitrary mail data.
use serde_json::{Map, Value};

pub(super) fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 255
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

pub(super) fn resolve(value: &str, ids: &Map<String, Value>) -> String {
    value
        .strip_prefix('#')
        .and_then(|key| ids.get(key))
        .and_then(Value::as_str)
        .unwrap_or(value)
        .to_owned()
}

pub(super) fn record(value: &mut Value, ids: &Map<String, Value>) -> Result<(), ()> {
    let Some(object) = value.as_object_mut() else {
        return Ok(());
    };
    for field in ["parentId", "emailId", "identityId"] {
        if let Some(Value::String(value)) = object.get_mut(field) {
            *value = resolve(value, ids);
        }
    }
    if let Some(Value::Object(mailboxes)) = object.get_mut("mailboxIds") {
        let mut result = Map::new();
        for (key, value) in std::mem::take(mailboxes) {
            if result.insert(resolve(&key, ids), value).is_some() {
                return Err(());
            }
        }
        *mailboxes = result;
    }
    let names = object
        .keys()
        .filter(|key| key.starts_with("mailboxIds/#"))
        .cloned()
        .collect::<Vec<_>>();
    for name in names {
        let resolved = resolve(&name[11..], ids);
        let key = format!("mailboxIds/{resolved}");
        if key != name {
            if object.contains_key(&key) {
                return Err(());
            }
            let value = object.remove(&name).ok_or(())?;
            object.insert(key, value);
        }
    }
    Ok(())
}

pub(super) fn arguments(
    method: &str,
    args: &mut Value,
    ids: &Map<String, Value>,
) -> Result<(), ()> {
    // Mailbox/set resolves inside its serialized dependency loop, including this
    // call's own creates. Resolving it early would shadow reused local names.
    // Import owns mailbox-key failures per item, rather than failing neighbors.
    if matches!(method, "Mailbox/set" | "Email/import")
        || method == "Email/set" && !super::email_mutation::has_draft_create(args)
    {
        return Ok(());
    }
    if matches!(
        method,
        "Email/set" | "Email/import" | "Email/copy" | "EmailSubmission/set"
    ) {
        for field in ["create", "emails"] {
            if let Some(items) = args.get_mut(field).and_then(Value::as_object_mut) {
                for value in items.values_mut() {
                    record(value, ids)?;
                    if method == "Email/copy"
                        && let Some(Value::String(value)) = value.get_mut("id")
                    {
                        *value = resolve(value, ids);
                    }
                }
            }
        }
        if let Some(items) = args.get_mut("update").and_then(Value::as_object_mut) {
            let mut result = Map::new();
            for (key, mut value) in std::mem::take(items) {
                record(&mut value, ids)?;
                if result.insert(resolve(&key, ids), value).is_some() {
                    return Err(());
                }
            }
            *items = result;
        }
        if let Some(items) = args.get_mut("destroy").and_then(Value::as_array_mut) {
            for item in items {
                if let Value::String(value) = item {
                    *value = resolve(value, ids);
                }
            }
        }
        if let Some(items) = args
            .get_mut("onSuccessUpdateEmail")
            .and_then(Value::as_object_mut)
        {
            for value in items.values_mut() {
                record(value, ids)?;
            }
        }
    }
    Ok(())
}

pub(super) fn collect(result: &Value, ids: &mut Map<String, Value>) {
    if let Some(created) = result["created"].as_object() {
        for (key, item) in created {
            if let Some(id) = item["id"].as_str() {
                ids.insert(key.clone(), Value::String(id.to_owned()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_id_fields_change_and_alias_collisions_fail() {
        let ids = Map::from_iter([("folder".into(), json!("actual"))]);
        let mut args = json!({"create":{"draft":{"subject":"#folder","bodyValues":{"x":{"value":"#folder"}},"mailboxIds":{"#folder":true}}}});
        arguments("Email/set", &mut args, &ids).unwrap();
        assert_eq!(args["create"]["draft"]["subject"], "#folder");
        assert_eq!(
            args["create"]["draft"]["mailboxIds"],
            json!({"actual":true})
        );
        assert!(args.get("emails").is_none());
        let mut patch = json!({"mailboxIds/#folder":true});
        record(&mut patch, &ids).unwrap();
        assert_eq!(patch, json!({"mailboxIds/actual":true}));
        assert!(
            record(
                &mut json!({"mailboxIds":{"#folder":true,"actual":false}}),
                &ids
            )
            .is_err()
        );
    }
}
