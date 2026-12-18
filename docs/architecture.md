# Architecture & Design

This document describes how `ferris_data` is organized across crates, how procedural macros expand code at compile time, and how generated repositories execute queries at runtime.

See also: [UML Class Diagrams](uml.md) | [Docs Index](README.md)

## 1. Workspace & Crate Architecture

`ferris_data` follows the standard three-crate Rust proc-macro split:

```mermaid
flowchart TB
    subgraph App["Application Crate"]
        UserCode["Entity structs + Repository traits"]
    end

    subgraph Facade["ferris_data (facade)"]
        ReExport["Re-exports core, macros, and sqlx\nFeatures: sqlite (default), postgres, mysql"]
    end

    subgraph Core["ferris_data_core (runtime)"]
        Traits["traits.rs\nEntityMetadata, BindFields, Repository,\nCrudRepository, PagingAndSortingRepository"]
        Pagination["pagination.rs\nPageable, Page, Sort, Direction"]
        Dialect["dialect.rs\nSqlDialect (placeholders + quote_ident)"]
        TxMod["tx.rs\nTx<DB>, DbExecutor<DB>"]
        Error["error.rs\nFerrisError"]
        Private["__private::has_column (const fn)"]
    end

    subgraph Macros["ferris_data_macros (proc-macro)"]
        Entity["entity.rs\nEntityInspector"]
        Lexer["lexer.rs\nMethodDslLexer"]
        Ast["ast.rs\nQueryAst"]
        SqlBuilder["sql_builder.rs\nSqlDialectBuilder"]
        Codegen["codegen.rs\nRustCodeGenerator"]
    end

    Sqlx["sqlx 0.8 (runtime-tokio)"]

    UserCode --> Facade
    Facade --> Core
    Facade --> Macros
    Facade --> Sqlx
    Macros --> Core
    Core --> Sqlx
```

## 2. Compile-Time Macro Pipeline

### `#[derive(Entity)]`

```mermaid
flowchart LR
    Struct["struct User\n#[entity(table = ...)]\n#[id] #[column(name = ...)]"]
    Inspector["EntityInspector::parse"]
    Builder["SqlDialectBuilder::build_insert_or_update"]
    Gen["RustCodeGenerator::generate_entity_impl"]
    Out1["impl EntityMetadata for User\nTABLE_NAME, ID_COLUMN, COLUMNS"]
    Out2["impl BindFields<DB> for User\nUPSERT_SQL + bind_all()"]

    Struct --> Inspector
    Inspector --> Gen
    Inspector --> Builder
    Builder --> Gen
    Gen --> Out1
    Gen --> Out2
```

### `#[repository(...)]` & `#[query("...")]`

```mermaid
flowchart LR
    Trait["trait UserRepository\n#[repository(entity, id, dialect)]"]
    Args["RepositoryArgs::parse"]
    CheckAttr{"Has #[query(...)]?"}
    Custom["QueryAst::custom(raw_sql)"]
    Dsl["MethodDslLexer::parse(fn_name)"]
    SqlBuild["SqlDialectBuilder\nbuild_select / build_count / build_delete\nor rewrite_placeholders"]
    Codegen["RustCodeGenerator::generate_repository_impl"]
    ImplStruct["struct UserRepositoryImpl\nnew(pool), from_tx(&tx), pool()"]
    CrudImpl["impl CrudRepository\nimpl PagingAndSortingRepository"]
    TraitImpl["impl UserRepository"]
    ConstAsserts["const _: () = assert!(has_column(...))"]

    Trait --> Args --> CheckAttr
    CheckAttr -- "Yes" --> Custom --> SqlBuild
    CheckAttr -- "No" --> Dsl --> SqlBuild
    SqlBuild --> Codegen
    Codegen --> ImplStruct
    Codegen --> CrudImpl
    Codegen --> TraitImpl
    Codegen --> ConstAsserts
```

## 3. Runtime Execution Sequences

### Derived DSL Query & Upsert (`save`)

```mermaid
sequenceDiagram
    actor Caller
    participant Repo as UserRepositoryImpl
    participant Entity as User (EntityMetadata / BindFields)
    participant DB as sqlx Pool

    Caller->>Repo: save(&user)
    Repo->>Entity: UPSERT_SQL + bind_all(query)
    Repo->>DB: execute(query)
    DB-->>Repo: QueryResult
    Repo-->>Caller: Ok(user.clone())

    Caller->>Repo: find_by_age_gte_order_by_name_desc(30)
    Repo->>Entity: TABLE_NAME
    Repo->>DB: query_as("SELECT * FROM users WHERE age >= ? ORDER BY name DESC").bind(30).fetch_all()
    DB-->>Repo: Vec<User>
    Repo-->>Caller: Ok(Vec<User>)
```

### Paginated Query (`find_all_paged`) with Sort Allowlist

```mermaid
sequenceDiagram
    actor Caller
    participant Repo as UserRepositoryImpl
    participant Meta as EntityMetadata::COLUMNS
    participant DB as sqlx Pool

    Caller->>Repo: find_all_paged(Pageable { page, size, sort })
    alt sort is Some(Sort { field, direction })
        Repo->>Meta: COLUMNS.contains(&field)
        alt unknown column
            Repo-->>Caller: Err(FerrisError::QueryParseError)
        else valid column
            Repo->>Repo: append "ORDER BY <field> <ASC|DESC>"
        end
    end
    Repo->>Repo: append "LIMIT <size> OFFSET <offset>"
    Repo->>DB: query_as(sql).fetch_all()
    DB-->>Repo: content: Vec<T>
    Repo->>DB: query_scalar("SELECT COUNT(*) FROM <table>").fetch_one()
    DB-->>Repo: total: i64
    Repo-->>Caller: Ok(Page::new(content, total, &pageable))
```
