#![cfg(feature = "postgres")]

use ferris_data::{
    repository, CrudRepository, Entity, FerrisError, Page, Pageable, PagingAndSortingRepository,
    Sort, Tx,
};
use sqlx::{postgres::PgPoolOptions, FromRow};

#[derive(Debug, Clone, PartialEq, Eq, FromRow, Entity)]
#[entity(table = "pg_users")]
struct PgUser {
    #[id]
    id: i64,
    name: String,
    email: String,
    age: i64,
}

#[repository(entity = PgUser, id = i64, dialect = "postgres")]
trait PgUserRepository {
    async fn find_by_email_ignore_case(&self, email: &str) -> Result<Vec<PgUser>, FerrisError>;
    async fn find_by_id_in(&self, ids: &[i64]) -> Result<Vec<PgUser>, FerrisError>;
    async fn find_top_2_by_age_gte_order_by_age_desc(
        &self,
        age: i64,
    ) -> Result<Vec<PgUser>, FerrisError>;
    async fn find_by_age_gte(
        &self,
        min_age: i64,
        pageable: Pageable,
    ) -> Result<Page<PgUser>, FerrisError>;

    #[query("SELECT id, name, email, age FROM pg_users WHERE age >= ?")]
    async fn custom_adults_paged(
        &self,
        min_age: i64,
        pageable: Pageable,
    ) -> Result<Page<PgUser>, FerrisError>;
}

#[derive(Debug, Clone, PartialEq, Eq, FromRow, Entity)]
#[entity(table = "order")]
struct PgOrder {
    #[id]
    #[auto_increment]
    id: i64,
    #[column(name = "group")]
    #[sqlx(rename = "group")]
    group_name: String,
}

#[repository(entity = PgOrder, id = i64, dialect = "postgres")]
trait PgOrderRepository {
    async fn find_by_group(&self, group: &str) -> Result<Vec<PgOrder>, FerrisError>;
}

#[tokio::test]
async fn postgres_end_to_end() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        eprintln!("skipping postgres integration test: DATABASE_URL is not set");
        return;
    };

    let pool = PgPoolOptions::new()
        .max_connections(5)
        .connect(&url)
        .await
        .unwrap();

    sqlx::query("DROP TABLE IF EXISTS \"order\", pg_users")
        .execute(&pool)
        .await
        .unwrap();

    sqlx::query(
        "CREATE TABLE pg_users (
            id BIGINT PRIMARY KEY,
            name TEXT NOT NULL,
            email TEXT NOT NULL,
            age BIGINT NOT NULL
        )",
    )
    .execute(&pool)
    .await
    .unwrap();

    sqlx::query(
        "CREATE TABLE \"order\" (
            \"id\" BIGSERIAL PRIMARY KEY,
            \"group\" TEXT NOT NULL
        )",
    )
    .execute(&pool)
    .await
    .unwrap();

    let repo = PgUserRepositoryImpl::new(pool.clone());

    // Batch save + upsert
    let seed = [
        PgUser {
            id: 1,
            name: "Alice".into(),
            email: "alice@ex.com".into(),
            age: 30,
        },
        PgUser {
            id: 2,
            name: "Bob".into(),
            email: "bob@ex.com".into(),
            age: 25,
        },
        PgUser {
            id: 3,
            name: "Charlie".into(),
            email: "charlie@ex.com".into(),
            age: 40,
        },
    ];
    repo.save_all(&seed).await.unwrap();
    repo.save(&PgUser {
        id: 1,
        name: "Alice".into(),
        email: "alice@new.com".into(),
        age: 31,
    })
    .await
    .unwrap();
    assert_eq!(repo.count().await.unwrap(), 3);
    assert_eq!(repo.find_by_id(1).await.unwrap().unwrap().age, 31);

    // DSL queries: ignore_case, IN (with $1, $2), top_n, paginated derived, paginated custom #[query]
    assert_eq!(
        repo.find_by_email_ignore_case("ALICE@NEW.COM")
            .await
            .unwrap()
            .len(),
        1
    );
    assert_eq!(repo.find_by_id_in(&[]).await.unwrap(), vec![]);
    assert_eq!(repo.find_by_id_in(&[1, 3]).await.unwrap().len(), 2);

    let top2 = repo
        .find_top_2_by_age_gte_order_by_age_desc(25)
        .await
        .unwrap();
    assert_eq!(top2.len(), 2);
    assert_eq!(top2[0].name, "Charlie");

    let page = repo
        .find_by_age_gte(30, Pageable::of(0, 1).with_sort(Sort::desc("age")))
        .await
        .unwrap();
    assert_eq!(page.total_elements, 2);
    assert_eq!(page.total_pages, 2);
    assert_eq!(page.content[0].name, "Charlie");

    let custom_page = repo
        .custom_adults_paged(30, Pageable::of(0, 2).with_sort(Sort::asc("age")))
        .await
        .unwrap();
    assert_eq!(custom_page.total_elements, 2);
    assert_eq!(custom_page.content[0].name, "Alice");

    // Auto-increment insert with RETURNING + reserved identifiers
    let orders = PgOrderRepositoryImpl::new(pool.clone());
    let o1 = orders
        .insert(&PgOrder {
            id: 0,
            group_name: "vip".into(),
        })
        .await
        .unwrap();
    let o2 = orders
        .insert(&PgOrder {
            id: 0,
            group_name: "vip".into(),
        })
        .await
        .unwrap();
    assert_eq!(o1.id, 1);
    assert_eq!(o2.id, 2);
    assert_eq!(orders.find_by_group("vip").await.unwrap().len(), 2);

    // Transactions: rollback & commit
    let tx = Tx::begin(&pool).await.unwrap();
    let tx_repo = PgUserRepositoryImpl::from_tx(&tx);
    tx_repo
        .save(&PgUser {
            id: 99,
            name: "Temp".into(),
            email: "t@ex.com".into(),
            age: 20,
        })
        .await
        .unwrap();
    assert_eq!(tx_repo.count().await.unwrap(), 4);
    tx.rollback().await.unwrap();
    assert_eq!(repo.count().await.unwrap(), 3);

    // Batch delete
    assert_eq!(repo.delete_all_by_id(&[2, 3]).await.unwrap(), 2);
    assert_eq!(repo.count().await.unwrap(), 1);
}
