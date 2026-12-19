//! Bounded Mailbox queries over current canonical folders; no object I/O/history.
use super::{
    error::{ApiError, ApiResult},
    get,
    mail::{current, state},
    store::{Actor, Kernel},
};
use serde_json::{Map, Value, json};
use sqlx::Row;
use std::{cmp::Ordering, collections::BTreeMap};
use uuid::Uuid;

const MAX: i64 = 9_007_199_254_740_991;
const SOURCE: i64 = 8_388_608;
const WORK: usize = 67_108_864;
const QUERY: &[&str] = &[
    "accountId",
    "filter",
    "sort",
    "position",
    "anchor",
    "anchorOffset",
    "limit",
    "calculateTotal",
    "sortAsTree",
    "filterAsTree",
];
const CHANGES: &[&str] = &[
    "accountId",
    "filter",
    "sort",
    "sinceQueryState",
    "maxChanges",
    "upToId",
    "calculateTotal",
];
fn error(code: &'static str) -> ApiError {
    ApiError { status: 400, code }
}
struct Work(usize);
impl Work {
    fn charge(&mut self, bytes: usize) -> ApiResult<()> {
        self.0 = self.0.checked_sub(bytes).ok_or_else(|| error("tooLarge"))?;
        Ok(())
    }
    fn copy(&mut self, s: &str) -> ApiResult<String> {
        self.charge(s.len())?;
        Ok(s.to_owned())
    }
    fn fold(&mut self, s: &str) -> ApiResult<String> {
        let mut result = String::new();
        for c in crate::dav_query::unicode_casemap(s) {
            self.charge(c.len_utf8())?;
            result.push(c);
        }
        Ok(result)
    }
}
fn object<'a>(value: &'a Value, allowed: &[&str]) -> ApiResult<&'a Map<String, Value>> {
    let object = value.as_object().ok_or_else(ApiError::invalid)?;
    if object.keys().any(|k| !allowed.contains(&k.as_str())) {
        return Err(ApiError::invalid());
    }
    Ok(object)
}
fn id(value: &Value) -> ApiResult<&str> {
    value
        .as_str()
        .filter(|s| super::creation_ids::valid_id(s))
        .ok_or_else(ApiError::invalid)
}
fn account(args: &Value) -> ApiResult<Uuid> {
    get::native(id(&args["accountId"])?).ok_or_else(ApiError::not_found)
}
fn boolean(args: &Value, key: &str) -> ApiResult<bool> {
    args.get(key)
        .map_or(Ok(false), |v| v.as_bool().ok_or_else(ApiError::invalid))
}
fn number(args: &Value, key: &str, signed: bool, nullable: bool) -> ApiResult<Option<i64>> {
    match args.get(key) {
        None => Ok(None),
        Some(v) if nullable && v.is_null() => Ok(None),
        Some(v) => get::integer(v, signed).map(Some),
    }
}
fn optional_id<'a>(args: &'a Value, key: &str) -> ApiResult<Option<&'a str>> {
    args.get(key).filter(|v| !v.is_null()).map(id).transpose()
}
fn text<'a>(value: &'a Value, max: usize, work: &mut Work) -> ApiResult<&'a str> {
    let s = value
        .as_str()
        .filter(|s| s.len() <= max && !s.contains('\0'))
        .ok_or_else(ApiError::invalid)?;
    work.charge(s.len())?;
    Ok(s)
}
enum Test {
    Parent(Option<Uuid>),
    Never,
    Name(String),
    Role(Option<String>),
    AnyRole(bool),
    Subscribed(bool),
}
enum Filter {
    Condition(Vec<Test>),
    Operator(String, Vec<Filter>),
}
impl Filter {
    fn matches(&self, node: &Node) -> bool {
        match self {
            Self::Condition(tests) => tests.iter().all(|t| match t {
                Test::Parent(parent) => node.parent == *parent,
                Test::Never => false,
                Test::Name(name) => node.name.contains(name),
                Test::Role(role) => node.role == *role,
                Test::AnyRole(has) => node.role.is_some() == *has,
                Test::Subscribed(subscribed) => *subscribed,
            }),
            Self::Operator(op, children) => match op.as_str() {
                "AND" => children.iter().all(|f| f.matches(node)),
                "OR" => children.iter().any(|f| f.matches(node)),
                _ => !children.iter().any(|f| f.matches(node)),
            },
        }
    }
}
fn filter(value: &Value, depth: usize, budget: &mut usize, work: &mut Work) -> ApiResult<Filter> {
    if depth > 8 || *budget == 0 {
        return Err(ApiError::invalid());
    }
    *budget -= 1;
    let o = value.as_object().ok_or_else(ApiError::invalid)?;
    if let Some(op) = o.get("operator") {
        let op = op
            .as_str()
            .filter(|s| matches!(*s, "AND" | "OR" | "NOT"))
            .ok_or_else(ApiError::invalid)?;
        let children = o
            .get("conditions")
            .and_then(Value::as_array)
            .ok_or_else(ApiError::invalid)?;
        if o.len() != 2 {
            return Err(ApiError::invalid());
        }
        work.charge(op.len())?;
        return Ok(Filter::Operator(
            work.copy(op)?,
            children
                .iter()
                .map(|v| filter(v, depth + 1, budget, work))
                .collect::<ApiResult<_>>()?,
        ));
    }
    if o.keys()
        .any(|s| !["parentId", "name", "role", "hasAnyRole", "isSubscribed"].contains(&s.as_str()))
    {
        return Err(error("unsupportedFilter"));
    }
    *budget = budget.checked_sub(o.len()).ok_or_else(ApiError::invalid)?;
    let mut tests = Vec::new();
    for (key, value) in o {
        work.charge(key.len())?;
        tests.push(match key.as_str() {
            "parentId" if value.is_null() => Test::Parent(None),
            "parentId" => {
                let token = id(value)?;
                work.charge(token.len())?;
                get::native(token).map_or(Test::Never, |uuid| Test::Parent(Some(uuid)))
            }
            "name" => {
                let s = text(value, 1024, work)?;
                Test::Name(work.fold(s)?)
            }
            "role" if value.is_null() => Test::Role(None),
            "role" => {
                let s = text(value, 255, work)?;
                Test::Role(Some(work.copy(s)?))
            }
            "hasAnyRole" => Test::AnyRole(value.as_bool().ok_or_else(ApiError::invalid)?),
            "isSubscribed" => Test::Subscribed(value.as_bool().ok_or_else(ApiError::invalid)?),
            _ => unreachable!(),
        });
    }
    Ok(Filter::Condition(tests))
}
struct Sort {
    name: bool,
    ascending: bool,
}
fn sorts(value: Option<&Value>, work: &mut Work) -> ApiResult<Vec<Sort>> {
    let Some(value) = value.filter(|v| !v.is_null()) else {
        return Ok(vec![Sort {
            name: true,
            ascending: true,
        }]);
    };
    let values = value
        .as_array()
        .filter(|v| v.len() <= 4)
        .ok_or_else(ApiError::invalid)?;
    if values.is_empty() {
        return Ok(vec![Sort {
            name: true,
            ascending: true,
        }]);
    }
    values
        .iter()
        .map(|value| {
            object(value, &["property", "isAscending", "collation"])?;
            let property = value["property"].as_str().ok_or_else(ApiError::invalid)?;
            work.charge(property.len())?;
            let ascending = value
                .get("isAscending")
                .map_or(Ok(true), |v| v.as_bool().ok_or_else(ApiError::invalid))?;
            let collation = value
                .get("collation")
                .map(|v| {
                    let s = v.as_str().ok_or_else(ApiError::invalid)?;
                    work.charge(s.len())?;
                    Ok::<_, ApiError>(s)
                })
                .transpose()?;
            match property {
                "name" if collation.is_none_or(|s| s == "i;unicode-casemap") => Ok(Sort {
                    name: true,
                    ascending,
                }),
                "sortOrder" => Ok(Sort {
                    name: false,
                    ascending,
                }),
                _ => Err(error("unsupportedSort")),
            }
        })
        .collect()
}
struct Node {
    id: Uuid,
    parent: Option<Uuid>,
    name: String,
    role: Option<String>,
}
fn compare(a: &Node, b: &Node, sorts: &[Sort]) -> Ordering {
    for sort in sorts {
        let order = if sort.name {
            a.name.cmp(&b.name)
        } else {
            Ordering::Equal
        };
        let order = if sort.ascending {
            order
        } else {
            order.reverse()
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    a.id.cmp(&b.id)
}
fn ordered(
    nodes: &[Node],
    f: &Filter,
    sorts: &[Sort],
    sort_tree: bool,
    filter_tree: bool,
) -> ApiResult<Vec<usize>> {
    let mut passes = nodes.iter().map(|n| f.matches(n)).collect::<Vec<_>>();
    let mut order = Vec::with_capacity(nodes.len());
    if sort_tree || filter_tree {
        let indices = nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.id, i))
            .collect::<BTreeMap<_, _>>();
        let mut children = vec![Vec::new(); nodes.len()];
        let mut roots = Vec::new();
        for (i, n) in nodes.iter().enumerate() {
            if let Some(parent) = n.parent {
                children[*indices.get(&parent).ok_or_else(ApiError::unavailable)?].push(i);
            } else {
                roots.push(i);
            }
        }
        if sort_tree {
            roots.sort_by(|a, b| compare(&nodes[*a], &nodes[*b], sorts));
            for siblings in &mut children {
                siblings.sort_by(|a, b| compare(&nodes[*a], &nodes[*b], sorts));
            }
        }
        let mut stack = roots
            .into_iter()
            .rev()
            .map(|i| (i, true))
            .collect::<Vec<_>>();
        while let Some((i, ancestor_pass)) = stack.pop() {
            if filter_tree {
                passes[i] &= ancestor_pass;
            }
            order.push(i);
            for child in children[i].iter().rev() {
                stack.push((*child, passes[i]));
            }
        }
        // Each node has one parent; a cycle is disconnected from every root.
        if order.len() != nodes.len() {
            return Err(ApiError::unavailable());
        }
    } else {
        order.extend(0..nodes.len());
    }
    if !sort_tree {
        order.sort_by(|a, b| compare(&nodes[*a], &nodes[*b], sorts));
    }
    order.retain(|i| passes[*i]);
    Ok(order)
}
fn window(
    order: &[usize],
    nodes: &[Node],
    anchor: Option<&str>,
    offset: i64,
    position: i64,
) -> ApiResult<usize> {
    let position = if let Some(anchor) = anchor {
        let uuid = get::native(anchor).ok_or_else(|| error("anchorNotFound"))?;
        let i = order
            .iter()
            .position(|i| nodes[*i].id == uuid)
            .ok_or_else(|| error("anchorNotFound"))?;
        i as i128 + offset as i128
    } else if position < 0 {
        order.len() as i128 + position as i128
    } else {
        position as i128
    };
    if position > MAX as i128 {
        return Err(ApiError::invalid());
    }
    Ok(position.max(0) as usize)
}

