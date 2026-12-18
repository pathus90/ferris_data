use ferris_data::{repository, Entity, FerrisError};
use sqlx::FromRow;

#[derive(Clone, FromRow, Entity)]
struct User {
    #[id]
    id: i64,
    name: String,
}

#[repository(entity = User, id = i64, dialect = "sqlite")]
trait UserRepo {
    async fn find_by_nonexistent(&self, v: &str) -> Result<Vec<User>, FerrisError>;
}

fn main() {}
