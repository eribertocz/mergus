//! One project per kind of integrity check that reads a table: its Ossie model, its tables, and
//! rows that break the check.

use serde_json::{Value, json};

/// A table of a project.
pub(super) struct Relation {
    /// The `source` of its dataset.
    pub(super) source: &'static str,
    /// Its columns and their types.
    pub(super) columns: &'static [(&'static str, &'static str)],
    /// The rows, as `VALUES` takes them, for which every check passes.
    pub(super) right: &'static str,
    /// The rows that break the check of the project.
    pub(super) wrong: &'static str,
}

/// A project.
pub(super) struct Kind {
    /// The `kind` of the check it is for, and the name of its fixture.
    pub(super) check: &'static str,
    pub(super) fixture: &'static str,
    /// The rows the check returns with the wrong rows of the tables.
    pub(super) violations: i64,
    pub(super) model: Value,
    /// What `integrity-checks` printed for it.
    pub(super) document: &'static str,
    pub(super) relations: Vec<Relation>,
}

fn extension(members: Value) -> Value {
    let mut data = json!({"namespace": "menura", "version": 1});
    let Value::Object(members) = members else {
        panic!("{members}");
    };
    data.as_object_mut().unwrap().extend(members);
    json!([{"vendor_name": "COMMON", "data": data.to_string()}])
}

fn expression(sql: &str) -> Value {
    json!({"dialects": [{"dialect": "ANSI_SQL", "expression": sql}]})
}

/// The dataset `name` over `relation`, with `populations`; its dates are time fields.
fn dataset(name: &str, relation: &Relation, populations: &[Value]) -> Value {
    let fields = relation.columns.iter().map(|(column, storage)| {
        let mut field = json!({"name": column, "expression": expression(column)});
        if *storage == "DATE" {
            field["dimension"] = json!({"is_time": true});
        }
        field
    });
    let mut members = json!({"access": {"mode": "roles", "roles": ["analyst"]}});
    if !populations.is_empty() {
        members["populations"] = populations.into();
    }
    json!({
        "name": name, "source": relation.source, "fields": fields.collect::<Vec<_>>(),
        "custom_extensions": extension(members),
    })
}

/// The model of `datasets`, with the `relationships` and the `metrics` of `more`.
fn model(datasets: &[Value], more: Value) -> Value {
    let context = json!({"security_context": {"roles": ["analyst"], "attributes": []}});
    let mut model = json!({
        "name": "shop", "description": "The tables of the shop.",
        "custom_extensions": extension(context), "datasets": datasets,
    });
    let Value::Object(more) = more else {
        panic!("{more}");
    };
    model.as_object_mut().unwrap().extend(more);
    json!({"version": "0.1.1", "semantic_model": [model]})
}

/// The model where each row of `orders` names one of `customers`.
fn joined(orders: &Relation, customers: &Relation) -> Value {
    let datasets = [
        dataset("orders", orders, &[]),
        dataset("customers", customers, &[]),
    ];
    let names = json!({
        "name": "buyer", "from": "orders", "to": "customers",
        "from_columns": ["customer_id"], "to_columns": ["id"],
    });
    model(&datasets, json!({"relationships": [names]}))
}

const CUSTOMERS: &[(&str, &str)] = &[("id", "BIGINT")];
const ORDERS: &[(&str, &str)] = &[("order_id", "BIGINT"), ("customer_id", "BIGINT")];

/// Gold tables whose names need quotes.
fn key_uniqueness() -> Kind {
    let orders = Relation {
        source: r#"gold."big sales"."the ""orders""""#,
        columns: ORDERS,
        right: "(1, 1), (2, 1)",
        wrong: "(1, 1)",
    };
    let customers = Relation {
        source: "gold.big sales.customers-2026",
        columns: CUSTOMERS,
        right: "(1), (2)",
        wrong: "(1), (1), (2), (2), (2)",
    };
    Kind {
        check: "key_uniqueness",
        fixture: "key_uniqueness",
        violations: 2,
        model: joined(&orders, &customers),
        document: include_str!("key_uniqueness.json"),
        relations: vec![orders, customers],
    }
}

/// Tables another tool writes: one of another database and schema, one of no schema.
fn orphan_keys() -> Kind {
    let orders = Relation {
        source: "erp.public.orders",
        columns: ORDERS,
        right: "(1, 1), (2, NULL)",
        wrong: "(1, 1), (2, 7), (3, 8)",
    };
    let customers = Relation {
        source: "erp.customers",
        columns: CUSTOMERS,
        right: "(1), (2)",
        wrong: "(1), (2)",
    };
    Kind {
        check: "orphan_keys",
        fixture: "orphan_keys",
        violations: 2,
        model: joined(&orders, &customers),
        document: include_str!("orphan_keys.json"),
        relations: vec![orders, customers],
    }
}

