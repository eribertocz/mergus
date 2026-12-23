fn f(table: &str) {
    // sql: identifiers quoted by quote_identifier
    let a = format!("SELECT * FROM {}", quote_identifier(table));
}
