//! What the diagnostics of the commands say besides their code and message (MG-REQ-1324).

use mergus_contracts::Text;
use mergus_ports::{Operation, Place, PortName};
use mergus_security::{SecretRef, StoreError};
use mergus_source::{IndexWarning, Unindexed};

use crate::Location;
use crate::commands::diagnostic::{index_diagnostic, store_diagnostic};

#[test]
fn mg_req_1007_4_a_keychain_that_cannot_be_written_has_the_hint_of_its_service() {
    let reference = SecretRef::from_name("till").unwrap();
    let keychain =
        Place::new(PortName::Keychain, Operation::Write, "mergus").failed("it is locked");
    let unwritable = store_diagnostic(&StoreError::Unwritable {
        reference: reference.clone(),
        keychain,
    });
    let hint = unwritable.hint.unwrap();
    assert!(
        hint.to_string().ends_with("then run the command again."),
        "{hint}"
    );
    let empty = store_diagnostic(&StoreError::Empty { reference });
    assert_eq!(empty.hint, None);
}

#[test]
fn mg_req_0431_2_a_missing_index_is_located_with_the_index_to_create() {
    let warning = IndexWarning {
        source_name: "erp".to_owned(),
        table: "orders".to_owned(),
        unindexed: Unindexed::Key,
        columns: vec!["id".to_owned()],
    };
    let shown = index_diagnostic(&warning, "code/sources/erp.toml");
    assert!(shown.warning);
    let place = Location::at("code/sources/erp.toml", None);
    assert_eq!(shown.location, Some(place));
    let hint = format!("Add the index `{}` to the source.", warning.suggestion());
    assert_eq!(shown.hint, Some(Text::verbatim(hint)));
}
