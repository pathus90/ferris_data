# ferris_data

A repository layer for Rust built on [`sqlx`](https://github.com/launchbadge/sqlx).

Annotate structs with `#[derive(Entity)]` and declare repository traits with `#[repository(...)]`. At compile time, the macros generate a `<TraitName>Impl` struct with CRUD methods, pagination, sorting, custom SQL queries, and queries derived from method names, saving you from writing routine database queries by hand.

## Features

- Every `#[repository]` trait extends `PagingAndSortingRepository` and `CrudRepository`, providing `save` (upsert), `find_by_id`, `exists_by_id`, `find_all`, `count`, `delete_by_id`, and `find_all_paged`.
- Method names such as `find_by_age_gte_order_by_name_desc` or `delete_by_name_and_age_lt` are parsed into SQL during compilation.
- Column names in DSL methods and `order_by` clauses are verified against `EntityMetadata::COLUMNS` with `const` assertions, and argument counts are checked against the query arity.
- `#[query("...")]` accepts raw SQL when the DSL doesn't fit, and rewrites `?` placeholders to `$1, $2, ...` for PostgreSQL.
- Supports SQLite (default), PostgreSQL, and MySQL via Cargo features.

## Workspace layout

| Crate | Description |
| --- | --- |
| `ferris_data` | Facade crate re-exporting `ferris_data_core`, the procedural macros, and `sqlx`. Exposes `sqlite` (default), `postgres`, and `mysql` features. |
| `ferris_data_core` | Runtime traits (`EntityMetadata`, `BindFields`, `Repository`, `CrudRepository`, `PagingAndSortingRepository`), pagination types (`Pageable`, `Page`, `Sort`, `Direction`), `SqlDialect`, and `FerrisError`. |
| `ferris_data_macros` | Procedural macros: `#[derive(Entity)]`, `#[repository(...)]`, and `#[query("...")]`. |

## Quick start

Add `ferris_data` to `Cargo.toml` (SQLite is enabled by default; switch features for PostgreSQL or MySQL):

```toml
[dependencies]
ferris_data = { path = "ferris_data" }
# For PostgreSQL:
# ferris_data = { path = "ferris_data", default-features = false, features = ["postgres"] }
# For MySQL:
# ferris_data = { path = "ferris_data", default-features = false, features = ["mysql"] }
```

Define an entity and a repository trait:

```rust
use ferris_data::{
    repository, CrudRepository, Entity, FerrisError, Pageable, PagingAndSortingRepository, Sort,
};
use sqlx::{sqlite::SqlitePoolOptions, FromRow};

#[derive(Debug, Clone, FromRow, Entity)]
#[entity(table = "users")]
struct User {
    #[id]
    id: i64,
    name: String,
    email: String,
    age: i64,
}

#[repository(entity = User, id = i64, dialect = "sqlite")]
trait UserRepository {
    async fn find_by_email(&self, email: &str) -> Result<Vec<User>, FerrisError>;
    async fn find_first_by_name(&self, name: &str) -> Result<Option<User>, FerrisError>;
    async fn find_by_age_gte_order_by_name_desc(&self, age: i64) -> Result<Vec<User>, FerrisError>;
    async fn count_by_age_between(&self, min: i64, max: i64) -> Result<i64, FerrisError>;
    async fn exists_by_email(&self, email: &str) -> Result<bool, FerrisError>;
    async fn delete_by_name_and_age_lt(&self, name: &str, age: i64) -> Result<u64, FerrisError>;

    #[query("SELECT * FROM users WHERE age > ? ORDER BY age")]
    async fn older_than(&self, age: i64) -> Result<Vec<User>, FerrisError>;
}

#[tokio::main]
async fn main() -> Result<(), FerrisError> {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await?;

    sqlx::query(
        "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT NOT NULL, email TEXT NOT NULL, age INTEGER NOT NULL)",
    )
    .execute(&pool)
    .await?;

    let repo = UserRepositoryImpl::new(pool);

    // Upsert (insert or update on primary key conflict)
    repo.save(&User {
        id: 1,
        name: "Alice".into(),
        email: "alice@example.com".into(),
        age: 34,
    })
    .await?;

    // Derived query
    let matches = repo.find_by_email("alice@example.com").await?;

    // Pagination & sorting (0-based page index)
    let page = repo
        .find_all_paged(Pageable::of(0, 10).with_sort(Sort::desc("age")))
        .await?;

    println!("found {} match(es), {} total row(s)", matches.len(), page.total_elements);
    Ok(())
}
```

## Entity mapping

`#[derive(Entity)]` implements `EntityMetadata` and `BindFields<DB>` for each enabled database feature. Entities also need `sqlx::FromRow` and `Clone` (used by `save`).

| Attribute | Target | Description |
| --- | --- | --- |
| `#[entity(table = "...")]` | Struct | SQL table name. Defaults to `<snake_case_struct_name>s`. |
| `#[id]` | Field | Primary key column. If omitted, a field named `id` is used. Composite primary keys are not supported. |
| `#[column(name = "...")]` | Field | Custom SQL column name. Defaults to the field name. |
| `#[auto_increment]` | Field | Parsed and reserved for future auto-increment insert support. |

## Built-in repository methods

`#[repository(entity = ..., id = ..., dialect = "...")]` accepts `"sqlite"`, `"postgres"`, or `"mysql"` (default: `"sqlite"`). It generates `<TraitName>Impl` with `new(pool)` and `pool(&self)`, and implements:

- `CrudRepository<T, ID>`
  - `save(&self, entity: &T) -> Result<T, FerrisError>` (upsert via `ON CONFLICT DO UPDATE` on SQLite/PostgreSQL, or `ON DUPLICATE KEY UPDATE` on MySQL)
  - `find_by_id(&self, id: ID) -> Result<Option<T>, FerrisError>`
  - `exists_by_id(&self, id: ID) -> Result<bool, FerrisError>`
  - `find_all(&self) -> Result<Vec<T>, FerrisError>`
  - `count(&self) -> Result<i64, FerrisError>`
  - `delete_by_id(&self, id: ID) -> Result<bool, FerrisError>`
- `PagingAndSortingRepository<T, ID>`
  - `find_all_paged(&self, pageable: Pageable) -> Result<Page<T>, FerrisError>` (checks sort fields against `EntityMetadata::COLUMNS` at runtime before interpolating them into `ORDER BY`)

## Method-name query DSL

Repository methods without `#[query(...)]` must be `async fn` taking `&self`. Names follow this grammar:

```text
<prefix>_<column>[_<op>][_and_|_or_<column>[_<op>]...][_order_by_<column>[_asc|_desc]...]
```

### Prefixes

| Prefix | SQL / Behavior | Expected return type |
| --- | --- | --- |
| `find_by_` | `SELECT * FROM <table> WHERE ...` | `Result<Vec<T>, FerrisError>` |
| `find_first_by_` | `SELECT * FROM <table> WHERE ... LIMIT 1` | `Result<Option<T>, FerrisError>` |
| `count_by_` | `SELECT COUNT(*) FROM <table> WHERE ...` | `Result<i64, FerrisError>` |
| `exists_by_` | `SELECT COUNT(*) FROM <table> WHERE ...` (`> 0`) | `Result<bool, FerrisError>` |
| `delete_by_` | `DELETE FROM <table> WHERE ...` | `Result<u64, FerrisError>` |

### Comparison operators

| Suffix | SQL | Method parameters |
| --- | --- | --- |
| *(none)* / `_eq` | `=` | 1 |
| `_not` / `_neq` | `<>` | 1 |
| `_like` | `LIKE` | 1 |
| `_gt` | `>` | 1 |
| `_gte` | `>=` | 1 |
| `_lt` | `<` | 1 |
| `_lte` | `<=` | 1 |
| `_between` | `BETWEEN ? AND ?` | 2 |
| `_is_null` | `IS NULL` | 0 |
| `_is_not_null` | `IS NOT NULL` | 0 |

### Combinators and ordering

- Logical combinators: `_and_`, `_or_`
- Sorting: `_order_by_<column>[_asc|_desc]` (defaults to `ASC`; multiple columns supported)

### Known limitations

- `_in` is recognized by the lexer, but the SQL builder does not support it yet.
- Column names in DSL methods cannot contain standalone DSL keywords as `_`-separated segments (`and`, `or`, `not`, `gt`, `like`, `in`, etc.).

## Custom queries

Put `#[query("...")]` on any repository method to write raw SQL. When targeting PostgreSQL, `?` placeholders are rewritten to `$1, $2, ...`.

The macro picks the `sqlx` call from the return type:

- `Result<Vec<T>, FerrisError>` → `query_as` + `fetch_all`
- `Result<Option<T>, FerrisError>` → `query_as` + `fetch_optional`
- `Result<u64, FerrisError>` → `execute` + `rows_affected()`
- `Result<Scalar, FerrisError>` → `query_scalar` + `fetch_one`

## Running the example and tests

```bash
cargo run --example users -p ferris_data
cargo test --workspace
```

## Documentation

- [Docs index](docs/README.md)
- [Architecture & pipelines](docs/architecture.md) — crate graph, macro expansion flow, and runtime sequence diagrams
- [UML class diagrams](docs/uml.md) — runtime traits/types, macro compiler internals, and generated code relationships

## Requirements and license

- Rust ≥ 1.80 recommended (`sqlx` 0.8, Rust edition 2021).
- MIT License.
