fn f(table: &str, id: &str, names: &[&str], root: &Path) {
    let a = ["SELECT 1", "FROM t"].join(" ");
    let b = ["selected ", id, " and created ", table].concat();
    let c = ["create `", table, "`"].concat();
    let d = names.join(" and ");
    let e = root.join("select").join("VERSION");
    let g = sql!("SELECT * FROM {table}", table = quote_identifier(table));
    let h = [["SELECT 1", "SELECT 2"], names].concat();
    let i = SqlText::join(names, &sql!(" AND "));
    let j = concat(["SELECT ", id]);
    let k = ["SELECT 1", id].len();
    let l = f(["SELECT 1", id]).concat();
    let m = names[0].join("x");
    let n = text(id, "SELECT 1").join(names);
    let o = join("SELECT 1", id);
    let p = concat != id && g("SELECT {}");
    let q = ["SELECT 1", id] + g(id).concat();
}
