# Changelog

All notable changes to `ferris_data` are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.2.0] - 2026-12-18

### Added

- **Live Multi-DBMS CI:** End-to-end integration test suites for PostgreSQL 16 (`tests/repository_postgres.rs`) and MySQL 8 (`tests/repository_mysql.rs`) running against Docker service containers in GitHub Actions CI.
- **Axum + PostgreSQL Example:** Realistic REST API example (`ferris_data/examples/axum_postgres.rs`) demonstrating `PgPool`, `Tx<Postgres>`, `#[auto_increment]` inserts, derived queries, and `#[query]` + `Pageable` pagination.
- **`crates.io` & `docs.rs` Readiness:** Complete package metadata (`rust-version = "1.80"`, keywords, categories, versioned workspace path dependencies, `[package.metadata.docs.rs]`) and crate-level rustdoc verified with `RUSTDOCFLAGS="-D warnings"`.
- **Community Launch Kit:** Announcement drafts for `r/rust` (`docs/launch/reddit-rust.md`) and *This Week in Rust* (`docs/launch/twir.md`).

## [0.1.0] - 2026-12-18

### Added

- **Workspace & Core Traits:** `ferris_data`, `ferris_data_core`, and `ferris_data_macros` built on `sqlx 0.8` with `sqlite` (default), `postgres`, and `mysql` Cargo features.
- **Entity Mapping:** `#[derive(Entity)]` with `#[entity(table = "...")]`, `#[id]`, `#[column(name = "...")]`, and `#[auto_increment]`.
- **CRUD & Batch Operations:** `save` (upsert), `insert` (returning database-generated primary keys), `save_all`, `find_by_id`, `exists_by_id`, `find_all`, `count`, `delete_by_id`, and `delete_all_by_id`.
- **Transactions:** `Tx<DB>` (`begin`, `commit`, `rollback`) and `DbExecutor<DB>` allowing one or more repositories (`from_tx(&tx)`) to share a single atomic transaction.
- **Pagination & Sorting:** `PagingAndSortingRepository::find_all_paged` plus trailing `Pageable` support on both derived `find_by_*` methods and custom `#[query("...")]` methods, with runtime sort-column allowlisting against `EntityMetadata::COLUMNS`.
- **Method-Name Query DSL:** `find_by_`, `find_first_by_`, `find_top_<n>_by_`, `find_distinct_by_`, `count_by_`, `exists_by_`, `delete_by_`, logical combinators `_and_`/`_or_`, multi-column `_order_by_`, and operators `eq`, `not`/`neq`, `like`, `ignore_case`, `starts_with`, `ends_with`, `containing`, `gt`, `gte`, `lt`, `lte`, `in` (with empty-slice safety), `between`, `is_null`, and `is_not_null`.
- **SQL Safety & Diagnostics:** Dialect-aware identifier quoting (`"ident"` / `` `ident` ``), explicit column projections, compile-time column and arity checks (`Column 'x' does not exist on entity 'User'`), dynamic crate path resolution (`proc-macro-crate`), and English error messages.
- **Testing & CI:** Unit tests, SQLite integration tests, `trybuild` compile-fail diagnostic suite, GitHub Actions CI, and architecture/UML documentation in `docs/`.