const VERSIONS: &[(&str, &str)] = &[
    ("customer_id", "BIGINT"),
    ("valid_from", "DATE"),
    ("valid_to", "DATE"),
];

/// The population of the versions of each customer.
fn validity() -> Value {
    json!({
        "name": "history", "mode": "validity", "entity": ["customer_id"],
        "valid_from": "valid_from", "valid_to": "valid_to", "partial_period": "any_day",
    })
}

fn population_of_versions() -> Kind {
    let versions = Relation {
        source: "gold.sales.versions",
        columns: VERSIONS,
        right: "(1, DATE '2026-01-01', DATE '2026-01-31'), (1, DATE '2026-02-01', NULL)",
        wrong: "(1, DATE '2026-01-01', DATE '2026-02-10'), (1, DATE '2026-02-01', NULL), \
                (2, DATE '2026-02-01', DATE '2026-01-01')",
    };
    Kind {
        check: "population",
        fixture: "population_validity",
        // The two that overlap and the one that ends before it starts.
        violations: 3,
        model: model(&[dataset("versions", &versions, &[validity()])], json!({})),
        document: include_str!("population_validity.json"),
        relations: vec![versions],
    }
}

const ROSTER: &[(&str, &str)] = &[("customer_id", "BIGINT"), ("seen_on", "DATE")];

fn population_of_periods() -> Kind {
    let roster = Relation {
        source: "gold.sales.roster",
        columns: ROSTER,
        right: "(1, DATE '2026-01-05'), (1, DATE '2026-02-05')",
        wrong: "(1, DATE '2026-01-05'), (1, DATE '2026-01-06')",
    };
    let periodic = json!({
        "name": "monthly", "mode": "periodic", "entity": ["customer_id"],
        "period": "seen_on", "grain": "month",
    });
    Kind {
        check: "population",
        fixture: "population_periodic",
        violations: 1,
        model: model(&[dataset("roster", &roster, &[periodic])], json!({})),
        document: include_str!("population_periodic.json"),
        relations: vec![roster],
    }
}

fn semi_additive() -> Kind {
    let balances = Relation {
        source: "gold.sales.balances",
        columns: &[
            ("customer_id", "BIGINT"),
            ("snapshot", "BIGINT"),
            ("balance", "BIGINT"),
        ],
        right: "(1, 1, 5), (1, 2, 6)",
        wrong: "(1, 1, 5), (1, 1, 6)",
    };
    let additivity = json!({"additivity": {
        "type": "semi_additive", "over": "balances.snapshot",
        "entity": ["balances.customer_id"], "aggregation": "max", "nulls": "keep",
    }});
    let metric = json!({
        "name": "balance", "expression": expression("SUM(balances.balance)"),
        "custom_extensions": extension(additivity),
    });
    Kind {
        check: "semi_additive",
        fixture: "semi_additive",
        violations: 1,
        model: model(
            &[dataset("balances", &balances, &[])],
            json!({"metrics": [metric]}),
        ),
        document: include_str!("semi_additive.json"),
        relations: vec![balances],
    }
}

fn temporal_orphans() -> Kind {
    let sales = Relation {
        source: "gold.sales.sales",
        columns: ROSTER,
        right: "(1, DATE '2026-01-05')",
        wrong: "(1, DATE '2026-01-05'), (1, DATE '2025-01-05')",
    };
    let versions = Relation {
        source: "gold.crm.versions",
        columns: VERSIONS,
        right: "(1, DATE '2026-01-01', NULL)",
        wrong: "(1, DATE '2026-01-01', NULL)",
    };
    let relationship = json!({
        "name": "buyer", "from": "sales", "to": "versions",
        "from_columns": ["customer_id"], "to_columns": ["customer_id"],
        "custom_extensions": extension(
            json!({"temporal": {"from_time": "seen_on", "population": "history"}})
        ),
    });
    let datasets = [
        dataset("sales", &sales, &[]),
        dataset("versions", &versions, &[validity()]),
    ];
    Kind {
        check: "temporal_orphans",
        fixture: "temporal_orphans",
        violations: 1,
        model: model(&datasets, json!({"relationships": [relationship]})),
        document: include_str!("temporal_orphans.json"),
        relations: vec![sales, versions],
    }
}

/// A project for each kind of check of Menura 1.7.0 but `summary`, which reads a table that no
/// model writes (MG-REQ-0237).
pub(super) fn kinds() -> Vec<Kind> {
    vec![
        key_uniqueness(),
        orphan_keys(),
        population_of_versions(),
        population_of_periods(),
        semi_additive(),
        temporal_orphans(),
    ]
}
