//! Compile-time SQL builder for a target SQL dialect.
//!
//! Table and column names unknown at macro expansion time are passed as `"{}"`;
//! generated code interpolates them via `format!(sql, ...)`.

use crate::ast::*;
use crate::entity::EntityInspector;
use crate::lexer::ParseError;
use ferris_data_core::SqlDialect;

pub struct SqlDialectBuilder {
    dialect: SqlDialect,
    param_index: usize,
}

impl SqlDialectBuilder {
    pub fn new(dialect: SqlDialect) -> Self {
        Self {
            dialect,
            param_index: 0,
        }
    }

    fn next_placeholder(&mut self) -> String {
        self.param_index += 1;
        self.dialect.placeholder(self.param_index)
    }

    fn q(&self, ident: &str) -> String {
        if ident == "{}" {
            "{}".to_string()
        } else {
            self.dialect.quote_ident(ident)
        }
    }

    fn build_where(&mut self, ast: &QueryAst) -> Result<String, ParseError> {
        if ast.conditions.is_empty() {
            return Ok(String::new());
        }
        let mut sql = String::from(" WHERE ");
        for c in &ast.conditions {
            let col = self.q(&c.column);
            let expr = match c.operator {
                ComparisonOp::Eq => format!("{col} = {}", self.next_placeholder()),
                ComparisonOp::Neq => format!("{col} <> {}", self.next_placeholder()),
                ComparisonOp::Like
                | ComparisonOp::StartsWith
                | ComparisonOp::EndsWith
                | ComparisonOp::Containing => format!("{col} LIKE {}", self.next_placeholder()),
                ComparisonOp::IgnoreCase => {
                    format!("LOWER({col}) = LOWER({})", self.next_placeholder())
                }
                ComparisonOp::Gt => format!("{col} > {}", self.next_placeholder()),
                ComparisonOp::Gte => format!("{col} >= {}", self.next_placeholder()),
                ComparisonOp::Lt => format!("{col} < {}", self.next_placeholder()),
                ComparisonOp::Lte => format!("{col} <= {}", self.next_placeholder()),
                ComparisonOp::Between => {
                    let a = self.next_placeholder();
                    let b = self.next_placeholder();
                    format!("{col} BETWEEN {a} AND {b}")
                }
                ComparisonOp::IsNull => format!("{col} IS NULL"),
                ComparisonOp::IsNotNull => format!("{col} IS NOT NULL"),
                ComparisonOp::In => {
                    return Err(ParseError(
                        "the `in` operator requires dynamic placeholder expansion".into(),
                    ))
                }
            };
            sql.push_str(&expr);
            if let Some(l) = c.combinator {
                sql.push_str(match l {
                    LogicalOp::And => " AND ",
                    LogicalOp::Or => " OR ",
                });
            }
        }
        Ok(sql)
    }

    fn build_tail(&mut self, ast: &QueryAst) -> Result<String, ParseError> {
        let mut sql = self.build_where(ast)?;
        if !ast.order_by.is_empty() {
            let parts: Vec<String> = ast
                .order_by
                .iter()
                .map(|o| format!("{} {}", self.q(&o.column), o.direction.as_sql()))
                .collect();
            sql.push_str(&format!(" ORDER BY {}", parts.join(", ")));
        }
        if let Some(n) = ast.limit {
            sql.push_str(&format!(" LIMIT {n}"));
        }
        Ok(sql)
    }

    pub fn build_select(
        &mut self,
        table: &str,
        columns: &str,
        ast: &QueryAst,
    ) -> Result<String, ParseError> {
        self.param_index = 0;
        let distinct = if ast.distinct { "DISTINCT " } else { "" };
        Ok(format!(
            "SELECT {distinct}{columns} FROM {}{}",
            self.q(table),
            self.build_tail(ast)?
        ))
    }

