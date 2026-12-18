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
    sqlx::query("CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT NOT NULL, email TEXT NOT NULL, age INTEGER NOT NULL)")
        .execute(&pool)
        .await?;

    let repo = UserRepositoryImpl::new(pool);

    for (id, name, age) in [(1, "Mamadou", 34), (2, "Aïssatou", 28), (3, "Oumar", 45)] {
        repo.save(&User {
            id,
            name: name.into(),
            email: format!("{}@ex.com", name.to_lowercase()),
            age,
        })
        .await?;
    }
    // upsert: same id => update existing row
    repo.save(&User {
        id: 1,
        name: "Mamadou".into(),
        email: "mp@ex.com".into(),
        age: 35,
    })
    .await?;

    println!("count            = {}", repo.count().await?);
    println!("find_by_id(1)    = {:?}", repo.find_by_id(1).await?);
    println!(
        "by email         = {:?}",
        repo.find_by_email("mp@ex.com").await?
    );
    println!(
        "first by name    = {:?}",
        repo.find_first_by_name("Oumar").await?
    );
    println!(
        "age>=30 by name↓ = {:?}",
        repo.find_by_age_gte_order_by_name_desc(30)
            .await?
            .iter()
            .map(|u| &u.name)
            .collect::<Vec<_>>()
    );
    println!(
        "age in [25,36]   = {}",
        repo.count_by_age_between(25, 36).await?
    );
    println!(
        "exists email     = {}",
        repo.exists_by_email("nope@ex.com").await?
    );
    println!("older_than(30)   = {:?}", repo.older_than(30).await?.len());

    let page = repo
        .find_all_paged(Pageable::of(0, 2).with_sort(Sort::desc("age")))
        .await?;
    println!(
        "page 0 (size 2)  = {:?} / total={} pages={}",
        page.content.iter().map(|u| &u.name).collect::<Vec<_>>(),
        page.total_elements,
        page.total_pages
    );

    println!(
        "deleted          = {}",
        repo.delete_by_name_and_age_lt("Aïssatou", 30).await?
    );
    println!("count après      = {}", repo.count().await?);
    Ok(())
}
