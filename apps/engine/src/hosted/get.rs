//! Shared validation/partition rules for the five existing Get methods.
use super::error::{ApiError, ApiResult};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

pub(super) const EMAIL_ARGUMENTS: &[&str] = &[
    "bodyProperties",
    "fetchTextBodyValues",
    "fetchHTMLBodyValues",
    "fetchAllBodyValues",
    "maxBodyValueBytes",
];

pub(super) fn count_error() -> ApiError {
    ApiError {
        status: 400,
        code: "requestTooLarge",
    }
}

pub(super) fn native(value: &str) -> Option<Uuid> {
    Uuid::parse_str(value)
        .ok()
        .filter(|id| id.to_string() == value)
}

pub(super) fn native_ids(ids: &[String]) -> Vec<Uuid> {
    ids.iter().filter_map(|id| native(id)).collect()
}

fn strings(value: &Value) -> ApiResult<&[Value]> {
    let items = value.as_array().ok_or_else(ApiError::invalid)?;
    if items.iter().any(|v| !v.is_string()) {
        return Err(ApiError::invalid());
    }
    Ok(items)
}

pub(super) fn integer(value: &Value, signed: bool) -> ApiResult<i64> {
    const MAX: i64 = 9_007_199_254_740_991;
    let min = if signed { -MAX } else { 0 };
    if let Some(number) = value.as_i64() {
        return (min..=MAX)
            .contains(&number)
            .then_some(number)
            .ok_or_else(ApiError::invalid);
    }
    // JMAP Int describes a JSON Number's value, not its token spelling.
    let number = value.as_f64().ok_or_else(ApiError::invalid)?;
    if !number.is_finite() || number < min as f64 || number > MAX as f64 || number.fract() != 0.0 {
        return Err(ApiError::invalid());
    }
    Ok(number as i64)
}

pub(super) fn validate(args: &mut Value, extra: &[&str]) -> ApiResult<()> {
    let object = args.as_object().ok_or_else(ApiError::invalid)?;
    if object.keys().any(|key| {
        !["accountId", "ids", "properties"].contains(&key.as_str())
            && !extra.contains(&key.as_str())
    }) {
        return Err(ApiError::invalid());
    }
    let account = args["accountId"]
        .as_str()
        .filter(|s| super::creation_ids::valid_id(s))
        .ok_or_else(ApiError::invalid)?;
    if let Some(ids) = object.get("ids").filter(|v| !v.is_null()) {
        let ids = strings(ids)?;
        // Syntax wins over the object-count limit, including in oversized arrays.
        if ids
            .iter()
            .any(|v| !super::creation_ids::valid_id(v.as_str().expect("strings")))
        {
            return Err(ApiError::invalid());
        }
        if ids.len() > 100 {
            return Err(count_error());
        }
    }
    if let Some(properties) = object.get("properties").filter(|v| !v.is_null())
        && strings(properties)?.len() > 100
    {
        return Err(ApiError::invalid());
    }
    let mut body_limit = None;
    for key in extra {
        let Some(value) = object.get(*key) else {
            continue;
        };
        match *key {
            "bodyProperties" => {
                if strings(value)?.len() > 100 {
                    return Err(ApiError::invalid());
                }
            }
            "maxBodyValueBytes" => {
                body_limit = Some(integer(value, false)?);
            }
            _ => {
                if !value.is_boolean() {
                    return Err(ApiError::invalid());
                }
            }
        }
    }
    if native(account).is_none() {
        return Err(ApiError::not_found());
    }
    // Decode this selected field once, then give GetArgs the canonical integer.
    // Other Get arguments and Parse/query numeric handling remain unchanged.
    if let Some(limit) = body_limit {
        args["maxBodyValueBytes"] = Value::from(limit);
    }
    Ok(())
}

