//! An environment that shares what `prod` published (MG-REQ-1202, MG-REQ-1203).

use mergus_catalog::{CatalogStore, Publication, seal};
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_cycle::{Asked, check_run, plan_run};
use mergus_plan::{Backfill, physical_name};
use mergus_ports::Timestamp;
use serde_json::json;

use super::{Machine, START, assert_story, shown};

/// A project of one published table by day, whose environment `staging` has a gold of its own.
const SHOP: [(&str, &str); 3] = [
    (
        "project.toml",
        "name = \"shop\"\n[gold]\nprofile = \"local\"\nlocation = \"<directory>/gold\"\n\
         [environments.staging]\n\
         gold = { profile = \"local\", location = \"<directory>/staging\" }\n",
    ),
    (
        "models/gold/trade/daily.sql",
        "SELECT DATE '2026-01-02' AS sold_at, 1 AS n\n",
    ),
    (
        "models/gold/trade/mergus.toml",
        "[daily]\npartition_by = \"date_trunc('day', sold_at)\"\n",
    ),
];

impl Machine {
    /// Publishes to `prod` a manifest whose one table is `daily` as the project defines it now.
    fn publish_daily(&self) {
        let view = self.view().unwrap();
        let asked = Asked::of(&self.ports(), &view, &["daily"], None).unwrap();
        let planned = plan_run(&self.ports(), &view, asked).unwrap();
        let name = "gold.trade.daily";
        let definition = planned.plan.definition("daily").unwrap();
        let physical = physical_name(name, definition);
        let version = json!({"origin": "ducklake:prod", "snapshot": "1"});
        let manifest: MergusManifest = serde_json::from_value(json!({
            "contract": "mergus_manifest", "contract_version": 1,
            "manifest_id": "00f067aa0ba902b7a3ce929d0e0e4736", "environment": "prod",
            "schema_document_id": version, "state_document_id": version,
            "published_at": "2026-11-22T20:00:00.000Z",
            "readable_until": "2026-11-29T20:00:00.000Z",
            "catalogs": [],
            "tables": [{
                "name": name, "physical": physical, "definition": definition, "level": "A", "engine": "ducklake",
                "location": "gold", "encrypted": false, "live": false,
                "freshness": {"data_as_of": "2026-11-22T20:00:00.000Z", "fresh": "1h"},
                "pin": {"kind": "live"},
                "quality": {"status": "passed", "passed": 1, "warned": 0, "failed": 0},
                "health": {"status": "healthy"},
            }],
            "model_hash": format!("sha256:{:064x}", 1),
            "run_id": format!("{:032x}", 1), "mergus_version": "0.8.0", "hash": "",
        }))
        .unwrap();
        let catalog = CatalogStore::local(&self.files, &self.directory.join("gold"));
        catalog.mark_state().unwrap();
        let publication = Publication {
            schema: Some(b"{}"),
            state: b"{}",
            manifest: &seal(manifest, None).unwrap(),
            moved_at: Timestamp::from_unix_nanos(START),
            clock: self.clock.as_ref(),
        };
        catalog.publish(&publication).unwrap();
    }

    /// The check of a backfill of `daily`.
    fn check_backfill(&self) {
        let given = self.view().and_then(|view| {
            let ports = self.ports();
            let mut request = Asked::of(&ports, &view, &["daily"], None)?.request;
            let to = request.run_start.unwrap();
            let backfill = Backfill { from: to, to };
            request.backfill = [("daily".to_owned(), backfill)].into();
            check_run(&ports, &view, request)
        });
        self.tell("check a backfill", &shown(given));
    }
}

/// A plan that would write a table of `prod` is refused; one that reuses it is not.
#[test]
fn mg_req_1202_2_no_environment_writes_a_table_of_prod() {
    let mut machine = Machine::new(&SHOP);
    machine.env = "staging";
    machine.check_backfill();
    machine.env = "prod";
    machine.publish_daily();
    machine.check_backfill();
    machine.env = "staging";
    machine.check();
    machine.check_backfill();
    assert_story!(machine, "shared");
}
