#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SqlDialect {
    Postgres,
    #[default]
    Sqlite,
    Mysql,
}

impl SqlDialect {
    /// Placeholder for the n-th parameter (1-based index).
    pub fn placeholder(&self, index: usize) -> String {
        match self {
            SqlDialect::Postgres => format!("${index}"),
            SqlDialect::Sqlite | SqlDialect::Mysql => "?".to_string(),
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "postgres" | "postgresql" | "pg" => Some(SqlDialect::Postgres),
            "sqlite" => Some(SqlDialect::Sqlite),
            "mysql" | "mariadb" => Some(SqlDialect::Mysql),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_by_dialect() {
        assert_eq!(SqlDialect::Postgres.placeholder(1), "$1");
        assert_eq!(SqlDialect::Postgres.placeholder(12), "$12");
        assert_eq!(SqlDialect::Sqlite.placeholder(1), "?");
        assert_eq!(SqlDialect::Sqlite.placeholder(3), "?");
        assert_eq!(SqlDialect::Mysql.placeholder(2), "?");
    }

    #[test]
    fn from_name_aliases_and_case_insensitivity() {
        assert_eq!(SqlDialect::from_name("postgres"), Some(SqlDialect::Postgres));
        assert_eq!(SqlDialect::from_name("PostgreSQL"), Some(SqlDialect::Postgres));
        assert_eq!(SqlDialect::from_name("PG"), Some(SqlDialect::Postgres));
        assert_eq!(SqlDialect::from_name("SQLite"), Some(SqlDialect::Sqlite));
        assert_eq!(SqlDialect::from_name("mysql"), Some(SqlDialect::Mysql));
        assert_eq!(SqlDialect::from_name("MariaDB"), Some(SqlDialect::Mysql));
        assert_eq!(SqlDialect::from_name("oracle"), None);
    }
}