    pub fn build_count(&mut self, table: &str, ast: &QueryAst) -> Result<String, ParseError> {
        self.param_index = 0;
        Ok(format!(
            "SELECT COUNT(*) FROM {}{}",
            self.q(table),
            self.build_where(ast)?
        ))
    }

    pub fn build_delete(&mut self, table: &str, ast: &QueryAst) -> Result<String, ParseError> {
        self.param_index = 0;
        Ok(format!(
            "DELETE FROM {}{}",
            self.q(table),
            self.build_where(ast)?
        ))
    }

    /// Insert query (omits `#[auto_increment]` primary key when present).
    /// On SQLite and PostgreSQL, appends `RETURNING <quoted_columns>`.
    pub fn build_insert(&mut self, e: &EntityInspector) -> String {
        self.param_index = 0;
        let insert_cols: Vec<String> = e
            .fields
            .iter()
            .filter(|f| !(f.is_primary_key && f.is_auto_increment))
            .map(|f| self.dialect.quote_ident(&f.column_name))
            .collect();
        let all_cols: Vec<String> = e
            .fields
            .iter()
            .map(|f| self.dialect.quote_ident(&f.column_name))
            .collect();
        let placeholders: Vec<String> = insert_cols
            .iter()
            .map(|_| self.next_placeholder())
            .collect();
        let table = self.dialect.quote_ident(&e.table_name);

        let mut sql = format!(
            "INSERT INTO {table} ({}) VALUES ({})",
            insert_cols.join(", "),
            placeholders.join(", ")
        );
        if matches!(self.dialect, SqlDialect::Sqlite | SqlDialect::Postgres) {
            sql.push_str(&format!(" RETURNING {}", all_cols.join(", ")));
        }
        sql
    }

    /// Full upsert (all columns, including `id`).
    pub fn build_insert_or_update(&mut self, e: &EntityInspector) -> String {
        self.param_index = 0;
        let cols: Vec<String> = e
            .fields
            .iter()
            .map(|f| self.dialect.quote_ident(&f.column_name))
            .collect();
        let placeholders: Vec<String> = cols.iter().map(|_| self.next_placeholder()).collect();
        let id_col = self.dialect.quote_ident(&e.id_field.column_name);
        let updatable: Vec<String> = e
            .fields
            .iter()
            .filter(|f| f.column_name != e.id_field.column_name)
            .map(|f| self.dialect.quote_ident(&f.column_name))
            .collect();
        let table = self.dialect.quote_ident(&e.table_name);

        let mut sql = format!(
            "INSERT INTO {table} ({}) VALUES ({})",
            cols.join(", "),
            placeholders.join(", ")
        );
        match self.dialect {
            SqlDialect::Postgres | SqlDialect::Sqlite => {
                if updatable.is_empty() {
                    sql.push_str(&format!(" ON CONFLICT ({id_col}) DO NOTHING"));
                } else {
                    let set: Vec<String> = updatable
                        .iter()
                        .map(|c| format!("{c} = excluded.{c}"))
                        .collect();
                    sql.push_str(&format!(
                        " ON CONFLICT ({id_col}) DO UPDATE SET {}",
                        set.join(", ")
                    ));
                }
            }
            SqlDialect::Mysql => {
                let set: Vec<String> = if updatable.is_empty() {
                    vec![format!("{id_col} = {id_col}")]
                } else {
                    updatable
                        .iter()
                        .map(|c| format!("{c} = VALUES({c})"))
                        .collect()
                };
                sql.push_str(&format!(" ON DUPLICATE KEY UPDATE {}", set.join(", ")));
            }
        }
        sql
    }

