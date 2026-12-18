# r/rust Launch Post Draft

## Suggested Title

`ferris_data 0.1 — compile-time repository layer on top of sqlx (CRUD, transactions, derived queries, and #[query] + Pageable)`

## Body

Hi r/rust,

I've been building [`ferris_data`](https://github.com/pathus90/ferris_data), a small proc-macro crate built directly on top of `sqlx 0.8` for projects that want to keep `sqlx` without adopting a full ORM, while cutting out repetitive CRUD, pagination, and filter boilerplate.

### Before (raw `sqlx`, ~45 lines) vs. After (`ferris_data`, 6 lines)

With `ferris_data`, you annotate your struct with `#[derive(Entity)]` and declare a repository trait:

```rust
#[repository(entity = User, id = i64, dialect = "postgres")]
trait UserRepository {
    async fn find_by_email_ignore_case(&self, email: &str) -> Result<Vec<User>, FerrisError>;
    async fn find_by_age_gte(&self, age: i64, page: Pageable) -> Result<Page<User>, FerrisError>;

    #[query("SELECT id, name, email, age FROM users WHERE age >= ?")]
    async fn adults_paged(&self, min_age: i64, page: Pageable) -> Result<Page<User>, FerrisError>;
}
```

At compile time, `#[repository]` generates `UserRepositoryImpl` with:
- `CrudRepository`: `save` (upsert), `insert` (`#[auto_increment]` with `RETURNING` / `LAST_INSERT_ID()`), `save_all`, `find_by_id`, `exists_by_id`, `find_all`, `count`, `delete_by_id`, `delete_all_by_id`
- `PagingAndSortingRepository`: `find_all_paged` with runtime sort-column allowlisting against `EntityMetadata::COLUMNS`
- Transactions via `Tx::begin(&pool)` + `UserRepositoryImpl::from_tx(&tx)` (shareable across multiple repositories)
- Dialect-quoted identifiers and explicit column projections across SQLite, PostgreSQL, and MySQL

### Compile-time diagnostics

Mistype a column name in a derived method (e.g. `find_by_emal`), and compilation stops with:

```text
error[E0080]: evaluation panicked: Column 'emal' does not exist on entity 'User' (method 'find_by_emal')
```

### Escape hatch with automatic pagination

When a query gets complex (joins, CTEs, custom filters), `#[query("...")]` lets you write raw SQL (with automatic `?` → `$1, $2, ...` rewriting for Postgres) and still opt into `Pageable` → `Result<Page<T>, FerrisError>` pagination.

### Explicit non-goals

- No migration runner (use `sqlx::migrate!`).
- No ORM relation graph / lazy loading (write a `#[query]` join).

### Links

- GitHub: https://github.com/pathus90/ferris_data
- Axum + PostgreSQL example: https://github.com/pathus90/ferris_data/blob/main/ferris_data/examples/axum_postgres.rs
- crates.io: https://crates.io/crates/ferris_data *(verify live link after publishing)*
- docs.rs: https://docs.rs/ferris_data *(verify live link after publishing)*

Feedback, edge cases, and criticism are very welcome!

## Pre-Post Checklist

- [ ] CI green on SQLite, PostgreSQL 16, and MySQL 8
- [ ] Published `ferris_data_core`, `ferris_data_macros`, and `ferris_data` to `crates.io`
- [ ] Confirmed `docs.rs/ferris_data` rendered cleanly
