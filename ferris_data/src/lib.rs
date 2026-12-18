//! Facade crate: re-exports `ferris_data_core`, procedural macros, and `sqlx`.

pub use ferris_data_core::*;
pub use ferris_data_macros::{query, repository, Entity};
pub use sqlx;
