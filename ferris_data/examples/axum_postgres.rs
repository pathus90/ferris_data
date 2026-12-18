//! Realistic Axum + PostgreSQL REST API example using `ferris_data`.
//!
//! Run with:
//! ```bash
//! DATABASE_URL=postgres://ferris:secret@localhost:5432/ferris_test \
//!   cargo run --example axum_postgres -p ferris_data --no-default-features --features postgres
//! ```

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use ferris_data::{repository, CrudRepository, Entity, FerrisError, Page, Pageable, Sort, Tx};
use serde::{Deserialize, Serialize};
use sqlx::{postgres::PgPoolOptions, FromRow, PgPool};

#[derive(Debug, Clone, Serialize, Deserialize, FromRow, Entity)]
#[entity(table = "users")]
struct User {
    #[id]
    #[auto_increment]
    id: i64,
    name: String,
    email: String,
    age: i64,
}

#[repository(entity = User, id = i64, dialect = "postgres")]
trait UserRepository {
    async fn find_by_email_ignore_case(&self, email: &str) -> Result<Vec<User>, FerrisError>;

    #[query("SELECT id, name, email, age FROM users WHERE age >= ?")]
    async fn adults_paged(&self, min_age: i64, page: Pageable) -> Result<Page<User>, FerrisError>;
}

#[derive(Clone)]
struct AppState {
    pool: PgPool,
    users: UserRepositoryImpl,
}

impl Clone for UserRepositoryImpl {
    fn clone(&self) -> Self {
        Self::new(self.pool().expect("pool-backed repository").clone())
    }
}

#[derive(Deserialize)]
struct CreateUserRequest {
    name: String,
    email: String,
    age: i64,
}

#[derive(Deserialize)]
struct PageParams {
    page: Option<u32>,
    size: Option<u32>,
    min_age: Option<i64>,
    sort_by: Option<String>,
}

#[derive(Serialize)]
struct PageResponse<T> {
    content: Vec<T>,
    total_elements: i64,
    total_pages: u32,
    page: u32,
    size: u32,
}

impl<T> From<Page<T>> for PageResponse<T> {
    fn from(p: Page<T>) -> Self {
        Self {
            content: p.content,
            total_elements: p.total_elements,
            total_pages: p.total_pages,
            page: p.page,
            size: p.size,
        }
    }
}

async fn create_user(
    State(state): State<AppState>,
    Json(payload): Json<CreateUserRequest>,
) -> Result<(StatusCode, Json<User>), (StatusCode, String)> {
    let tx = Tx::begin(&state.pool).await.map_err(internal_err)?;
    let tx_repo = UserRepositoryImpl::from_tx(&tx);

    let existing = tx_repo
        .find_by_email_ignore_case(&payload.email)
        .await
        .map_err(internal_err)?;
    if !existing.is_empty() {
        tx.rollback().await.map_err(internal_err)?;
        return Err((StatusCode::CONFLICT, "email already registered".into()));
    }

    let created = tx_repo
        .insert(&User {
            id: 0,
            name: payload.name,
            email: payload.email,
            age: payload.age,
        })
        .await
        .map_err(internal_err)?;
    tx.commit().await.map_err(internal_err)?;

    Ok((StatusCode::CREATED, Json(created)))
}

async fn get_user(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<User>, (StatusCode, String)> {
    state
        .users
        .find_by_id(id)
        .await
        .map_err(internal_err)?
        .map(Json)
        .ok_or_else(|| (StatusCode::NOT_FOUND, "user not found".into()))
}

async fn list_adults(
    State(state): State<AppState>,
    Query(q): Query<PageParams>,
) -> Result<Json<PageResponse<User>>, (StatusCode, String)> {
    let mut pageable = Pageable::of(q.page.unwrap_or(0), q.size.unwrap_or(20));
    if let Some(col) = q.sort_by {
        pageable = pageable.with_sort(Sort::desc(col));
    }

    let page = state
        .users
        .adults_paged(q.min_age.unwrap_or(18), pageable)
        .await
        .map_err(|e| match e {
            FerrisError::QueryParseError(msg) => (StatusCode::BAD_REQUEST, msg),
            other => internal_err(other),
        })?;

    Ok(Json(page.into()))
}

fn internal_err(e: FerrisError) -> (StatusCode, String) {
    (StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let url = std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgres://ferris:secret@127.0.0.1:5432/ferris_test".into());
    let pool = PgPoolOptions::new()
        .max_connections(10)
        .connect(&url)
        .await?;

    let state = AppState {
        users: UserRepositoryImpl::new(pool.clone()),
        pool,
    };

    let app = Router::new()
        .route("/users", post(create_user).get(list_adults))
        .route("/users/{id}", get(get_user))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000").await?;
    println!("Listening on http://{}", listener.local_addr()?);
    axum::serve(listener, app).await?;
    Ok(())
}
