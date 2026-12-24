fn f(table: &str, id: &str, conditions: &[&str], out: &mut Vec<String>) {
    let _ = 1;
    let a = ["SELECT * FROM t WHERE id = ", id].concat();
    let b = ["  delete from t where id =", id].join(" ");
    let c = vec!["DROP TABLE", table].join(" ");
    let d = (&["TEMP VIEW ", table].concat()).len();
    let e = [id, " FROM ", table].concat();
    let g = [
        "ATTACH ",
        table,
    ]
    .concat();
    let h = ["SELECT", id].iter().map(|it| it.trim()).collect::<Vec<_>>().join(" ");
    // The separator is SQL.
    let i = conditions.join(" AND ");
    let j = conditions.iter().map(|it| it.trim()).collect::<Vec<_>>().join(" UNION ALL ");
    let k = [["CREATE SCHEMA ", table].concat(), id.to_owned()].concat();
    let l = ["WITH x AS (", id, ") SELECT * FROM x"].concat();
    let m = [g(id), " FROM ", table].concat();
}
