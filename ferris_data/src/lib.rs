//! Compile-time repository layer for Rust built on [`sqlx`].
//!
//! Annotate structs with [`Entity`] and declare repository traits with [`repository`].
//! At compile time, `ferris_data` generates a `<TraitName>Impl` struct implementing
//! [`CrudRepository`], [`PagingAndSortingRepository`], transaction support via [`Tx`],
//! custom SQL via [`query`], and queries derived from method names.
//!
//! # Features
//!
//! - `sqlite` *(enabled by default)* — SQLite backend
//! - `postgres` — PostgreSQL backend (`$1, $2, ...` placeholders, `RETURNING`)
//! - `mysql` — MySQL / MariaDB backend (`` `ident` `` quoting, `ON DUPLICATE KEY UPDATE`)
//!
//! # Quick Start
//!
//! ```rust,no_run
//! use ferris_data::{
//!     repository, CrudRepository, Entity, FerrisError, Page, Pageable, Sort, Tx,
//! };
//! use sqlx::{sqlite::SqlitePoolOptions, FromRow};
//!
//! #[derive(Debug, Clone, FromRow, Entity)]
//! #[entity(table = "users")]
//! struct User {
//!     #[id]
//!     #[auto_increment]
//!     id: i64,
//!     name: String,
//!     email: String,
//!     age: i64,
//! }
//!
//! #[repository(entity = User, id = i64, dialect = "sqlite")]
//! trait UserRepository {
//!     async fn find_by_email_ignore_case(&self, email: &str) -> Result<Vec<User>, FerrisError>;
//!     async fn find_by_age_gte(&self, age: i64, page: Pageable) -> Result<Page<User>, FerrisError>;
//!
//!     #[query("SELECT id, name, email, age FROM users WHERE age >= ?")]
//!     async fn adults_paged(&self, min_age: i64, page: Pageable) -> Result<Page<User>, FerrisError>;
//! }
//!
//! # async fn demo() -> Result<(), FerrisError> {
//! let pool = SqlitePoolOptions::new().connect("sqlite::memory:").await?;
//! let repo = UserRepositoryImpl::new(pool.clone());
//!
//! let created = repo
//!     .insert(&User { id: 0, name: "Alice".into(), email: "alice@ex.com".into(), age: 30 })
//!     .await?;
//!
//! let page = repo
//!     .adults_paged(18, Pageable::of(0, 20).with_sort(Sort::desc("age")))
//!     .await?;
//!
//! // Transactions shared across repositories
//! let tx = Tx::begin(&pool).await?;
//! let tx_repo = UserRepositoryImpl::from_tx(&tx);
//! tx_repo.delete_by_id(created.id).await?;
//! tx.commit().await?;
//! # let _ = page;
//! # Ok(())
//! # }
//! ```

pub use ferris_data_core::*;
pub use ferris_data_macros::{query, repository, Entity};
pub use sqlx;
