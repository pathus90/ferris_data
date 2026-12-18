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

    /// Quotes a SQL table or column identifier according to the dialect.
    pub fn quote_ident(&self, ident: &str) -> String {
        match self {
            SqlDialect::Postgres | SqlDialect::Sqlite => {
                format!("\"{}\"", ident.replace('"', "\"\""))
            }
            SqlDialect::Mysql => format!("`{}`", ident.replace('`', "``")),
        }
    }

    /// Formats a list of column names as a comma-separated, dialect-quoted projection list.
    pub fn join_quoted_columns(&self, columns: &[&str]) -> String {
        columns
            .iter()
            .map(|c| self.quote_ident(c))
            .collect::<Vec<_>>()
            .join(", ")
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
        assert_eq!(
            SqlDialect::from_name("postgres"),
            Some(SqlDialect::Postgres)
        );
        assert_eq!(
            SqlDialect::from_name("PostgreSQL"),
            Some(SqlDialect::Postgres)
        );
        assert_eq!(SqlDialect::from_name("PG"), Some(SqlDialect::Postgres));
        assert_eq!(SqlDialect::from_name("SQLite"), Some(SqlDialect::Sqlite));
        assert_eq!(SqlDialect::from_name("mysql"), Some(SqlDialect::Mysql));
        assert_eq!(SqlDialect::from_name("MariaDB"), Some(SqlDialect::Mysql));
        assert_eq!(SqlDialect::from_name("oracle"), None);
    }

    #[test]
    fn quote_ident_and_join_columns_per_dialect() {
        assert_eq!(SqlDialect::Sqlite.quote_ident("order"), "\"order\"");
        assert_eq!(SqlDialect::Postgres.quote_ident("group"), "\"group\"");
        assert_eq!(SqlDialect::Mysql.quote_ident("order"), "`order`");
        assert_eq!(
            SqlDialect::Postgres.join_quoted_columns(&["id", "order", "name"]),
            "\"id\", \"order\", \"name\""
        );
        assert_eq!(
            SqlDialect::Mysql.join_quoted_columns(&["id", "order"]),
            "`id`, `order`"
        );
    }
}
