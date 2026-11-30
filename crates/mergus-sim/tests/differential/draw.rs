//! The inputs of a pair, drawn from a seed by the simulator's own generator.

use std::sync::Arc;

use arrow::array::{ArrayRef, Float64Array, Int64Array, RecordBatch};
use arrow::datatypes::{DataType, Field, Schema, SchemaRef};
use mergus_ports::Random;
use mergus_sim::SimRandom;

/// Numbers drawn from one seed.
pub struct Draw {
    random: SimRandom,
}

impl Draw {
    /// The numbers of `seed`; `stream` separates the draws of the pairs of one seed.
    pub fn new(seed: u64, stream: u64) -> Self {
        Self {
            random: SimRandom::new(seed.wrapping_mul(0x100).wrapping_add(stream)),
        }
    }

    /// A number in `low..=high`.
    pub fn between(&self, low: u64, high: u64) -> u64 {
        low + self.random.next_u64() % (high - low + 1)
    }

    /// Whether an event of `percent` in a hundred happens.
    pub fn chance(&self, percent: u64) -> bool {
        self.random.next_u64() % 100 < percent
    }

    /// A value in `0.00..=999.99`, with two decimals, or `NULL` `nulls` times in a hundred.
    pub fn money(&self, nulls: u64) -> Option<f64> {
        let cents = self.between(0, 99_999);
        (!self.chance(nulls)).then(|| f64::from(u32::try_from(cents).unwrap()) / 100.0)
    }
}

/// The schema of `orders`: `id BIGINT, amount DOUBLE, rate DOUBLE`.
pub fn orders_schema() -> SchemaRef {
    Arc::new(Schema::new(vec![
        Field::new("id", DataType::Int64, true),
        Field::new("amount", DataType::Float64, true),
        Field::new("rate", DataType::Float64, true),
    ]))
}

/// Between 0 and 60 rows of `orders`, with distinct ids in a drawn order and some `NULL`s,
/// in one to three batches.
pub fn orders(draw: &Draw) -> Vec<RecordBatch> {
    let count = draw.between(0, 60);
    let mut ids: Vec<i64> = (1..=i64::try_from(count).unwrap()).collect();
    for last in (1..ids.len()).rev() {
        let other = usize::try_from(draw.between(0, u64::try_from(last).unwrap())).unwrap();
        ids.swap(last, other);
    }
    let batches = usize::try_from(draw.between(1, 3)).unwrap();
    let size = ids.len().div_ceil(batches).max(1);
    ids.chunks(size)
        .map(|chunk| {
            let amounts: Vec<Option<f64>> = chunk.iter().map(|_| draw.money(10)).collect();
            let rates: Vec<Option<f64>> = chunk
                .iter()
                .map(|_| draw.money(15).map(|rate| rate / 100.0))
                .collect();
            let columns: Vec<ArrayRef> = vec![
                Arc::new(Int64Array::from(chunk.to_vec())),
                Arc::new(Float64Array::from(amounts)),
                Arc::new(Float64Array::from(rates)),
            ];
            RecordBatch::try_new(orders_schema(), columns).unwrap()
        })
        .collect()
}
