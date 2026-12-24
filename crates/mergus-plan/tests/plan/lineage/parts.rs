//! The parts of a query that a column lineage does not follow (MG-REQ-1036.2). The tests of
//! `mergus-runtime` read them too.

/// The part each query has that is not followed; one has none that the parse can tell.
pub(super) const PARTS: &[(&str, Option<&str>)] = &[
    ("SELECT c AS doc FROM raw.erp__customers AS c", None),
    (
        "SELECT (SELECT 1) AS doc FROM raw.erp__customers",
        Some("a subquery in the select list"),
    ),
    (
        "SELECT 1 + abs((SELECT 1)) FROM raw.erp__customers",
        Some("a subquery in the select list"),
    ),
    (
        "SELECT list_transform([1], lambda n: n) AS doc FROM raw.erp__customers",
        Some("a lambda function"),
    ),
    (
        "SELECT #1 AS doc FROM raw.erp__customers",
        Some("a position such as `#1`"),
    ),
    (
        "SELECT COLUMNS('id') FROM raw.erp__customers",
        Some("`COLUMNS`"),
    ),
    (
        "SELECT max(COLUMNS(*)) FROM raw.erp__customers",
        Some("`COLUMNS`"),
    ),
    (
        "SELECT * REPLACE (1 AS id) FROM raw.erp__customers",
        Some("a `*` with `REPLACE`"),
    ),
    (
        "SELECT id, upper(email) FROM raw.erp__customers",
        Some("a column without a name, which `AS` gives"),
    ),
    (
        "SELECT a AS doc FROM raw.erp__customers AS c(a, b)",
        Some("a table alias that names its columns, such as `t(a, b)`"),
    ),
    (
        "SELECT * FROM raw.erp__customers, unnest([1]) AS u(n)",
        Some("a table function in `FROM`"),
    ),
    (
        "SELECT c.* FROM raw.erp__customers AS c JOIN (VALUES (1)) AS v ON true",
        Some("a `VALUES` list"),
    ),
    (
        "SELECT id FROM raw.erp__customers UNION ALL SELECT #1 FROM raw.erp__customers",
        Some("a position such as `#1`"),
    ),
    (
        "WITH q AS (SELECT * REPLACE (1 AS id) FROM raw.erp__customers) SELECT * FROM q",
        Some("a `*` with `REPLACE`"),
    ),
    (
        "WITH RECURSIVE q AS (SELECT id FROM raw.erp__customers UNION ALL \
         SELECT id FROM q WHERE false) SELECT id FROM q",
        Some("a recursive common table expression"),
    ),
    // A part that is followed is not named.
    (
        "SELECT c AS doc, id, * FROM (SELECT * FROM raw.erp__customers) AS c \
         WHERE id IN (SELECT 1)",
        None,
    ),
];
