//! MG-REQ-1305: selections and `mergus ls`.

use super::{mergus, shop};

/// The models `mergus ls <args>` selects, in the order it prints them.
fn listed(args: &[&str]) -> Vec<String> {
    let mut full = vec!["ls"];
    full.extend_from_slice(args);
    let outcome = mergus(&shop(), &full);
    assert_eq!(outcome.exit, 0, "{args:?}: {outcome:?}");
    outcome
        .stdout
        .lines()
        .map(|line| line.split(':').next().unwrap().to_owned())
        .collect()
}

// size: one table: each selector and what it selects
#[test]
fn mg_req_1305_selectors() {
    let all = [
        "gold.sales.dim_customer",
        "gold.sales.fact_sales",
        "intermediate.stg_customers",
        "intermediate.stg_orders",
    ];
    let cases: [(&[&str], &[&str]); 20] = [
        (&[], &all),
        (&["intermediate.stg_orders"], &["intermediate.stg_orders"]),
        (
            &["intermediate.stg_orders+"],
            &["gold.sales.fact_sales", "intermediate.stg_orders"],
        ),
        (
            &["+gold.sales.fact_sales"],
            &[
                "gold.sales.fact_sales",
                "intermediate.stg_customers",
                "intermediate.stg_orders",
            ],
        ),
        (
            &["+gold.sales.dim_customer+"],
            &["gold.sales.dim_customer", "intermediate.stg_customers"],
        ),
        (
            &["tag:staging"],
            &["intermediate.stg_customers", "intermediate.stg_orders"],
        ),
        (&["tag:finance"], &["gold.sales.fact_sales"]),
        (&["source:erp"], &["intermediate.stg_orders"]),
        // From phase 0.8, `+` after `source:`, `tag:` or `path:` adds what is downstream.
        (
            &["source:erp+"],
            &["gold.sales.fact_sales", "intermediate.stg_orders"],
        ),
        (&["tag:staging+"], &all),
        (
            &["path:code/models/gold/sales+"],
            &["gold.sales.dim_customer", "gold.sales.fact_sales"],
        ),
        (
            &["path:code/models/gold"],
            &["gold.sales.dim_customer", "gold.sales.fact_sales"],
        ),
        (
            &["path:code/models/gold/sales/fact_sales.sql"],
            &["gold.sales.fact_sales"],
        ),
        (&["changed"], &all),
        (
            &["tag:staging,changed"],
            &["intermediate.stg_customers", "intermediate.stg_orders"],
        ),
        (&["gold.sales.fact_sales+ changed"], &all),
        (
            &[
                "intermediate.stg_orders+",
                "--exclude",
                "intermediate.stg_customers changed",
            ],
            &[],
        ),
        (
            &["intermediate.stg_orders", "gold.sales.dim_customer"],
            &["gold.sales.dim_customer", "intermediate.stg_orders"],
        ),
        (
            &["tag:staging,intermediate.stg_orders+"],
            &["intermediate.stg_orders"],
        ),
        (
            &["changed", "--exclude", "tag:staging"],
            &["gold.sales.dim_customer", "gold.sales.fact_sales"],
        ),
    ];
    for (args, expected) in cases {
        assert_eq!(listed(args), expected, "{args:?}");
    }
    assert_eq!(
        listed(&[
            "changed",
            "--exclude",
            "intermediate.stg_orders+ gold.sales.dim_customer"
        ]),
        ["intermediate.stg_customers"]
    );
}

#[test]
fn mg_req_1305_ls_prints_why() {
    let outcome = mergus(&shop(), &["ls", "intermediate.stg_orders+", "tag:finance"]);
    assert_eq!(
        outcome.stdout,
        "gold.sales.fact_sales: downstream of `intermediate.stg_orders`; has tag `finance`\nintermediate.stg_orders: named\n"
    );
    let json = mergus(&shop(), &["ls", "source:crm", "--json"]);
    assert_eq!(json.exit, 0);
    assert!(json.of("run_finished").len() == 1);
    // MG-REQ-1128.4: with `--json` the answer for a person is not written.
    assert_eq!(json.stderr, "");
    let human = mergus(&shop(), &["ls", "source:crm"]);
    assert_eq!(
        human.stdout,
        "intermediate.stg_customers: reads source `crm`\n"
    );
}

#[test]
fn mg_req_1305_invalid_selectors() {
    let invalid = ["tag:", "owner:ana", "++stg_orders", "+", "stg+orders"];
    for word in invalid {
        let outcome = mergus(&shop(), &["ls", word, "--json"]);
        assert_eq!(outcome.exit, 1, "{word}");
        assert_eq!(outcome.of("diagnostic")[0]["code"], "MG-1309", "{word}");
    }
    let unknown = mergus(&shop(), &["ls", "+intermediate.stg_order", "--json"]);
    assert_eq!(unknown.exit, 1);
    let diagnostic = &unknown.of("diagnostic")[0];
    assert_eq!(diagnostic["code"], "MG-1310");
    assert_eq!(diagnostic["hint"], "Use `intermediate.stg_orders`.");
    let source = mergus(&shop(), &["ls", "source:erq", "--json"]);
    assert_eq!(source.of("diagnostic")[0]["hint"], "Use `erp`.");
}
