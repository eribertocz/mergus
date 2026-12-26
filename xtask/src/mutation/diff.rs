//! The diff that `cargo mutants --in-diff` reads.

/// The unified diff `text` with every deleted line that starts with `--` cut to its `-`. Git
/// writes such a line, a comment of SQL for one, as `--- text`, which `cargo mutants` takes for
/// the name of a file. It reads the lines that stay and those added, never a deleted one.
pub(super) fn readable(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    // The lines left of the old and of the new file in the hunk.
    let (mut old, mut new) = (0, 0);
    for line in text.split_inclusive('\n') {
        if old == 0 && new == 0 {
            (old, new) = hunk(line).unwrap_or_default();
        } else {
            match line.as_bytes().first() {
                Some(b'-') => old -= 1,
                Some(b'+') => new -= 1,
                // `\ No newline at end of file`.
                Some(b'\\') => {}
                _ => (old, new) = (old - 1, new - 1),
            }
            if line.starts_with("---") {
                out.push_str("-\n");
                continue;
            }
        }
        out.push_str(line);
    }
    out
}

/// How many lines of the old and of the new file follow the header `@@ -1,2 +3,4 @@`.
fn hunk(line: &str) -> Option<(i64, i64)> {
    let mut ranges = line.strip_prefix("@@ -")?.split(' ');
    let old = ranges.next()?;
    let new = ranges.next()?.strip_prefix('+')?;
    let count = |range: &str| {
        range
            .split_once(',')
            .map_or(Some(1), |(_, count)| count.parse().ok())
    };
    Some((count(old)?, count(new)?))
}

#[cfg(test)]
mod tests {
    use super::readable;

    #[test]
    fn mg_req_0159_a_deleted_line_that_starts_with_two_dashes_is_read() {
        let diff = "\
diff --git a/a.sql b/a.sql
--- a/a.sql
+++ b/a.sql
@@ -1,5 +1,4 @@
 select 1
--- a comment
---
-old
+new
+-- kept
 end
@@ -9 +9 @@ where
+++ added
\\ No newline at end of file
--- last
\\ No newline at end of file
--- a/b.rs
+++ b/b.rs
@@ -0,0 +1 @@
+fn b() {}
";
        let expected = diff
            .replace("--- a comment\n---\n-old", "-\n-\n-old")
            .replace("--- last", "-");
        assert_eq!(readable(diff), expected);
    }
}
