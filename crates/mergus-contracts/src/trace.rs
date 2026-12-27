//! The identifier that follows one request through a platform: the trace of W3C Trace Context
//! (MG-REQ-1458). It comes from outside, so it names and never decides.

/// The length of a `traceparent` of version `00`, of which every later version starts with the
/// same parts.
const LENGTH: usize = 55;

/// The identifier of a trace: 32 lowercase hexadecimal characters, not all zero.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TraceId(String);

impl TraceId {
    /// The trace of `header`, the value of a `traceparent`; `None` when it is malformed, which
    /// is as if there was none (MG-REQ-1458.2). Nothing else of the header is kept.
    ///
    /// # Examples
    ///
    /// ```
    /// use mergus_contracts::TraceId;
    ///
    /// let header = "00-0af7651916cd43dd8448eb211c80319c-b7ad6b7169203331-01";
    /// let trace = TraceId::parse(header).unwrap();
    /// assert_eq!(trace.as_str(), "0af7651916cd43dd8448eb211c80319c");
    /// assert_eq!(TraceId::parse("0af7651916cd43dd8448eb211c80319c"), None);
    /// ```
    #[must_use]
    pub fn parse(header: &str) -> Option<Self> {
        let (known, rest) = header.split_at_checked(LENGTH)?;
        let parts: Vec<&str> = known.split('-').collect();
        let [version, trace, parent, flags] = parts.as_slice() else {
            return None;
        };
        // A later version may add parts, each after a dash; version `ff` is not one.
        let ends = rest.is_empty() || (*version != "00" && rest.starts_with('-'));
        let valid = ends
            && hexadecimal(version, 2)
            && *version != "ff"
            && hexadecimal(trace, 32)
            && !zero(trace)
            && hexadecimal(parent, 16)
            && !zero(parent)
            && hexadecimal(flags, 2);
        valid.then(|| Self((*trace).to_owned()))
    }

    /// Its 32 characters.
    ///
    /// # Examples
    ///
    /// ```
    /// use mergus_contracts::TraceId;
    ///
    /// let trace = TraceId::parse("00-0af7651916cd43dd8448eb211c80319c-b7ad6b7169203331-01");
    /// assert_eq!(trace.unwrap().as_str().len(), 32);
    /// ```
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The `traceparent` that hands this trace to a program, from the part of it that `span`
    /// names; it does not say that the trace is recorded.
    ///
    /// # Examples
    ///
    /// ```
    /// use mergus_contracts::TraceId;
    ///
    /// let header = "00-0af7651916cd43dd8448eb211c80319c-b7ad6b7169203331-01";
    /// let given = TraceId::parse(header).unwrap().traceparent(10);
    /// assert_eq!(given, "00-0af7651916cd43dd8448eb211c80319c-000000000000000a-00");
    /// ```
    #[must_use]
    pub fn traceparent(&self, span: u64) -> String {
        // All zero is not the name of a part.
        format!("00-{}-{:016x}-00", self.0, span.max(1))
    }
}

impl std::fmt::Display for TraceId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// Whether `text` is `length` lowercase hexadecimal characters.
fn hexadecimal(text: &str, length: usize) -> bool {
    text.len() == length
        && text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// Whether `text` is all zero, which names nothing.
fn zero(text: &str) -> bool {
    text.bytes().all(|byte| byte == b'0')
}

#[cfg(test)]
mod tests {
    use super::TraceId;

    const TRACE: &str = "0af7651916cd43dd8448eb211c80319c";

    #[test]
    fn mg_req_1458_2_a_malformed_header_names_no_trace() {
        let parent = "b7ad6b7169203331";
        for header in [
            String::new(),
            TRACE.to_owned(),
            format!("00-{TRACE}-{parent}"),
            format!("00-{TRACE}-{parent}-1"),
            format!("00-{TRACE}-{parent}-01-more"),
            format!("00-{TRACE}-{parent}-01 "),
            format!("ff-{TRACE}-{parent}-01"),
            format!("01-{TRACE}-{parent}-01.more"),
            format!("00-{}-{parent}-01", TRACE.to_uppercase()),
            format!("00-{}-{parent}-01", "0".repeat(32)),
            format!("00-{TRACE}-{}-01", "0".repeat(16)),
            format!("00_{TRACE}_{parent}_01"),
            format!("00-{TRACE}-{parent}-0\u{e9}"),
        ] {
            assert_eq!(TraceId::parse(&header), None, "{header}");
        }
    }

    #[test]
    fn mg_req_1458_1_a_later_version_names_its_trace() {
        let header = format!("cc-{TRACE}-b7ad6b7169203331-01-what-the-future-will-be-like");
        let trace = TraceId::parse(&header).unwrap();
        assert_eq!((trace.as_str(), trace.to_string().as_str()), (TRACE, TRACE));
    }
}
