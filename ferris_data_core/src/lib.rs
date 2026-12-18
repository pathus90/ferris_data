//! Runtime components of `ferris_data`: repository traits, pagination, errors, and SQL dialects.

pub mod dialect;
pub mod error;
pub mod pagination;
pub mod traits;

pub use dialect::SqlDialect;
pub use error::FerrisError;
pub use pagination::{Direction, Page, Pageable, Sort};
pub use traits::{
    BindFields, CrudRepository, EntityMetadata, PagingAndSortingRepository, Repository,
};

/// Internal helpers used by macro-generated code. Not part of the public API.
#[doc(hidden)]
pub mod __private {
    const fn str_eq(a: &str, b: &str) -> bool {
        let a = a.as_bytes();
        let b = b.as_bytes();
        if a.len() != b.len() {
            return false;
        }
        let mut i = 0;
        while i < a.len() {
            if a[i] != b[i] {
                return false;
            }
            i += 1;
        }
        true
    }

    /// Compile-time (`const`) check that a column exists in `EntityMetadata::COLUMNS`.
    pub const fn has_column(columns: &[&str], name: &str) -> bool {
        let mut i = 0;
        while i < columns.len() {
            if str_eq(columns[i], name) {
                return true;
            }
            i += 1;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::__private::has_column;

    #[test]
    fn const_has_column_checks() {
        const COLS: &[&str] = &["id", "name", "email", "created_at"];
        const HAS_ID: bool = has_column(COLS, "id");
        const HAS_CREATED: bool = has_column(COLS, "created_at");
        const HAS_MISSING: bool = has_column(COLS, "unknown");
        const HAS_PREFIX: bool = has_column(COLS, "nam");

        assert!(HAS_ID);
        assert!(HAS_CREATED);
        assert!(!HAS_MISSING);
        assert!(!HAS_PREFIX);
        assert!(!has_column(&[], "id"));
    }
}
