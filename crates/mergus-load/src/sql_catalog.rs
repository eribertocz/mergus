//! A DuckLake catalog a session attaches, with the name errors give it.

use mergus_contracts::Text;
use mergus_ports::DuckLakeCatalog;

/// A DuckLake catalog the SQL of a model reads directly, with the name its errors
/// give it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SqlCatalog {
    /// The catalog: raw's, from [`crate::raw_catalog`].
    pub catalog: DuckLakeCatalog,
    /// The name errors give it: its file, or the reference of its secret, never the
    /// secret's value ([`mergus_adapter_ducklake::Catalog::name`]).
    pub name: String,
}

impl SqlCatalog {
    /// `message` with the catalog's metadata, which holds the resolved connection of a
    /// PostgreSQL catalog, replaced by its name (MG-REQ-0515.2).
    #[must_use]
    pub fn redact(&self, message: &Text) -> Text {
        let metadata = self.catalog.metadata.as_str();
        let connection = ["postgres:", "sqlite:"]
            .into_iter()
            .find_map(|prefix| metadata.strip_prefix(prefix))
            .unwrap_or(metadata);
        message.rewritten(&|_, text| {
            [metadata, connection]
                .into_iter()
                .filter(|secret| !secret.is_empty())
                .fold(text.to_owned(), |text, secret| {
                    text.replace(secret, &self.name)
                })
        })
    }
}

#[cfg(test)]
mod tests {
    use mergus_contracts::Text;
    use mergus_ports::DuckLakeCatalog;

    use super::SqlCatalog;

    #[test]
    fn mg_req_0515_2_an_error_names_the_catalog_and_never_its_connection() {
        let catalog = |metadata: &str| SqlCatalog {
            catalog: DuckLakeCatalog {
                alias: "raw".to_owned(),
                metadata: metadata.to_owned(),
                data_path: "s3://raw/".to_owned(),
            },
            name: "secret raw_catalog".to_owned(),
        };
        let connection = "host=db password=hunter2";
        let raw = catalog(&format!("postgres:{connection}"));
        for shown in [connection.to_owned(), format!("postgres:{connection}")] {
            let message = raw.redact(&Text::verbatim(format!("cannot attach `{shown}`: refused")));
            assert_eq!(message, "cannot attach `secret raw_catalog`: refused");
        }
        assert_eq!(catalog("").redact(&Text::verbatim("refused")), "refused");
    }
}
