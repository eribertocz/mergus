//! Queries of the tables `raw.erp__runs`, whose columns `run_id` and `detail` are labelled,
//! `raw.erp__sites` and `erp__runs`, each with the labelled columns it gives. The tests of
//! `mergus-publish` run them on DuckDB.

/// References the parse does not follow to a column.
pub(super) const OPAQUE: &[&str] = &[
    "SELECT #2 AS contact FROM raw.erp__runs",
    "SELECT lower(#2) AS contact FROM raw.erp__runs",
    "SELECT r AS doc FROM raw.erp__runs r",
    "SELECT r AS doc, 1 AS n FROM raw.erp__runs r",
    "SELECT to_json(r)::VARCHAR AS doc FROM raw.erp__runs r",
    "SELECT r::VARCHAR AS doc FROM raw.erp__runs r",
    "SELECT erp__runs::VARCHAR AS doc FROM raw.erp__runs",
    "SELECT raw.erp__runs AS doc FROM raw.erp__runs",
    "SELECT raw.erp__runs AS doc FROM raw.erp__runs, raw.erp__sites raw",
    "SELECT (r).run_id AS contact FROM raw.erp__runs r",
    "SELECT r['run_id'] AS contact FROM raw.erp__runs r",
    "SELECT r.to_json()::VARCHAR AS doc FROM raw.erp__runs r",
    "SELECT max(r) AS doc FROM raw.erp__runs r",
    "SELECT 1 AS r, r AS doc FROM raw.erp__runs r",
    "SELECT q AS doc FROM (SELECT run_id, 1 AS n FROM raw.erp__runs) q",
    "SELECT unnamed_subquery AS doc FROM (SELECT * FROM raw.erp__runs)",
    "SELECT unnamed_subquery2 AS doc FROM (SELECT 1 AS n), (SELECT * FROM raw.erp__runs)",
    "SELECT x.doc FROM raw.erp__runs r, (SELECT r AS doc FROM raw.erp__sites) x",
    "SELECT x.doc FROM (SELECT 1 AS r) q, (SELECT r AS doc FROM raw.erp__runs r) x",
    "SELECT (SELECT max(run_id) FROM raw.erp__runs) AS contact",
    "SELECT list_transform([1], lambda n: run_id) AS contact FROM raw.erp__runs",
    "SELECT COLUMNS('run_id') FROM raw.erp__runs",
    "SELECT COLUMNS(*) FROM raw.erp__runs",
    "SELECT * REPLACE (1 AS id) FROM raw.erp__runs",
    "SELECT max(b) AS contact FROM raw.erp__runs AS r(a, b)",
    "SELECT contact FROM raw.erp__runs, unnest([run_id]) AS u(contact)",
    // Which column `run_id` leaves out is not known: the second is `run_id_1`.
    "SELECT * EXCLUDE (run_id) FROM (SELECT * FROM raw.erp__sites, raw.erp__runs)",
    "SELECT * RENAME (run_id AS zz) FROM (SELECT * FROM raw.erp__sites, raw.erp__runs)",
    // Two tables with one name: the schema says which one loses its column.
    "SELECT * EXCLUDE (main.erp__runs.run_id) FROM raw.erp__runs, erp__runs",
    "SELECT * RENAME (main.erp__runs.run_id AS zz) FROM raw.erp__runs, erp__runs",
    "SELECT * EXCLUDE (memory.raw.erp__runs.run_id) FROM raw.erp__runs, erp__runs",
    "SELECT detail.* FROM raw.erp__runs",
    // A join that merges columns.
    "SELECT * EXCLUDE (erp__runs.run_id) FROM raw.erp__runs FULL JOIN erp__runs USING (run_id)",
    "SELECT * EXCLUDE (s.run_id, r.run_id) FROM raw.erp__sites s FULL JOIN raw.erp__runs r USING (run_id)",
    "SELECT * RENAME (r.run_id AS zz) FROM raw.erp__sites s FULL JOIN raw.erp__runs r USING (run_id)",
    "SELECT * FROM (SELECT run_id FROM raw.erp__sites) NATURAL FULL JOIN (SELECT run_id FROM raw.erp__runs)",
    // DuckDB and Mergus number a repeated name that is taken differently.
    "SELECT x_1 AS k FROM (SELECT 1 AS x, run_id AS x, 2 AS x_1 FROM raw.erp__runs)",
    "WITH RECURSIVE q AS (SELECT run_id AS c FROM raw.erp__runs UNION ALL \
     SELECT c FROM q WHERE false) SELECT c FROM q",
];

