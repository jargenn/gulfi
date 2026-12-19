pub mod pipeline;
mod reader;
mod sqlite;

pub use pipeline::*;
pub use reader::*;
pub use sqlite::*;

pub const MEMORY_DB_PATH: &str = ":memory:";
pub const SEPARATOR_LINE: &str = "----------------------------------------------------------------------------------------------------";

#[inline]
pub fn normalize(str: &str) -> String {
    str.trim_matches(|c| !char::is_ascii_alphabetic(&c))
        .trim()
        .to_lowercase()
}

#[inline]
pub fn clean_html(str: String) -> String {
    if ammonia::is_html(&str) {
        ammonia::clean(&str)
    } else {
        str
    }
}
