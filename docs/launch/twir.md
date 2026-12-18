# This Week in Rust Submission Draft

## Entry (for "Updates from the Rust Community" → "Project/Tooling Updates")

```markdown
* [ferris_data 0.1 — compile-time repository layer for Rust built on sqlx](https://github.com/pathus90/ferris_data)
```

## Short Description (if nominating for Crate of the Week)

> `ferris_data` is a lightweight compile-time repository layer on top of `sqlx` (SQLite, PostgreSQL, MySQL). Annotate structs with `#[derive(Entity)]` and traits with `#[repository(...)]` to generate CRUD, `#[auto_increment]` inserts, shared `Tx<DB>` transactions, compile-time checked derived queries, and `#[query("...")]` raw SQL with automatic `Pageable` pagination.

## How to Submit

1. Fork https://github.com/rust-lang/this-week-in-rust
2. Open the current draft file under `draft/YYYY-MM-DD-this-week-in-rust.md`
3. Add the bullet under `### Project/Tooling Updates`
4. Open a PR once `ferris_data` is live on `crates.io` and CI is green