    /// Rewrites `?` placeholders in a raw SQL query for the target dialect (`$1, $2...` for Postgres).
    pub fn rewrite_placeholders(&mut self, sql: &str) -> String {
        self.param_index = 0;
        if self.dialect != SqlDialect::Postgres {
            return sql.to_string();
        }
        let mut out = String::with_capacity(sql.len() + 8);
        let mut in_quote = false;
        for ch in sql.chars() {
            match ch {
                '\'' => {
                    in_quote = !in_quote;
                    out.push(ch);
                }
                '?' if !in_quote => out.push_str(&self.next_placeholder()),
                _ => out.push(ch),
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::MethodDslLexer;
    use syn::parse_quote;

    #[test]
    fn select_with_sqlite_and_postgres_placeholders() {
        let ast = MethodDslLexer::parse(
            "find_by_name_and_age_between_or_email_like_order_by_age_desc_name_asc",
        )
        .unwrap();

        let sqlite = SqlDialectBuilder::new(SqlDialect::Sqlite)
            .build_select("users", "\"id\", \"name\", \"age\"", &ast)
            .unwrap();
        assert_eq!(
            sqlite,
            "SELECT \"id\", \"name\", \"age\" FROM \"users\" WHERE \"name\" = ? AND \"age\" BETWEEN ? AND ? OR \"email\" LIKE ? ORDER BY \"age\" DESC, \"name\" ASC"
        );

        let pg = SqlDialectBuilder::new(SqlDialect::Postgres)
            .build_select("users", "\"id\", \"name\"", &ast)
            .unwrap();
        assert_eq!(
            pg,
            "SELECT \"id\", \"name\" FROM \"users\" WHERE \"name\" = $1 AND \"age\" BETWEEN $2 AND $3 OR \"email\" LIKE $4 ORDER BY \"age\" DESC, \"name\" ASC"
        );
    }

    #[test]
    fn find_first_count_delete_and_null_operators() {
        let first = MethodDslLexer::parse("find_first_by_deleted_at_is_null").unwrap();
        assert_eq!(
            SqlDialectBuilder::new(SqlDialect::Sqlite)
                .build_select("users", "\"id\"", &first)
                .unwrap(),
            "SELECT \"id\" FROM \"users\" WHERE \"deleted_at\" IS NULL LIMIT 1"
        );

        let count = MethodDslLexer::parse("count_by_bio_is_not_null_and_age_gt").unwrap();
        assert_eq!(
            SqlDialectBuilder::new(SqlDialect::Postgres)
                .build_count("users", &count)
                .unwrap(),
            "SELECT COUNT(*) FROM \"users\" WHERE \"bio\" IS NOT NULL AND \"age\" > $1"
        );

        let del = MethodDslLexer::parse("delete_by_status_neq_and_age_lte").unwrap();
        assert_eq!(
            SqlDialectBuilder::new(SqlDialect::Mysql)
                .build_delete("users", &del)
                .unwrap(),
            "DELETE FROM `users` WHERE `status` <> ? AND `age` <= ?"
        );
    }

    #[test]
    fn modifiers_distinct_top_n_ignore_case_and_patterns() {
        let distinct = MethodDslLexer::parse("find_distinct_by_email_ignore_case").unwrap();
        assert_eq!(
            SqlDialectBuilder::new(SqlDialect::Sqlite)
                .build_select("users", "\"id\", \"email\"", &distinct)
                .unwrap(),
            "SELECT DISTINCT \"id\", \"email\" FROM \"users\" WHERE LOWER(\"email\") = LOWER(?)"
        );

        let top =
            MethodDslLexer::parse("find_top_3_by_name_starts_with_and_bio_containing").unwrap();
        assert_eq!(
            SqlDialectBuilder::new(SqlDialect::Postgres)
                .build_select("users", "\"id\"", &top)
                .unwrap(),
            "SELECT \"id\" FROM \"users\" WHERE \"name\" LIKE $1 AND \"bio\" LIKE $2 LIMIT 3"
        );
    }

    #[test]
    fn in_operator_returns_error_in_static_builder() {
        let ast = MethodDslLexer::parse("find_by_id_in").unwrap();
        let err = SqlDialectBuilder::new(SqlDialect::Sqlite).build_select("users", "\"id\"", &ast);
        assert!(err.is_err());
    }

    #[test]
    fn insert_sql_for_auto_increment_entity() {
        let input: syn::DeriveInput = parse_quote! {
            #[entity(table = "orders")]
            struct Order {
                #[id]
                #[auto_increment]
                id: i64,
                total: i64,
            }
        };
        let meta = EntityInspector::parse(&input).unwrap();

        assert_eq!(
            SqlDialectBuilder::new(SqlDialect::Sqlite).build_insert(&meta),
            "INSERT INTO \"orders\" (\"total\") VALUES (?) RETURNING \"id\", \"total\""
        );
        assert_eq!(
            SqlDialectBuilder::new(SqlDialect::Postgres).build_insert(&meta),
            "INSERT INTO \"orders\" (\"total\") VALUES ($1) RETURNING \"id\", \"total\""
        );
        assert_eq!(
            SqlDialectBuilder::new(SqlDialect::Mysql).build_insert(&meta),
            "INSERT INTO `orders` (`total`) VALUES (?)"
        );
    }

    #[test]
    fn upsert_sql_per_dialect() {
        let input: syn::DeriveInput = parse_quote! {
            #[entity(table = "users")]
            struct User {
                #[id]
                id: i64,
                name: String,
                age: i64,
            }
        };
        let meta = EntityInspector::parse(&input).unwrap();

        assert_eq!(
            SqlDialectBuilder::new(SqlDialect::Sqlite).build_insert_or_update(&meta),
            "INSERT INTO \"users\" (\"id\", \"name\", \"age\") VALUES (?, ?, ?) ON CONFLICT (\"id\") DO UPDATE SET \"name\" = excluded.\"name\", \"age\" = excluded.\"age\""
        );
        assert_eq!(
            SqlDialectBuilder::new(SqlDialect::Postgres).build_insert_or_update(&meta),
            "INSERT INTO \"users\" (\"id\", \"name\", \"age\") VALUES ($1, $2, $3) ON CONFLICT (\"id\") DO UPDATE SET \"name\" = excluded.\"name\", \"age\" = excluded.\"age\""
        );
        assert_eq!(
            SqlDialectBuilder::new(SqlDialect::Mysql).build_insert_or_update(&meta),
            "INSERT INTO `users` (`id`, `name`, `age`) VALUES (?, ?, ?) ON DUPLICATE KEY UPDATE `name` = VALUES(`name`), `age` = VALUES(`age`)"
        );
    }

    #[test]
    fn upsert_sql_with_id_only_entity() {
        let input: syn::DeriveInput = parse_quote! {
            struct Tag {
                #[id]
                id: i64,
            }
        };
        let meta = EntityInspector::parse(&input).unwrap();

        assert_eq!(
            SqlDialectBuilder::new(SqlDialect::Sqlite).build_insert_or_update(&meta),
            "INSERT INTO \"tags\" (\"id\") VALUES (?) ON CONFLICT (\"id\") DO NOTHING"
        );
        assert_eq!(
            SqlDialectBuilder::new(SqlDialect::Mysql).build_insert_or_update(&meta),
            "INSERT INTO `tags` (`id`) VALUES (?) ON DUPLICATE KEY UPDATE `id` = `id`"
        );
    }

    #[test]
    fn rewrite_placeholders_for_postgres_respects_quotes() {
        let mut pg = SqlDialectBuilder::new(SqlDialect::Postgres);
        assert_eq!(
            pg.rewrite_placeholders(
                "SELECT * FROM users WHERE note = '?' AND age > ? AND name = ?"
            ),
            "SELECT * FROM users WHERE note = '?' AND age > $1 AND name = $2"
        );

        let mut sqlite = SqlDialectBuilder::new(SqlDialect::Sqlite);
        assert_eq!(
            sqlite.rewrite_placeholders("SELECT * FROM users WHERE age > ?"),
            "SELECT * FROM users WHERE age > ?"
        );
    }
}