pub(super) fn partition(objects: Vec<Value>, ids: Option<&[String]>) -> (Vec<Value>, Vec<Value>) {
    let Some(ids) = ids else {
        return (objects, Vec::new());
    };
    let mut objects = objects
        .into_iter()
        .map(|object| {
            (
                object["id"].as_str().expect("Get object id").to_owned(),
                object,
            )
        })
        .collect::<BTreeMap<_, _>>();
    let mut emitted = BTreeSet::new();
    let mut list = Vec::new();
    let mut missing = Vec::new();
    for id in ids {
        if !emitted.insert(id) {
            continue;
        }
        if let Some(object) = objects.remove(id) {
            list.push(object);
        } else {
            missing.push(Value::String(id.clone()));
        }
    }
    (list, missing)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn malformed_id_precedes_overflow_and_native_aliases_never_resolve() {
        let account = "abcdefff-1234-4567-89ab-123456789abc".to_owned();
        let mut ids = vec![json!("missing"); 101];
        assert_eq!(
            validate(&mut json!({"accountId":account,"ids":ids}), &[])
                .unwrap_err()
                .code,
            "requestTooLarge"
        );
        ids[100] = json!("bad token");
        assert_eq!(
            validate(&mut json!({"accountId":account,"ids":ids}), &[])
                .unwrap_err()
                .code,
            "invalidRequest"
        );
        assert!(native(&account).is_some());
        assert!(native(&account.to_uppercase()).is_none());
        assert!(native(&account.replace('-', "")).is_none());
        assert_eq!(
            validate(&mut json!({"accountId":"unknown","ids":[]}), &[])
                .unwrap_err()
                .code,
            "notFound"
        );
    }
    #[test]
    fn method_specific_null_defaults_and_body_types_are_distinct() {
        let account = Uuid::new_v4().to_string();
        validate(
            &mut json!({"accountId":account,"ids":null,"properties":null}),
            &[],
        )
        .unwrap();
        for key in EMAIL_ARGUMENTS {
            assert!(
                validate(
                    &mut json!({"accountId":account, (*key):null}),
                    EMAIL_ARGUMENTS
                )
                .is_err()
            );
            assert!(validate(&mut json!({"accountId":account, (*key):false}), &[]).is_err());
        }
        validate(
            &mut json!({"accountId":account,"maxBodyValueBytes":9_007_199_254_740_991u64}),
            EMAIL_ARGUMENTS,
        )
        .unwrap();
        assert!(
            validate(
                &mut json!({"accountId":account,"maxBodyValueBytes":9_007_199_254_740_992u64}),
                EMAIL_ARGUMENTS
            )
            .is_err()
        );
        let ids = vec![json!("missing"); 100];
        validate(
            &mut json!({"accountId":account,"ids":ids,"properties":[]}),
            &[],
        )
        .unwrap();
    }
    #[test]
    fn results_are_a_first_order_disjoint_partition_of_exact_tokens() {
        let ids = ["b", "missing", "a", "b", "missing"].map(str::to_owned);
        let (list, missing) = partition(vec![json!({"id":"a"}), json!({"id":"b"})], Some(&ids));
        assert_eq!(
            list,
            json!([{"id":"b"},{"id":"a"}]).as_array().unwrap().clone()
        );
        assert_eq!(missing, vec![json!("missing")]);
    }

    #[test]
    fn integral_number_forms_normalize_before_the_getargs_deserializer() {
        let account = Uuid::new_v4();
        for (literal, expected) in [
            ("1", 1),
            ("1.0", 1),
            ("1e0", 1),
            ("100e-2", 1),
            ("0.0", 0),
            ("-0.0", 0),
            ("65536e0", 65536),
            ("9007199254740991", 9_007_199_254_740_991),
        ] {
            let number: Value = serde_json::from_str(literal).unwrap();
            let mut args = json!({"accountId":account,"maxBodyValueBytes":number});
            validate(&mut args, EMAIL_ARGUMENTS).unwrap();
            assert_eq!(
                args["maxBodyValueBytes"].as_u64(),
                Some(expected),
                "{literal}"
            );
            let decoded: super::super::mail::GetArgs = serde_json::from_value(args).unwrap();
            assert_eq!(decoded.max_body_value_bytes, Some(expected as usize));
        }
        // Near2^53 decimal precision is already decided by the existing parser.
        // The raw HTTP test checks acceptance and the public preview cap instead
        // of asserting reconstruction of the discarded lexical value here.
        for literal in [
            "1.5",
            "1e-1",
            "-1.0",
            "9007199254740992.0",
            "9007199254740992e0",
            "\"1\"",
            "true",
            "null",
        ] {
            let number: Value = serde_json::from_str(literal).unwrap();
            let mut args = json!({"accountId":account,"maxBodyValueBytes":number});
            assert_eq!(
                validate(&mut args, EMAIL_ARGUMENTS).unwrap_err().code,
                "invalidRequest",
                "{literal}"
            );
        }
    }
}
