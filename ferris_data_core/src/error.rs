use std::fmt;

#[derive(Debug)]
pub enum FerrisError {
    Database(sqlx::Error),
    NotFound,
    QueryParseError(String),
}

impl fmt::Display for FerrisError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FerrisError::Database(e) => write!(f, "database error: {e}"),
            FerrisError::NotFound => write!(f, "entity not found"),
            FerrisError::QueryParseError(m) => write!(f, "invalid query: {m}"),
        }
    }
}

impl std::error::Error for FerrisError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            FerrisError::Database(e) => Some(e),
            _ => None,
        }
    }
}

impl From<sqlx::Error> for FerrisError {
    fn from(e: sqlx::Error) -> Self {
        FerrisError::Database(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_messages_are_in_english() {
        assert_eq!(FerrisError::NotFound.to_string(), "entity not found");
        assert_eq!(
            FerrisError::QueryParseError("unknown sort column: foo".into()).to_string(),
            "invalid query: unknown sort column: foo"
        );
    }
}