// Materialization, bounds and conditional payload use ONE statement snapshot.
// Direct legacy SQL cannot enlarge a field between a cap check and transfer.
const CANDIDATES: &str = "WITH candidates AS MATERIALIZED (SELECT id,parent_id,name,role FROM engine_folders WHERE account_id=$1 ORDER BY id LIMIT 10001), bounds AS (SELECT count(*) AS n,coalesce(sum(octet_length(name)::bigint+coalesce(octet_length(role),0)),0)::bigint AS bytes FROM candidates) SELECT b.n,b.bytes,c.id,c.parent_id,CASE WHEN b.n<=10000 AND b.bytes<=8388608 THEN c.name END AS name,CASE WHEN b.n<=10000 AND b.bytes<=8388608 THEN c.role END AS role FROM bounds b LEFT JOIN candidates c ON b.n<=10000 AND b.bytes<=8388608 ORDER BY c.id";

impl Kernel {
    pub async fn mailbox_query(&self, actor: &Actor, args: Value) -> ApiResult<Value> {
        object(&args, QUERY)?;
        let mut work = Work(WORK);
        let f = filter(
            args.get("filter")
                .filter(|v| !v.is_null())
                .unwrap_or(&json!({})),
            1,
            &mut 64,
            &mut work,
        )?;
        let sorts = sorts(args.get("sort"), &mut work)?;
        let position = number(&args, "position", true, false)?.unwrap_or(0);
        let offset = number(&args, "anchorOffset", true, false)?.unwrap_or(0);
        let limit = number(&args, "limit", false, true)?;
        let anchor = optional_id(&args, "anchor")?;
        let total = boolean(&args, "calculateTotal")?;
        let sort_tree = boolean(&args, "sortAsTree")?;
        let filter_tree = boolean(&args, "filterAsTree")?;
        let account = account(&args)?;
        let mut tx = self.pool.begin().await?;
        self.lock_account(&mut tx, actor, account, false).await?;
        let at = current(&mut tx, account, "Mailbox").await?;
        let rows = sqlx::query(CANDIDATES)
            .bind(account)
            .fetch_all(&mut *tx)
            .await?;
        let count: i64 = rows[0].get("n");
        if count > 10000 {
            return Err(error("tooManyObjects"));
        }
        let bytes: i64 = rows[0].get("bytes");
        if bytes > SOURCE {
            return Err(error("tooLarge"));
        }
        work.charge(bytes as usize)?;
        let mut nodes = Vec::with_capacity(count as usize);
        for row in &rows {
            let Some(id) = row.get::<Option<Uuid>, _>("id") else {
                continue;
            };
            let name = work.fold(row.get::<&str, _>("name"))?;
            let role = row
                .get::<Option<&str>, _>("role")
                .map(|s| work.copy(s))
                .transpose()?;
            nodes.push(Node {
                id,
                parent: row.get("parent_id"),
                name,
                role,
            });
        }
        let order = ordered(&nodes, &f, &sorts, sort_tree, filter_tree)?;
        let position = window(&order, &nodes, anchor, offset, position)?;
        let actual_limit = limit.unwrap_or(1000).min(1000) as usize;
        let ids = order
            .iter()
            .skip(position)
            .take(actual_limit)
            .map(|i| nodes[*i].id)
            .collect::<Vec<_>>();
        tx.commit().await?;
        let mut result = json!({"accountId":account,"queryState":state(account,"query-v3-Mailbox",at),"canCalculateChanges":false,"position":position,"ids":ids});
        if total {
            result["total"] = json!(order.len());
        }
        if limit.is_none_or(|n| n > 1000) {
            result["limit"] = json!(actual_limit);
        }
        Ok(result)
    }
    pub async fn mailbox_query_changes(&self, actor: &Actor, args: Value) -> ApiResult<Value> {
        object(&args, CHANGES)?;
        let mut work = Work(WORK);
        filter(
            args.get("filter")
                .filter(|v| !v.is_null())
                .unwrap_or(&json!({})),
            1,
            &mut 64,
            &mut work,
        )?;
        sorts(args.get("sort"), &mut work)?;
        args["sinceQueryState"]
            .as_str()
            .filter(|s| s.len() <= 2048)
            .ok_or_else(ApiError::invalid)?;
        number(&args, "maxChanges", false, true)?;
        optional_id(&args, "upToId")?;
        boolean(&args, "calculateTotal")?;
        let account = account(&args)?;
        let mut tx = self.pool.begin().await?;
        self.lock_account(&mut tx, actor, account, false).await?;
        tx.commit().await?;
        Err(error("cannotCalculateChanges"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use unicode_normalization::UnicodeNormalization;

    fn node(id: u128, parent: Option<u128>, name: &str, role: Option<&str>) -> Node {
        Node {
            id: Uuid::from_u128(id),
            parent: parent.map(Uuid::from_u128),
            name: Work(WORK).fold(name).unwrap(),
            role: role.map(str::to_owned),
        }
    }
    fn parse(v: Value) -> ApiResult<Filter> {
        filter(&v, 1, &mut 64, &mut Work(WORK))
    }
    fn sorted(
        nodes: &[Node],
        f: Value,
        st: bool,
        ft: bool,
        ascending: bool,
    ) -> ApiResult<Vec<u128>> {
        Ok(ordered(
            nodes,
            &parse(f)?,
            &[Sort {
                name: true,
                ascending,
            }],
            st,
            ft,
        )?
        .into_iter()
        .map(|i| nodes[i].id.as_u128())
        .collect())
    }
    #[test]
    fn unicode_stream_preserves_old_primitive_and_stops_before_over_budget_append() {
        for s in [
            "\0",
            "Álïce",
            "A\u{301}\u{308}",
            "İıßﬃ",
            "\u{fdfa}",
            "中文",
            "a%_' OR 1=1",
            "\u{301}".repeat(4096).as_str(),
        ] {
            // The former owning implementation, including its intermediate String.
            let old = s
                .chars()
                .flat_map(|c| {
                    let mapped = unicode_case_mapping::to_titlecase(c);
                    if mapped[0] == 0 {
                        vec![c]
                    } else {
                        mapped
                            .into_iter()
                            .filter_map(char::from_u32)
                            .filter(|c| *c != '\0')
                            .collect()
                    }
                })
                .collect::<String>()
                .nfkd()
                .collect::<String>();
            let actual = Work(WORK).fold(s).unwrap();
            assert_eq!(actual, old);
            assert_eq!(crate::dav_query::fold(s, "i;unicode-casemap"), old);
            if !old.is_empty() {
                let mut work = Work(old.len() - 1);
                assert_eq!(work.fold(s).unwrap_err().code, "tooLarge");
                assert!(work.0 < old.len());
            }
        }
        assert_eq!(Work(0).fold("").unwrap(), "");
        assert_eq!(Work(2).fold("ﬃ").unwrap_err().code, "tooLarge");
    }
    #[test]
    fn conditions_nullable_presence_operators_unicode_and_literal_terms() {
        let nodes = [
            node(1, None, "Café_%", Some("inbox")),
            node(2, Some(1), "CAFÉ", None),
        ];
        for (f, expected) in [
            (json!({}), vec![2, 1]),
            (json!({"parentId":null}), vec![1]),
            (json!({"role":null}), vec![2]),
            (json!({"isSubscribed":false}), vec![]),
            (json!({"name":"CAFÉ"}), vec![2, 1]),
            (json!({"name":"_%"}), vec![1]),
            (json!({"hasAnyRole":false}), vec![2]),
            (json!({"parentId":"unknown_token"}), vec![]),
            (json!({"parentId":Uuid::from_u128(1)}), vec![2]),
            (json!({"role":"INBOX"}), vec![]),
            (
                json!({"operator":"NOT","conditions":[{"role":null}]}),
                vec![1],
            ),
            (json!({"operator":"AND","conditions":[]}), vec![2, 1]),
            (json!({"operator":"OR","conditions":[]}), vec![]),
            (json!({"operator":"NOT","conditions":[]}), vec![2, 1]),
        ] {
            assert_eq!(
                sorted(&nodes, f.clone(), false, false, true).unwrap(),
                expected,
                "{f}"
            );
        }
        for f in [
            json!({"name":null}),
            json!({"parentId":"#x"}),
            json!({"hasAnyRole":null}),
            json!({"operator":"and","conditions":[]}),
            json!({"operator":"AND","conditions":[],"extra":false}),
        ] {
            assert_eq!(parse(f).err().unwrap().code, "invalidRequest");
        }
        assert_eq!(
            parse(json!({"unknown":false})).err().unwrap().code,
            "unsupportedFilter"
        );
        assert!(parse(json!({"operator":"AND","conditions":vec![json!({});63]})).is_ok());
        assert!(parse(json!({"operator":"AND","conditions":vec![json!({});64]})).is_err());
        let mut f = json!({});
        for _ in 0..7 {
            f = json!({"operator":"NOT","conditions":[f]});
        }
        assert!(parse(f.clone()).is_ok());
        assert!(parse(json!({"operator":"NOT","conditions":[f]})).is_err());
    }
    #[test]
    fn tree_orders_full_branches_before_filter_and_validates_only_when_selected() {
        let nodes = [
            node(1, None, "B", None),
            node(2, None, "A", None),
            node(3, Some(1), "A", None),
            node(4, Some(2), "Z", None),
            node(5, Some(3), "C", None),
        ];
        assert_eq!(
            sorted(&nodes, json!({}), true, false, true).unwrap(),
            vec![2, 4, 1, 3, 5]
        );
        assert_eq!(
            sorted(&nodes, json!({}), true, false, false).unwrap(),
            vec![1, 3, 5, 2, 4]
        );
        assert_eq!(
            sorted(
                &nodes,
                json!({"operator":"NOT","conditions":[{"parentId":null}]}),
                true,
                false,
                true
            )
            .unwrap(),
            vec![4, 3, 5]
        );
        assert_eq!(
            sorted(&nodes, json!({"name":"A"}), false, true, true).unwrap(),
            vec![2]
        );
        let mut deep = Vec::new();
        for i in 1..=10000 {
            deep.push(node(i, (i > 1).then_some(i - 1), "deep", None));
        }
        assert_eq!(
            sorted(&deep, json!({}), true, true, true).unwrap().len(),
            10000
        );
        deep[0].parent = Some(Uuid::from_u128(10000));
        assert_eq!(
            sorted(&deep, json!({}), true, false, true)
                .unwrap_err()
                .code,
            "unavailable"
        );
        assert_eq!(
            sorted(&deep, json!({}), false, false, true).unwrap().len(),
            10000
        );
        deep[0].parent = Some(Uuid::from_u128(10001));
        assert_eq!(
            sorted(&deep, json!({}), false, true, true)
                .unwrap_err()
                .code,
            "unavailable"
        );
    }
    #[test]
    fn sort_shapes_constants_uuid_ties_and_collations() {
        let mut work = Work(WORK);
        for bad in [
            json!([{"property":"name","keyword":null}]),
            json!([{"property":"name","isAscending":null}]),
            json!([{"property":"sortOrder","collation":false}]),
        ] {
            assert_eq!(
                sorts(Some(&bad), &mut work).err().unwrap().code,
                "invalidRequest"
            );
        }
        assert_eq!(
            sorts(
                Some(&json!([{"property":"name","collation":"i;octet"}])),
                &mut work
            )
            .err()
            .unwrap()
            .code,
            "unsupportedSort"
        );
        let sorts = sorts(
            Some(&json!([{"property":"sortOrder","isAscending":false,"collation":"ignored"}])),
            &mut work,
        )
        .unwrap();
        let nodes = [node(2, None, "A", None), node(1, None, "Z", None)];
        assert_eq!(
            ordered(&nodes, &parse(json!({})).unwrap(), &sorts, false, false).unwrap(),
            vec![1, 0]
        );
    }
    #[test]
    fn represented_signed_numbers_null_defaults_and_checked_anchor_windows() {
        for spelling in ["1", "1.0", "1e0", "-0.0", "-1e0"] {
            let v: Value = serde_json::from_str(spelling).unwrap();
            assert!(
                number(&json!({"position":v}), "position", true, false)
                    .unwrap()
                    .is_some()
            );
        }
        for v in [
            json!(null),
            json!(false),
            json!("1"),
            json!(1.5),
            json!(9007199254740992u64),
        ] {
            assert!(number(&json!({"position":v}), "position", true, false).is_err());
        }
        assert_eq!(
            number(&json!({"limit":null}), "limit", false, true).unwrap(),
            None
        );
        let nodes = [node(1, None, "A", None), node(2, None, "B", None)];
        let order = [0, 1];
        let anchor = nodes[1].id.to_string();
        assert_eq!(window(&order, &nodes, Some(&anchor), -10, 1).unwrap(), 0);
        assert_eq!(window(&order, &nodes, None, MAX, -1).unwrap(), 1);
        assert_eq!(window(&order, &nodes, None, 0, MAX).unwrap(), MAX as usize);
        assert_eq!(
            window(&order, &nodes, Some(&anchor), MAX, 0)
                .unwrap_err()
                .code,
            "invalidRequest"
        );
        assert_eq!(
            window(&order, &nodes, Some("unknown_token"), 0, 0)
                .unwrap_err()
                .code,
            "anchorNotFound"
        );
    }

    #[tokio::test]
    #[ignore = "requires disposable engine_mailbox_query_test_* loopback PostgreSQL"]
    async fn pg_snapshot_transfer_growth_capacity_and_budget_guards()
    -> Result<(), Box<dyn std::error::Error>> {
        use crate::blob::FileBlobs;
        use std::{env, fs, sync::Arc, time::Duration};
        let url = fs::read_to_string(env::var("KURRIER_ENGINE_TEST_DATABASE_URL_FILE")?)?;
        let parsed = url::Url::parse(url.trim())?;
        assert!(
            matches!(parsed.host_str(), Some("localhost" | "127.0.0.1"))
                && parsed.path().starts_with("/engine_mailbox_query_test_")
        );
        let temp = tempfile::tempdir()?;
        let application = format!("mailbox-query-{}", Uuid::new_v4());
        let kernel = Kernel::connect(
            url.trim(),
            application.clone(),
            Arc::new(FileBlobs::new(temp.path().join("blobs"))?),
            format!("mailbox-query-{}", Uuid::new_v4()),
        )
        .await?;
        let pool = &kernel.pool;
        let tenant = Uuid::new_v4();
        let account = Uuid::new_v4();
        let principal = Uuid::new_v4();
        let folder = Uuid::new_v4();
        sqlx::query("INSERT INTO engine_tenants(id,application,external_key,display_name,active) VALUES($1,$2,'t','Synthetic',true)").bind(tenant).bind(&application).execute(pool).await?;
        sqlx::query("INSERT INTO engine_accounts(id,tenant_id,external_key,display_name,active) VALUES($1,$2,'a','Synthetic',true)").bind(account).bind(tenant).execute(pool).await?;
        sqlx::query("INSERT INTO engine_principals(id,application,external_key,auth_issuer,auth_subject,active) VALUES($1,$2,'p','urn:test','p',true)").bind(principal).bind(&application).execute(pool).await?;
        sqlx::query("INSERT INTO engine_members(tenant_id,principal_id,application,active) VALUES($1,$2,$3,true)").bind(tenant).bind(principal).bind(&application).execute(pool).await?;
        sqlx::query("INSERT INTO engine_grants(tenant_id,account_id,principal_id,can_read,can_modify) VALUES($1,$2,$3,true,false)").bind(tenant).bind(account).bind(principal).execute(pool).await?;
        sqlx::query(
            "INSERT INTO engine_folders(id,account_id,name,uid_validity) VALUES($1,$2,'small',1)",
        )
        .bind(folder)
        .bind(account)
        .execute(pool)
        .await?;
        let actor = Actor {
            tenant,
            principal,
            subject: "p".into(),
        };
        assert_eq!(
            kernel
                .mail_query(&actor, "Unsupported", json!({}))
                .await
                .unwrap_err()
                .code,
            "invalidRequest"
        );
        assert_eq!(
            kernel
                .mail_query(&actor, "Mailbox", json!({"accountId":account,"limit":0}))
                .await?,
            kernel
                .mailbox_query(&actor, json!({"accountId":account,"limit":0}))
                .await?
        );
        let before = kernel
            .mail_get(
                &actor,
                "Mailbox",
                json!({"accountId":account,"ids":[folder]}),
            )
            .await?;
        assert_eq!(
            kernel
                .mailbox_query(&actor, json!({"accountId":account}))
                .await?["ids"],
            json!([folder])
        );
        sqlx::query("INSERT INTO engine_folders(id,account_id,name,uid_validity) SELECT gen_random_uuid(),$1,'node-'||n,1 FROM generate_series(1,9999) n").bind(account).execute(pool).await?;
        let baseline_bytes: i64 = sqlx::query_scalar(
            "SELECT sum(octet_length(name))::bigint FROM engine_folders WHERE account_id=$1",
        )
        .bind(account)
        .fetch_one(pool)
        .await?;

        // Gate one statement after its snapshot starts, then enlarge via direct
        // SQL (which deliberately bypasses the owning tenant mutation lock).
        let key = 724_930_111i64;
        let mut held = pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(key)
            .execute(&mut *held)
            .await?;
        let mut reader = pool.acquire().await?;
        let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
            .fetch_one(&mut *reader)
            .await?;
        let gated = CANDIDATES.replace(
            "FROM bounds b LEFT",
            "FROM bounds b CROSS JOIN (SELECT pg_advisory_xact_lock($2)) AS gate LEFT",
        );
        let task = tokio::spawn(async move {
            // Test-only barrier inserted into fixed owning SQL; no input interpolation.
            sqlx::query(sqlx::AssertSqlSafe(gated))
                .bind(account)
                .bind(key)
                .fetch_all(&mut *reader)
                .await
        });
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        loop {
            let waiting:bool=sqlx::query_scalar("SELECT coalesce((SELECT wait_event_type='Lock' FROM pg_stat_activity WHERE pid=$1),false)").bind(pid).fetch_one(pool).await?;
            if waiting {
                break;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "owned snapshot barrier timed out"
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        // Many individually index-safe names exceed the aggregate source cap
        // without relaxing any real schema/index constraint in this fixture.
        sqlx::query("UPDATE engine_folders SET name=repeat('x',900)||id::text WHERE account_id=$1")
            .bind(account)
            .execute(pool)
            .await?;
        held.commit().await?;
        let old = task.await??;
        assert_eq!(old.len(), 10000);
        assert_eq!(old[0].get::<i64, _>("bytes"), baseline_bytes);
        assert_eq!(
            old.iter()
                .find(|r| r.get::<Option<Uuid>, _>("id") == Some(folder))
                .unwrap()
                .get::<&str, _>("name"),
            "small"
        );
        let guarded = sqlx::query(CANDIDATES)
            .bind(account)
            .fetch_all(pool)
            .await?;
        assert!(guarded[0].get::<i64, _>("bytes") > SOURCE);
        assert!(guarded[0].get::<Option<&str>, _>("name").is_none());
        assert_eq!(
            kernel
                .mailbox_query(&actor, json!({"accountId":account}))
                .await
                .unwrap_err()
                .code,
            "tooLarge"
        );

        // Compact raw names can expand well past work capacity. The shared
        // iterator collector stops charging/appending at the actual byte bound.
        sqlx::query(
            "UPDATE engine_folders SET name=repeat(chr(65018),230)||id::text WHERE account_id=$1",
        )
        .bind(account)
        .execute(pool)
        .await?;
        assert_eq!(
            kernel
                .mailbox_query(&actor, json!({"accountId":account}))
                .await
                .unwrap_err()
                .code,
            "tooLarge"
        );
        sqlx::query("UPDATE engine_folders SET name='node-'||id::text WHERE account_id=$1")
            .bind(account)
            .execute(pool)
            .await?;
        sqlx::query("UPDATE engine_folders SET name='small' WHERE id=$1")
            .bind(folder)
            .execute(pool)
            .await?;
        let after = kernel
            .mail_get(
                &actor,
                "Mailbox",
                json!({"accountId":account,"ids":[folder]}),
            )
            .await?;
        assert_eq!(before, after);
        let page = kernel
            .mailbox_query(&actor, json!({"accountId":account,"calculateTotal":true}))
            .await?;
        assert_eq!(page["total"], 10000);
        assert_eq!(page["ids"].as_array().unwrap().len(), 1000);
        sqlx::query(
            "INSERT INTO engine_folders(id,account_id,name,uid_validity) VALUES($1,$2,'over',1)",
        )
        .bind(Uuid::new_v4())
        .bind(account)
        .execute(pool)
        .await?;
        assert_eq!(
            kernel
                .mailbox_query(
                    &actor,
                    json!({"accountId":account,"filter":{"isSubscribed":false}})
                )
                .await
                .unwrap_err()
                .code,
            "tooManyObjects"
        );
        sqlx::query(
            "UPDATE engine_grants SET can_read=false WHERE account_id=$1 AND principal_id=$2",
        )
        .bind(account)
        .bind(principal)
        .execute(pool)
        .await?;
        assert_eq!(
            kernel
                .mailbox_query(&actor, json!({"accountId":account}))
                .await
                .unwrap_err()
                .code,
            "notFound"
        );
        assert_eq!(
            kernel
                .mailbox_query_changes(
                    &actor,
                    json!({"accountId":account,"sinceQueryState":"unknown"})
                )
                .await
                .unwrap_err()
                .code,
            "notFound"
        );
        pool.close().await;
        Ok(())
    }
}
