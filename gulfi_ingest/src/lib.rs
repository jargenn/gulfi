pub mod pipeline;
mod reader;
mod sqlite;

pub use pipeline::*;
pub use reader::*;
pub use sqlite::*;

pub const MEMORY_DB_PATH: &str = ":memory:";
