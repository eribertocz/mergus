//! The `run_id` of a command run (MG-REQ-0296.1).

use mergus_ports::Random;

/// A W3C trace id drawn from `random`: 32 lowercase hexadecimal characters, never all zero
/// (MG-REQ-0296.1).
pub(crate) fn draw(random: &dyn Random) -> String {
    let mut bytes = [0_u8; 16];
    for _ in 0..8 {
        random.fill(&mut bytes);
        if bytes.iter().any(|byte| *byte != 0) {
            break;
        }
    }
    if bytes.iter().all(|byte| *byte == 0) {
        bytes[15] = 1;
    }
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
