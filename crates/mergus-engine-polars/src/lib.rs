//! Execute Polars steps.
//!
//! Until a phase adds the `native` and `in_process` levels, every Polars model runs at the
//! `subprocess` level (MG-REQ-0635.3): one Python child started through the `Python` port, which
//! confines it (MG-REQ-0688), in the model's own fresh directory under the run's work directory,
//! with only the allowlisted environment of [`child_environment`].
//!
//! [`plan_model`] calls each step once with empty LazyFrames that carry the input schemas and
//! returns the schema of the result and the columns read of each input. [`execute_model`] sends
//! the rows of each input as the child asks for them and gives the result to its caller as it
//! comes: both travel as Arrow record batches over the pipes of the child, and neither process
//! holds an input or the result (MG-REQ-0679). The child imports a copy of the model file and
//! adds nothing to its module, so a step stays a plain function a Python test can call
//! (MG-REQ-0619.1).
//!
//! [`Managed`] is the Python environment that a version of Mergus creates for them
//! (MG-REQ-0681).
//!
//! Both take the run's cancel token: once it is set, a running child is killed, no other
//! starts, the model's directory is deleted and the model fails with
//! [`PolarsError::Cancelled`], which has no code (MG-REQ-0708.1).

#![forbid(unsafe_code)]

mod child;
mod error;
mod exchange;
mod frames;
mod managed;
mod model;

pub use child::{Input, Output, Planned, Rows, child_environment, execute_model, plan_model};
pub use error::{PolarsError, StepFailure};
pub use managed::{Managed, PythonError, RemoveError};
pub use model::{Model, Parameter, Source, Step, model_dir};
