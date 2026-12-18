use ferris_data::Entity;

#[derive(Entity)]
struct CompositePk {
    #[id]
    a: i64,
    #[id]
    b: i64,
}

fn main() {}
