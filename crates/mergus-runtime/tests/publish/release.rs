//! MG-REQ-0719, MG-REQ-0901: step 2 releases the gold adapter once it has committed, before
//! the integrity checks of step 3 open the same storage, and a later step gets it again.

use mergus_adapter::{AdapterError, StorageAdapter};
use mergus_runtime::{GoldStorage, publish};
use mergus_sim::SimRandom;

use super::fixture::{Checks, Files, Gold, Log, catalog, clock, levels, stage, written};

/// A gold whose adapter is released after the commit, logging `release` and `open`.
struct Released {
    gold: Gold,
    log: Log,
    open: bool,
}

impl GoldStorage for Released {
    fn adapter(&mut self) -> Result<&mut dyn StorageAdapter, AdapterError> {
        if !self.open {
            self.log.push("open");
            self.open = true;
        }
        Ok(&mut self.gold)
    }

    fn release(&mut self) {
        self.log.push("release");
        self.open = false;
    }
}

#[test]
fn mg_req_0719_gold_is_released_before_the_integrity_checks() {
    let log = Log::default();
    let files = Files::new(&log);
    let store = catalog(&files);
    let levels = levels(&["a", "b"]);
    let (clock, random) = (clock(), SimRandom::new(7));
    let stage = stage(&store, &levels, &clock, &random);
    let mut gold = Released {
        gold: Gold::new(&log),
        log: log.clone(),
        open: true,
    };
    let mut checks = Checks::new(&log);
    publish(
        &stage,
        &mut gold,
        vec![written("a"), written("b")],
        &mut checks,
    )
    .unwrap();
    let entries = log.entries();
    let at = |entry: &str| entries.iter().position(|e| e == entry).unwrap();
    assert!(at("commit") < at("release"), "{entries:?}");
    assert!(at("release") < at("integrity"), "{entries:?}");
    // Step 5 pins the tables on the adapter opened again.
    assert!(at("integrity") < at("open"), "{entries:?}");
    assert!(at("open") < at("pin gold.a"), "{entries:?}");
    assert_eq!(entries.iter().filter(|e| *e == "release").count(), 1);
}
