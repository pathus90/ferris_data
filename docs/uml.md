# UML Class Diagrams

Complete UML class diagrams for `ferris_data_core` (runtime traits and types) and `ferris_data_macros` (compile-time parser, AST, SQL builder, and code generator).

See also: [Architecture & Pipelines](architecture.md) | [Docs Index](README.md)

## 1. Runtime Layer (`ferris_data_core`)

```mermaid
classDiagram
    class EntityMetadata {
        <<trait>>
        +const TABLE_NAME: &str
        +const ID_COLUMN: &str
        +const COLUMNS: &[&str]
        +const AUTO_INCREMENT: bool
    }

    class BindFields~DB~ {
        <<trait>>
        +const UPSERT_SQL: &str
        +const INSERT_SQL: &str
        +bind_all(query) Query
        +bind_insert(query) Query
        +bind_insert_as(query) QueryAs
    }

    class Repository~T, ID~ {
        <<trait>>
    }

    class CrudRepository~T, ID~ {
        <<trait>>
        +save(entity: &T) Result~T, FerrisError~
        +insert(entity: &T) Result~T, FerrisError~
        +save_all(entities: &[T]) Result~Vec~T~, FerrisError~
        +find_by_id(id: ID) Result~Option~T~, FerrisError~
        +exists_by_id(id: ID) Result~bool, FerrisError~
        +find_all() Result~Vec~T~, FerrisError~
        +count() Result~i64, FerrisError~
        +delete_by_id(id: ID) Result~bool, FerrisError~
        +delete_all_by_id(ids: &[ID]) Result~u64, FerrisError~
    }

    class PagingAndSortingRepository~T, ID~ {
        <<trait>>
        +find_all_paged(pageable: Pageable) Result~Page~T~, FerrisError~
    }

    class Direction {
        <<enumeration>>
        Asc
        Desc
        +as_sql() &str
    }

    class Sort {
        +field: String
        +direction: Direction
        +asc(field) Sort
        +desc(field) Sort
    }

    class Pageable {
        +page: u32
        +size: u32
        +sort: Option~Sort~
        +of(page, size) Pageable
        +with_sort(sort) Pageable
        +offset() u32
    }

    class Page~T~ {
        +content: Vec~T~
        +total_elements: i64
        +total_pages: u32
        +page: u32
        +size: u32
        +new(content, total_elements, pageable) Page~T~
    }

    class SqlDialect {
        <<enumeration>>
        Postgres
        Sqlite
        Mysql
        +placeholder(index: usize) String
        +from_name(name: &str) Option~SqlDialect~
        +quote_ident(ident: &str) String
        +join_quoted_columns(cols: &[&str]) String
    }

    class Tx~DB~ {
        +begin(pool: &Pool~DB~) Result~Tx~DB~, FerrisError~
        +commit(self) Result~(), FerrisError~
        +rollback(self) Result~(), FerrisError~
    }

    class DbExecutor~DB~ {
        <<enumeration>>
        Pool(Pool~DB~)
        Tx(Tx~DB~)
        +pool() Option~&Pool~DB~~
    }

    class FerrisError {
        <<enumeration>>
        Database(sqlx::Error)
        NotFound
        QueryParseError(String)
    }

    EntityMetadata <|-- BindFields
    Repository <|-- CrudRepository
    CrudRepository <|-- PagingAndSortingRepository
    CrudRepository ..> EntityMetadata : T bound
    CrudRepository ..> FerrisError : returns
    PagingAndSortingRepository ..> Pageable : takes
    PagingAndSortingRepository ..> Page : returns
    Pageable o-- "0..1" Sort
    Sort *-- Direction
```

## 2. Macro Compiler Layer (`ferris_data_macros`)

