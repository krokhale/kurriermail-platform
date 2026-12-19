//! RFC8620 result references. This does not interpret creation IDs or mail text.
use serde::Deserialize;
use serde_json::{Value, json};
use std::io;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Reference {
    result_of: String,
    name: String,
    path: String,
}

struct Budget(usize);
impl io::Write for Budget {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.0 {
            return Err(io::Error::other("reference size limit"));
        }
        self.0 -= bytes.len();
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn token(value: &str) -> Option<String> {
    let mut result = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        result.push(if c == '~' {
            match chars.next()? {
                '0' => '~',
                '1' => '/',
                _ => return None,
            }
        } else {
            c
        });
    }
    Some(result)
}

fn pointer(value: &Value, tokens: &[String], budget: &mut Budget) -> Option<Value> {
    let Some((key, rest)) = tokens.split_first() else {
        serde_json::to_writer(budget, value).ok()?;
        return Some(value.clone());
    };
    match value {
        Value::Array(items) if key == "*" => {
            let mut result = Vec::new();
            for item in items {
                match pointer(item, rest, budget)? {
                    Value::Array(values) => result.extend(values),
                    value => result.push(value),
                }
            }
            Some(json!(result))
        }
        Value::Array(items) => {
            if key != "0" && (key.starts_with('0') || key.is_empty())
                || !key.bytes().all(|b| b.is_ascii_digit())
            {
                return None;
            }
            pointer(items.get(key.parse::<usize>().ok()?)?, rest, budget)
        }
        Value::Object(items) => pointer(items.get(key)?, rest, budget),
        _ => None,
    }
}

pub(super) fn arguments(mut args: Value, responses: &[Value]) -> Result<Value, &'static str> {
    let object = args.as_object_mut().ok_or("invalidArguments")?;
    let names = object
        .keys()
        .filter(|s| s.starts_with('#'))
        .cloned()
        .collect::<Vec<_>>();
    if names.iter().any(|key| object.contains_key(&key[1..])) {
        return Err("invalidArguments");
    }
    let mut budget = Budget(65536);
    for key in names {
        let reference: Reference =
            serde_json::from_value(object.remove(&key).ok_or("invalidResultReference")?)
                .map_err(|_| "invalidResultReference")?;
        if reference.path.len() > 2048 {
            return Err("invalidResultReference");
        }
        let tokens = if reference.path.is_empty() {
            Vec::new()
        } else {
            reference
                .path
                .strip_prefix('/')
                .ok_or("invalidResultReference")?
                .split('/')
                .map(token)
                .collect::<Option<Vec<_>>>()
                .ok_or("invalidResultReference")?
        };
        if tokens.len() > 64 {
            return Err("invalidResultReference");
        }
        // Deliberately choose FIRST matching invocation ID, then check its name.
        // An implicit second response with that ID cannot shadow the first.
        let response = responses
            .iter()
            .find(|r| r[2].as_str() == Some(&reference.result_of))
            .ok_or("invalidResultReference")?;
        if response[0].as_str() != Some(&reference.name) {
            return Err("invalidResultReference");
        }
        let value = pointer(&response[1], &tokens, &mut budget).ok_or("invalidResultReference")?;
        object.insert(key[1..].to_owned(), value);
    }
    serde_json::to_writer(Budget(65536), &args).map_err(|_| "invalidResultReference")?;
    Ok(args)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wildcard_flattening_escapes_and_first_invocation_are_exact() {
        let responses = vec![
            json!(["X/get",{"list":[{"ids":["a","b"]},{"ids":["c"]}],"a/b~c":7},"call"]),
            json!(["Other/get", {}, "call"]),
        ];
        let args=arguments(json!({"#ids":{"resultOf":"call","name":"X/get","path":"/list/*/ids"},"#v":{"resultOf":"call","name":"X/get","path":"/a~1b~0c"}}), &responses).unwrap();
        assert_eq!(args, json!({"ids":["a","b","c"],"v":7}));
        assert_eq!(
            arguments(
                json!({"#x":{"resultOf":"call","name":"Other/get","path":""}}),
                &responses
            ),
            Err("invalidResultReference")
        );
    }

    #[test]
    fn missing_tokens_array_indices_and_collisions_fail_before_work() {
        let responses = vec![json!(["X/get",{"list":[1,2]},"call"])];
        for path in [
            "list",
            "/list/01",
            "/list/-",
            "/list/2",
            "/list/*/bad",
            "/~2bad",
        ] {
            assert_eq!(
                arguments(
                    json!({"#x":{"resultOf":"call","name":"X/get","path":path}}),
                    &responses
                ),
                Err("invalidResultReference")
            );
        }
        assert_eq!(
            arguments(json!({"x":1,"#x":{}}), &responses),
            Err("invalidArguments")
        );
        let responses = vec![json!(["X/get",{"body":"x".repeat(65537)},"call"])];
        assert_eq!(
            arguments(
                json!({"#x":{"resultOf":"call","name":"X/get","path":"/body"}}),
                &responses
            ),
            Err("invalidResultReference")
        );
    }
}
