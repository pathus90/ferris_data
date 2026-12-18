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
            FerrisError::Database(e) => write!(f, "erreur base de données : {e}"),
            FerrisError::NotFound => write!(f, "entité introuvable"),
            FerrisError::QueryParseError(m) => write!(f, "requête invalide : {m}"),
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
