use ferris_data::{repository, Entity};
use sqlx::FromRow;

#[derive(Clone, FromRow, Entity)]
struct User {
    #[id]
    id: i64,
}

#[repository(entity = User, id = i64, dialect = "oracle")]
trait UserRepo {}

fn main() {}