```mermaid
classDiagram
    class EntityInspector {
        +struct_name: Ident
        +table_name: String
        +id_field: FieldMeta
        +fields: Vec~FieldMeta~
        +parse(input: &DeriveInput) Result~EntityInspector~
    }

    class FieldMeta {
        +rust_name: Ident
        +column_name: String
        +rust_type: Type
        +is_primary_key: bool
        +is_auto_increment: bool
    }

    class MethodDslLexer {
        +tokenize(method_name: &str) Result~Vec~DslToken~, ParseError~
        +parse(method_name: &str) Result~QueryAst, ParseError~
    }

    class DslToken {
        <<enumeration>>
        Action(QueryAction)
        Word(String)
        Op(ComparisonOp)
        Logic(LogicalOp)
        OrderBy
        Dir(Direction)
    }

    class QueryAst {
        +action: QueryAction
        +distinct: bool
        +conditions: Vec~ConditionNode~
        +order_by: Vec~OrderClause~
        +limit: Option~usize~
        +new(action) QueryAst
        +custom(sql) QueryAst
        +param_count() usize
    }

    class QueryAction {
        <<enumeration>>
        Find
        FindFirst
        Count
        Exists
        Delete
        CustomSql(String)
    }

    class ConditionNode {
        +column: String
        +operator: ComparisonOp
        +combinator: Option~LogicalOp~
    }

    class ComparisonOp {
        <<enumeration>>
        Eq
        Neq
        Like
        IgnoreCase
        StartsWith
        EndsWith
        Containing
        Gt
        Gte
        Lt
        Lte
        In
        Between
        IsNull
        IsNotNull
        +arity() usize
    }

    class LogicalOp {
        <<enumeration>>
        And
        Or
    }

    class OrderClause {
        +column: String
        +direction: Direction
    }

    class SqlDialectBuilder {
        -dialect: SqlDialect
        -param_index: usize
        +new(dialect) SqlDialectBuilder
        +build_select(table, ast) Result~String, ParseError~
        +build_count(table, ast) Result~String, ParseError~
        +build_delete(table, ast) Result~String, ParseError~
        +build_insert_or_update(entity) String
        +rewrite_placeholders(sql) String
    }

    class RustCodeGenerator {
        -entity: Type
        -id_type: Type
        -dialect: SqlDialect
        +new(entity, id_type, dialect) RustCodeGenerator
        +generate_entity_impl(entity) TokenStream
        +generate_repository_impl(trait_item, asts) Result~TokenStream~
    }

    EntityInspector *-- "1..*" FieldMeta
    MethodDslLexer ..> DslToken : produces
    MethodDslLexer ..> QueryAst : builds
    QueryAst *-- QueryAction
    QueryAst *-- "0..*" ConditionNode
    QueryAst *-- "0..*" OrderClause
    ConditionNode *-- ComparisonOp
    ConditionNode o-- "0..1" LogicalOp
    SqlDialectBuilder ..> QueryAst : compiles
    SqlDialectBuilder ..> EntityInspector : builds upsert
    RustCodeGenerator ..> EntityInspector : uses
    RustCodeGenerator ..> QueryAst : uses
    RustCodeGenerator ..> SqlDialectBuilder : delegates SQL
```

## 3. Generated Code Relationship

How a user-defined entity and repository trait connect to the generated implementation:

```mermaid
classDiagram
    class User {
        +id: i64
        +name: String
        +email: String
        +age: i64
    }

    class UserRepository {
        <<trait>>
        +find_by_email(email) Result~Vec~User~, FerrisError~
        +older_than(age) Result~Vec~User~, FerrisError~
    }

    class UserRepositoryImpl {
        -executor: DbExecutor~Sqlite~
        +new(pool) UserRepositoryImpl
        +from_tx(tx) UserRepositoryImpl
        +pool() Option~&SqlitePool~
    }

    class EntityMetadata {
        <<trait>>
    }

    class BindFields~Sqlite~ {
        <<trait>>
    }

    class PagingAndSortingRepository~User, i64~ {
        <<trait>>
    }

    User ..|> EntityMetadata : #[derive(Entity)]
    User ..|> BindFields~Sqlite~ : #[derive(Entity)]
    PagingAndSortingRepository~User, i64~ <|-- UserRepository : added by #[repository]
    UserRepositoryImpl ..|> UserRepository : generated
    UserRepositoryImpl ..|> PagingAndSortingRepository~User, i64~ : generated
    UserRepositoryImpl --> User : queries / saves
```
