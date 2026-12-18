use ferris_data::{
    repository, CrudRepository, Entity, EntityMetadata, FerrisError, Pageable,
    PagingAndSortingRepository, Sort,
};
use sqlx::{sqlite::SqlitePoolOptions, FromRow};

#[derive(Debug, Clone, PartialEq, Eq, FromRow, Entity)]
#[entity(table = "users")]
struct User {
    #[id]
    id: i64,
    name: String,
    email: String,
    age: i64,
    bio: Option<String>,
}

#[repository(entity = User, id = i64, dialect = "sqlite")]
trait UserRepository {
    async fn find_by_email(&self, email: &str) -> Result<Vec<User>, FerrisError>;
    async fn find_first_by_name(&self, name: &str) -> Result<Option<User>, FerrisError>;
    async fn find_by_age_gt(&self, age: i64) -> Result<Vec<User>, FerrisError>;
    async fn find_by_age_gte_order_by_age_desc_name_asc(
        &self,
        age: i64,
    ) -> Result<Vec<User>, FerrisError>;
    async fn find_by_age_lt(&self, age: i64) -> Result<Vec<User>, FerrisError>;
    async fn find_by_age_lte(&self, age: i64) -> Result<Vec<User>, FerrisError>;
    async fn find_by_name_not(&self, name: &str) -> Result<Vec<User>, FerrisError>;
    async fn find_by_email_like(&self, pattern: &str) -> Result<Vec<User>, FerrisError>;
    async fn find_by_bio_is_null(&self) -> Result<Vec<User>, FerrisError>;
    async fn find_by_bio_is_not_null(&self) -> Result<Vec<User>, FerrisError>;
    async fn find_by_name_or_age_eq(&self, name: &str, age: i64) -> Result<Vec<User>, FerrisError>;
    async fn count_by_age_between(&self, min: i64, max: i64) -> Result<i64, FerrisError>;
    async fn exists_by_email(&self, email: &str) -> Result<bool, FerrisError>;
    async fn delete_by_name_and_age_lt(&self, name: &str, age: i64) -> Result<u64, FerrisError>;

    #[query("SELECT * FROM users WHERE age > ? ORDER BY id ASC")]
    async fn custom_older_than(&self, age: i64) -> Result<Vec<User>, FerrisError>;

    #[query("SELECT * FROM users WHERE email = ? LIMIT 1")]
    async fn custom_find_one(&self, email: &str) -> Result<Option<User>, FerrisError>;

    #[query("UPDATE users SET age = age + 1 WHERE age >= ?")]
    async fn custom_bump_age(&self, min_age: i64) -> Result<u64, FerrisError>;

    #[query("SELECT MAX(age) FROM users")]
    async fn custom_max_age(&self) -> Result<i64, FerrisError>;
}

#[derive(Debug, Clone, PartialEq, Eq, FromRow, Entity)]
struct Note {
    id: i64,
    #[column(name = "note_title")]
    #[sqlx(rename = "note_title")]
    title: String,
}

#[repository(entity = Note, id = i64, dialect = "sqlite")]
trait NoteRepository {
    async fn find_by_note_title(&self, title: &str) -> Result<Vec<Note>, FerrisError>;
}

async fn setup_users_repo() -> UserRepositoryImpl {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();

    sqlx::query(
        "CREATE TABLE users (
            id INTEGER PRIMARY KEY,
            name TEXT NOT NULL,
            email TEXT NOT NULL,
            age INTEGER NOT NULL,
            bio TEXT
        )",
    )
    .execute(&pool)
    .await
    .unwrap();

    let repo = UserRepositoryImpl::new(pool);

    let seed = [
        User { id: 1, name: "Alice".into(), email: "alice@ex.com".into(), age: 30, bio: Some("rust".into()) },
        User { id: 2, name: "Bob".into(), email: "bob@ex.com".into(), age: 25, bio: None },
        User { id: 3, name: "Charlie".into(), email: "charlie@work.io".into(), age: 40, bio: Some("sql".into()) },
        User { id: 4, name: "Diana".into(), email: "diana@ex.com".into(), age: 30, bio: None },
    ];
    for u in &seed {
        repo.save(u).await.unwrap();
    }
    repo
}

#[tokio::test]
async fn crud_operations_and_upsert() {
    let repo = setup_users_repo().await;

    assert_eq!(repo.count().await.unwrap(), 4);
    assert!(repo.exists_by_id(1).await.unwrap());
    assert!(!repo.exists_by_id(99).await.unwrap());
    assert_eq!(repo.find_all().await.unwrap().len(), 4);

    // Upsert updates existing row with same id
    let updated = User {
        id: 1,
        name: "Alice".into(),
        email: "alice@new.com".into(),
        age: 31,
        bio: Some("updated".into()),
    };
    let saved = repo.save(&updated).await.unwrap();
    assert_eq!(saved, updated);
    assert_eq!(repo.count().await.unwrap(), 4);
    assert_eq!(repo.find_by_id(1).await.unwrap(), Some(updated));

    // Delete existing vs missing
    assert!(repo.delete_by_id(2).await.unwrap());
    assert!(!repo.delete_by_id(2).await.unwrap());
    assert_eq!(repo.count().await.unwrap(), 3);
    assert_eq!(repo.find_by_id(2).await.unwrap(), None);
}

