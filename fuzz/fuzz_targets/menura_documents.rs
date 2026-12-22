#![no_main]

#[path = "../src/inputs.rs"]
#[allow(dead_code, reason = "each target calls one function of the module")]
mod inputs;

libfuzzer_sys::fuzz_target!(|bytes: &[u8]| inputs::menura_documents(bytes));