/// References the parse follows, with the labelled output columns.
pub(super) const FOLLOWED: &[(&str, &[&str])] = &[
    (
        "SELECT run_id AS contact, id FROM raw.erp__runs",
        &["contact"],
    ),
    ("SELECT RUN_ID, site FROM raw.ERP__RUNS", &["run_id"]),
    (
        "SELECT raw.erp__runs.run_id, id FROM raw.erp__runs",
        &["run_id"],
    ),
    (
        "SELECT erp__runs.run_id, erp__runs.id FROM raw.erp__runs",
        &["run_id"],
    ),
    (
        "SELECT id FROM raw.erp__runs WHERE run_id > '' ORDER BY #1",
        &[],
    ),
    // A function called on a column.
    (
        "SELECT run_id.lower() AS a, id.abs() AS b FROM raw.erp__runs",
        &["a"],
    ),
    (
        "SELECT r.run_id.lower().trim() AS a, r.id.abs() AS b FROM raw.erp__runs r",
        &["a"],
    ),
    (
        "SELECT run_id.max() FILTER (id > 0) AS a, id.max() AS b FROM raw.erp__runs",
        &["a"],
    ),
    // The column of one relation, whatever the others have or are named.
    (
        "SELECT s.run_id AS a, r.run_id AS b FROM raw.erp__sites s, raw.erp__runs r",
        &["b"],
    ),
    (
        "SELECT r.detail AS a, r.id AS b FROM raw.erp__runs r, raw.erp__sites detail",
        &["a"],
    ),
    // An output column that reads an earlier one.
    (
        "SELECT c AS a, a AS b, n FROM (SELECT run_id AS c, 1 AS n FROM raw.erp__runs)",
        &["a", "b"],
    ),
    // Each kind of expression, with a labelled column and without one.
    (
        "SELECT run_id BETWEEN 'a' AND 'b' AS a, id BETWEEN 1 AND 2 AS b FROM raw.erp__runs",
        &["a"],
    ),
    (
        "SELECT CASE WHEN id = 1 THEN run_id END AS a, CASE id WHEN 1 THEN 2 END AS b FROM raw.erp__runs",
        &["a"],
    ),
    (
        "SELECT CAST(run_id AS VARCHAR) AS a, id::DECIMAL(9, 1) AS b FROM raw.erp__runs",
        &["a"],
    ),
    (
        "SELECT run_id COLLATE nocase AS a, site COLLATE nocase AS b FROM raw.erp__runs",
        &["a"],
    ),
    (
        "SELECT run_id = 'a' AS a, id = 1 AS b FROM raw.erp__runs",
        &["a"],
    ),
    (
        "SELECT id = 1 AND run_id = 'a' AS a, id = 1 OR id = 2 AS b FROM raw.erp__runs",
        &["a"],
    ),
    (
        "SELECT coalesce(run_id, 'a') AS a, id IN (1, 2) AS b FROM raw.erp__runs",
        &["a"],
    ),
    (
        "SELECT run_id[1:9] AS a, [id][1] AS b FROM raw.erp__runs",
        &["a"],
    ),
    (
        "SELECT list(run_id ORDER BY id) AS a, count(*) AS b FROM raw.erp__runs",
        &["a"],
    ),
    (
        "SELECT max(run_id) OVER (PARTITION BY id) AS a, row_number() OVER w AS b \
      FROM raw.erp__runs WINDOW w AS (ORDER BY id)",
        &["a"],
    ),
    // A name that is an alias of `FROM` and a column.
    (
        "SELECT r AS a FROM (SELECT 1 AS r, run_id FROM raw.erp__runs) r",
        &[],
    ),
    (
        "SELECT r AS a FROM (SELECT run_id AS r, 1 AS n FROM raw.erp__runs) r",
        &["a"],
    ),
    // A field of a column with the name of its table.
    (
        "SELECT detail.host AS a FROM raw.erp__runs AS detail",
        &["a"],
    ),
    // A subquery that reads the relations before it.
    (
        "SELECT x.a, x.b FROM raw.erp__runs r, (SELECT site AS a, contact AS b FROM raw.erp__sites) x",
        &[],
    ),
    (
        "SELECT x.a, x.b FROM raw.erp__runs r, (SELECT r.run_id AS a, contact AS b FROM raw.erp__sites) x",
        &["a"],
    ),
    (
        "SELECT x.a FROM raw.erp__runs, (SELECT run_id AS a FROM (SELECT 1 AS n)) x",
        &["a"],
    ),
    (
        "SELECT x.a FROM raw.erp__runs JOIN (SELECT detail AS a FROM raw.erp__sites) x ON true",
        &["a"],
    ),
    (
        "SELECT x.a FROM raw.erp__runs, (WITH q AS (SELECT detail AS a) SELECT a FROM q) x",
        &["a"],
    ),
    (
        "SELECT x.a FROM raw.erp__runs, (SELECT 1 AS a UNION ALL SELECT id FROM raw.erp__sites) x",
        &[],
    ),
    // `*`, whole, without columns and with others under a new name.
    ("SELECT * FROM raw.erp__runs", &["detail", "run_id"]),
    ("SELECT * EXCLUDE (run_id) FROM raw.erp__runs", &["detail"]),
    (
        "SELECT * EXCLUDE (r.run_id, r.id) FROM raw.erp__runs r JOIN raw.erp__sites s USING (id)",
        &["detail"],
    ),
    (
        "SELECT * EXCLUDE (s.run_id, s.id) FROM raw.erp__runs r, raw.erp__sites s",
        &["detail", "run_id"],
    ),
    (
        "SELECT * RENAME (run_id AS zz) FROM raw.erp__runs",
        &["detail", "zz"],
    ),
    (
        "SELECT * RENAME (r.run_id AS zz, r.id AS n) FROM raw.erp__runs r, raw.erp__sites s",
        &["detail", "zz"],
    ),
    (
        "SELECT * RENAME (s.run_id AS zz, s.id AS n) FROM raw.erp__runs r, raw.erp__sites s",
        &["detail", "run_id"],
    ),
    (
        "SELECT * EXCLUDE (detail) RENAME (run_id AS id, id AS run_id) FROM raw.erp__runs",
        &["id"],
    ),
    (
        "SELECT * RENAME (run_id AS a, r.run_id AS b) FROM raw.erp__runs r",
        &["b", "detail"],
    ),
    (
        "SELECT * RENAME (a AS b, n AS a) FROM (SELECT run_id AS a, 1 AS n FROM raw.erp__runs)",
        &["b"],
    ),
    (
        "SELECT s.* RENAME (run_id AS zz) FROM raw.erp__sites s, raw.erp__runs",
        &[],
    ),
    (
        "SELECT * RENAME (run_id AS zz) FROM (SELECT run_id FROM raw.erp__sites), (SELECT run_id FROM raw.erp__runs)",
        &["zz_1"],
    ),
    (
        "WITH c AS (SELECT * RENAME (run_id AS zz) FROM raw.erp__runs) SELECT zz AS a, id AS b FROM c",
        &["a"],
    ),
    (
        "SELECT * EXCLUDE (raw.erp__runs.run_id, raw.erp__runs.detail) FROM raw.erp__runs, erp__runs",
        &[],
    ),
    // A join that merges a column holds the values of both sides in it.
    (
        "SELECT * FROM (SELECT run_id, 1 AS a FROM raw.erp__sites) FULL JOIN \
         (SELECT run_id, 2 AS b FROM raw.erp__runs) USING (RUN_ID)",
        &["run_id"],
    ),
    (
        "SELECT * FROM (SELECT run_id FROM raw.erp__sites) FULL JOIN \
         (SELECT run_id FROM raw.erp__runs) USING (run_id), (SELECT 1 AS run_id)",
        &["run_id"],
    ),
    (
        "SELECT * FROM (SELECT 1 AS run_id), (SELECT run_id FROM raw.erp__sites) q FULL JOIN \
         (SELECT run_id FROM raw.erp__runs) USING (run_id)",
        &["run_id_1"],
    ),
    (
        "SELECT * FROM (SELECT id, 1 AS n FROM raw.erp__runs) FULL JOIN (SELECT id, contact, detail \
         FROM raw.erp__runs FULL JOIN raw.erp__sites USING (id)) USING (id)",
        &["detail"],
    ),
    (
        "SELECT * EXCLUDE (run_id) FROM raw.erp__sites FULL JOIN raw.erp__runs USING (run_id)",
        &["detail"],
    ),
    (
        "SELECT * RENAME (run_id AS zz) FROM raw.erp__sites FULL JOIN raw.erp__runs USING (run_id)",
        &["detail", "zz"],
    ),
    // The merged column stays when that of one side is left out.
    (
        "SELECT * EXCLUDE (s.run_id) FROM raw.erp__sites s FULL JOIN raw.erp__runs r USING (run_id)",
        &["detail", "run_id"],
    ),
    (
        "SELECT * EXCLUDE (r.run_id) FROM raw.erp__sites s FULL JOIN raw.erp__runs r USING (run_id)",
        &["detail", "run_id"],
    ),
    (
        "SELECT * EXCLUDE (o.run_id) FROM (SELECT run_id FROM raw.erp__sites) s FULL JOIN \
         (SELECT run_id FROM raw.erp__runs) r USING (run_id), (SELECT 1 AS run_id) o",
        &["run_id"],
    ),
    (
        "SELECT * EXCLUDE (s.run_id) FROM (SELECT run_id, 1 AS n FROM raw.erp__runs) s \
         SEMI JOIN raw.erp__runs r USING (run_id)",
        &[],
    ),
    (
        "SELECT s.* FROM raw.erp__sites s FULL JOIN raw.erp__runs r USING (run_id)",
        &[],
    ),
    // The right side of these joins gives no column.
    (
        "SELECT * FROM (SELECT 1 AS x) SEMI JOIN (SELECT 2 AS x) ON true, (SELECT run_id AS x FROM raw.erp__runs)",
        &["x_1"],
    ),
    (
        "SELECT * FROM (SELECT 1 AS x) ANTI JOIN (SELECT run_id AS x FROM raw.erp__runs) ON false",
        &[],
    ),
    // The branches of a set operation, by position and by name.
    (
        "SELECT id AS a, site AS b FROM raw.erp__runs UNION ALL SELECT id, run_id FROM raw.erp__runs",
        &["b"],
    ),
    (
        "SELECT id AS a, site AS b FROM raw.erp__runs UNION ALL BY NAME \
      SELECT 'x' AS b, id AS a, run_id AS c FROM raw.erp__runs",
        &["c"],
    ),
    (
        "SELECT 1 AS a, 'x' AS b FROM raw.erp__runs UNION BY NAME SELECT run_id AS b, 2 AS a FROM raw.erp__runs",
        &["b"],
    ),
    (
        "SELECT run_id AS a FROM raw.erp__runs EXCEPT SELECT contact FROM raw.erp__sites",
        &["a"],
    ),
    (
        "SELECT site AS a FROM raw.erp__runs INTERSECT SELECT site FROM raw.erp__runs",
        &[],
    ),
    // A repeated name is numbered.
    ("SELECT 1 AS x, run_id AS x FROM raw.erp__runs", &["x_1"]),
    (
        "SELECT run_id AS x, 1 AS x, detail AS x FROM raw.erp__runs",
        &["x", "x_2"],
    ),
    (
        "SELECT x_1 AS a, x AS b FROM (SELECT 1 AS x, run_id AS x FROM raw.erp__runs)",
        &["a"],
    ),
    (
        "SELECT run_id_1 AS a, contact AS b FROM (SELECT * FROM raw.erp__sites, raw.erp__runs)",
        &["a"],
    ),
    (
        "SELECT run_id_id AS a, id AS b \
         FROM (SELECT 1 AS run_id_id, * FROM raw.erp__sites, raw.erp__runs)",
        &[],
    ),
];