#[tokio::test]
async fn pagination_sorting_and_invalid_sort_column_rejection() {
    let repo = setup_users_repo().await;

    let page0 = repo
        .find_all_paged(Pageable::of(0, 2).with_sort(Sort::desc("age")))
        .await
        .unwrap();
    assert_eq!(page0.total_elements, 4);
    assert_eq!(page0.total_pages, 2);
    assert_eq!(page0.page, 0);
    assert_eq!(page0.size, 2);
    assert_eq!(page0.content.len(), 2);
    assert_eq!(page0.content[0].name, "Charlie");

    let page1 = repo
        .find_all_paged(Pageable::of(1, 2).with_sort(Sort::asc("id")))
        .await
        .unwrap();
    assert_eq!(page1.content.iter().map(|u| u.id).collect::<Vec<_>>(), vec![3, 4]);

    // Reject unknown sort column to prevent SQL injection
    let err = repo
        .find_all_paged(Pageable::of(0, 2).with_sort(Sort::asc("age; DROP TABLE users")))
        .await
        .unwrap_err();
    assert!(matches!(err, FerrisError::QueryParseError(_)));
    assert_eq!(repo.count().await.unwrap(), 4);
}

#[tokio::test]
async fn derived_dsl_queries() {
    let repo = setup_users_repo().await;

    assert_eq!(repo.find_by_email("bob@ex.com").await.unwrap().len(), 1);
    assert_eq!(repo.find_first_by_name("Alice").await.unwrap().unwrap().id, 1);
    assert_eq!(repo.find_first_by_name("Nobody").await.unwrap(), None);

    assert_eq!(repo.find_by_age_gt(30).await.unwrap().len(), 1);
    assert_eq!(repo.find_by_age_lt(30).await.unwrap().len(), 1);
    assert_eq!(repo.find_by_age_lte(30).await.unwrap().len(), 3);
    assert_eq!(repo.find_by_name_not("Alice").await.unwrap().len(), 3);
    assert_eq!(repo.find_by_email_like("%@ex.com").await.unwrap().len(), 3);
    assert_eq!(repo.find_by_bio_is_null().await.unwrap().len(), 2);
    assert_eq!(repo.find_by_bio_is_not_null().await.unwrap().len(), 2);

    let ordered = repo.find_by_age_gte_order_by_age_desc_name_asc(30).await.unwrap();
    assert_eq!(
        ordered.iter().map(|u| u.name.as_str()).collect::<Vec<_>>(),
        vec!["Charlie", "Alice", "Diana"]
    );

    let or_res = repo.find_by_name_or_age_eq("Bob", 40).await.unwrap();
    assert_eq!(or_res.len(), 2);

    assert_eq!(repo.count_by_age_between(25, 30).await.unwrap(), 3);
    assert!(repo.exists_by_email("diana@ex.com").await.unwrap());
    assert!(!repo.exists_by_email("missing@ex.com").await.unwrap());

    let deleted = repo.delete_by_name_and_age_lt("Bob", 30).await.unwrap();
    assert_eq!(deleted, 1);
    assert_eq!(repo.count().await.unwrap(), 3);
}

#[tokio::test]
async fn custom_query_return_kinds() {
    let repo = setup_users_repo().await;

    let older = repo.custom_older_than(29).await.unwrap();
    assert_eq!(older.iter().map(|u| u.id).collect::<Vec<_>>(), vec![1, 3, 4]);

    let one = repo.custom_find_one("charlie@work.io").await.unwrap();
    assert_eq!(one.unwrap().id, 3);
    assert_eq!(repo.custom_find_one("nope@ex.com").await.unwrap(), None);

    let affected = repo.custom_bump_age(30).await.unwrap();
    assert_eq!(affected, 3);
    assert_eq!(repo.custom_max_age().await.unwrap(), 41);
}

#[tokio::test]
async fn default_table_name_implicit_id_and_custom_column() {
    assert_eq!(Note::TABLE_NAME, "notes");
    assert_eq!(Note::ID_COLUMN, "id");
    assert_eq!(Note::COLUMNS, &["id", "note_title"]);

    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    sqlx::query("CREATE TABLE notes (id INTEGER PRIMARY KEY, note_title TEXT NOT NULL)")
        .execute(&pool)
        .await
        .unwrap();

    let repo = NoteRepositoryImpl::new(pool);
    repo.save(&Note { id: 1, title: "hello".into() }).await.unwrap();

    let found = repo.find_by_note_title("hello").await.unwrap();
    assert_eq!(found, vec![Note { id: 1, title: "hello".into() }]);
}
