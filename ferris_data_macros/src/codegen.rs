//! Rust code generation (`EntityMetadata`, `BindFields`, and repository implementations).

use crate::ast::*;
use crate::entity::EntityInspector;
use crate::sql_builder::SqlDialectBuilder;
use ferris_data_core::SqlDialect;
use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::{
    parse_quote, FnArg, GenericArgument, Ident, ItemTrait, Pat, PathArguments, ReturnType,
    TraitItem, TraitItemFn, Type,
};

pub struct RustCodeGenerator {
    entity: Type,
    id_type: Type,
    dialect: SqlDialect,
}

enum CustomKind {
    Many(Type),
    Optional(Type),
    Affected,
    Scalar(Type),
}

fn first_generic(ty: &Type) -> Option<Type> {
    if let Type::Path(p) = ty {
        let seg = p.path.segments.last()?;
        if let PathArguments::AngleBracketed(a) = &seg.arguments {
            for arg in &a.args {
                if let GenericArgument::Type(t) = arg {
                    return Some(t.clone());
                }
            }
        }
    }
    None
}

fn last_ident(ty: &Type) -> Option<String> {
    if let Type::Path(p) = ty {
        return p.path.segments.last().map(|s| s.ident.to_string());
    }
    None
}

impl CustomKind {
    fn from_return(output: &ReturnType, span: &Ident) -> syn::Result<Self> {
        let err = || {
            syn::Error::new_spanned(
                span,
                "type de retour attendu : Result<Vec<T> | Option<T> | u64 | scalaire, FerrisError>",
            )
        };
        let ty = match output {
            ReturnType::Type(_, t) => t,
            _ => return Err(err()),
        };
        let ok = first_generic(ty).ok_or_else(err)?;
        match last_ident(&ok).as_deref() {
            Some("Vec") => Ok(CustomKind::Many(first_generic(&ok).ok_or_else(err)?)),
            Some("Option") => Ok(CustomKind::Optional(first_generic(&ok).ok_or_else(err)?)),
            Some("u64") => Ok(CustomKind::Affected),
            _ => Ok(CustomKind::Scalar(ok)),
        }
    }
}

impl RustCodeGenerator {
    pub fn new(entity: Type, id_type: Type, dialect: SqlDialect) -> Self {
        Self { entity, id_type, dialect }
    }

    fn db_types(&self) -> (TokenStream, TokenStream) {
        match self.dialect {
            SqlDialect::Sqlite => (
                quote!(::ferris_data::sqlx::SqlitePool),
                quote!(::ferris_data::sqlx::Sqlite),
            ),
            SqlDialect::Postgres => (
                quote!(::ferris_data::sqlx::PgPool),
                quote!(::ferris_data::sqlx::Postgres),
            ),
            SqlDialect::Mysql => (
                quote!(::ferris_data::sqlx::MySqlPool),
                quote!(::ferris_data::sqlx::MySql),
            ),
        }
    }

    // ------------------------------------------------------------------ entity

    /// Generates `impl EntityMetadata` and `impl BindFields<DB>` for each enabled database feature.
    pub fn generate_entity_impl(e: &EntityInspector) -> TokenStream {
        let name = &e.struct_name;
        let table = &e.table_name;
        let id_col = &e.id_field.column_name;
        let cols: Vec<&String> = e.fields.iter().map(|f| &f.column_name).collect();
        let idents: Vec<&Ident> = e.fields.iter().map(|f| &f.rust_name).collect();

        let mut out = quote! {
            impl ::ferris_data::EntityMetadata for #name {
                const TABLE_NAME: &'static str = #table;
                const ID_COLUMN: &'static str = #id_col;
                const COLUMNS: &'static [&'static str] = &[ #( #cols ),* ];
            }
        };

        let mut targets: Vec<(SqlDialect, TokenStream)> = Vec::new();
        if cfg!(feature = "sqlite") {
            targets.push((SqlDialect::Sqlite, quote!(::ferris_data::sqlx::Sqlite)));
        }
        if cfg!(feature = "postgres") {
            targets.push((SqlDialect::Postgres, quote!(::ferris_data::sqlx::Postgres)));
        }
        if cfg!(feature = "mysql") {
            targets.push((SqlDialect::Mysql, quote!(::ferris_data::sqlx::MySql)));
        }

        for (dialect, db) in targets {
            let sql = SqlDialectBuilder::new(dialect).build_insert_or_update(e);
            out.extend(quote! {
                impl ::ferris_data::BindFields<#db> for #name {
                    const UPSERT_SQL: &'static str = #sql;

                    fn bind_all<'q>(
                        &'q self,
                        query: ::ferris_data::sqlx::query::Query<
                            'q, #db, <#db as ::ferris_data::sqlx::Database>::Arguments<'q>
                        >,
                    ) -> ::ferris_data::sqlx::query::Query<
                            'q, #db, <#db as ::ferris_data::sqlx::Database>::Arguments<'q>
                        >
                    {
                        query #( .bind(&self.#idents) )*
                    }
                }
            });
        }
        out
    }

    // -------------------------------------------------------------- repository

    /// `asts` aligns 1-to-1 with the trait's `fn` items, in declaration order.
    pub fn generate_repository_impl(
        &self,
        item: &ItemTrait,
        asts: &[QueryAst],
    ) -> syn::Result<TokenStream> {
        let entity = &self.entity;
        let id = &self.id_type;
        let (pool, db) = self.db_types();

        let mut tr = item.clone();
        tr.colon_token.get_or_insert_with(Default::default);
        tr.supertraits
            .push(parse_quote!(::ferris_data::PagingAndSortingRepository<#entity, #id>));

        let trait_ident = tr.ident.clone();
        let vis = tr.vis.clone();
        let struct_ident = format_ident!("{}Impl", trait_ident);

        let fns: Vec<&TraitItemFn> = tr
            .items
            .iter()
            .filter_map(|i| if let TraitItem::Fn(f) = i { Some(f) } else { None })
            .collect();

        let mut methods = Vec::new();
        let mut asserts = Vec::new();
        for (f, ast) in fns.iter().zip(asts) {
            let (m, a) = self.generate_method(f, ast)?;
            methods.push(m);
            asserts.extend(a);
        }

        // ---- CRUD SQL (table and id column interpolated at runtime via format!)
        let mut b = SqlDialectBuilder::new(self.dialect);
        let by_id = QueryAst {
            action: QueryAction::Find,
            conditions: vec![ConditionNode {
                column: "{}".into(),
                operator: ComparisonOp::Eq,
                combinator: None,
            }],
            order_by: vec![],
            limit: None,
        };
        let all = QueryAst::new(QueryAction::Find);
        let sql_find_by_id = b.build_select("{}", &by_id).map_err(to_syn)?;
        let sql_exists = b.build_count("{}", &by_id).map_err(to_syn)?;
        let sql_delete = b.build_delete("{}", &by_id).map_err(to_syn)?;
        let sql_all = b.build_select("{}", &all).map_err(to_syn)?;
        let sql_count = b.build_count("{}", &all).map_err(to_syn)?;

        let table = quote!(<#entity as ::ferris_data::EntityMetadata>::TABLE_NAME);
        let id_col = quote!(<#entity as ::ferris_data::EntityMetadata>::ID_COLUMN);
        let columns = quote!(<#entity as ::ferris_data::EntityMetadata>::COLUMNS);

        Ok(quote! {
            #vis struct #struct_ident {
                pool: #pool,
            }

            impl #struct_ident {
                #vis fn new(pool: #pool) -> Self { Self { pool } }
                #vis fn pool(&self) -> &#pool { &self.pool }
            }

            impl ::ferris_data::Repository<#entity, #id> for #struct_ident {}

            impl ::ferris_data::CrudRepository<#entity, #id> for #struct_ident {
                async fn save(&self, entity: &#entity)
                    -> ::core::result::Result<#entity, ::ferris_data::FerrisError>
                {
                    let query = ::ferris_data::sqlx::query::<#db>(
                        <#entity as ::ferris_data::BindFields<#db>>::UPSERT_SQL
                    );
                    let query = <#entity as ::ferris_data::BindFields<#db>>::bind_all(entity, query);
                    query.execute(&self.pool).await?;
                    Ok(::core::clone::Clone::clone(entity))
                }

                async fn find_by_id(&self, id: #id)
                    -> ::core::result::Result<::core::option::Option<#entity>, ::ferris_data::FerrisError>
                {
                    let sql = format!(#sql_find_by_id, #table, #id_col);
                    Ok(::ferris_data::sqlx::query_as::<#db, #entity>(&sql)
                        .bind(id)
                        .fetch_optional(&self.pool)
                        .await?)
                }

                async fn exists_by_id(&self, id: #id)
                    -> ::core::result::Result<bool, ::ferris_data::FerrisError>
                {
                    let sql = format!(#sql_exists, #table, #id_col);
                    let n: i64 = ::ferris_data::sqlx::query_scalar::<#db, i64>(&sql)
                        .bind(id)
                        .fetch_one(&self.pool)
                        .await?;
                    Ok(n > 0)
                }

                async fn find_all(&self)
                    -> ::core::result::Result<::std::vec::Vec<#entity>, ::ferris_data::FerrisError>
                {
                    let sql = format!(#sql_all, #table);
                    Ok(::ferris_data::sqlx::query_as::<#db, #entity>(&sql)
                        .fetch_all(&self.pool)
                        .await?)
                }

                async fn count(&self)
                    -> ::core::result::Result<i64, ::ferris_data::FerrisError>
                {
                    let sql = format!(#sql_count, #table);
                    Ok(::ferris_data::sqlx::query_scalar::<#db, i64>(&sql)
                        .fetch_one(&self.pool)
                        .await?)
                }

                async fn delete_by_id(&self, id: #id)
                    -> ::core::result::Result<bool, ::ferris_data::FerrisError>
                {
                    let sql = format!(#sql_delete, #table, #id_col);
                    let res = ::ferris_data::sqlx::query::<#db>(&sql)
                        .bind(id)
                        .execute(&self.pool)
                        .await?;
                    Ok(res.rows_affected() > 0)
                }
            }

            impl ::ferris_data::PagingAndSortingRepository<#entity, #id> for #struct_ident {
                async fn find_all_paged(&self, pageable: ::ferris_data::Pageable)
                    -> ::core::result::Result<::ferris_data::Page<#entity>, ::ferris_data::FerrisError>
                {
                    let mut sql = format!(#sql_all, #table);
                    if let ::core::option::Option::Some(sort) = &pageable.sort {
                        // allowlist: sort field must be a known entity column
                        if !#columns.contains(&sort.field.as_str()) {
                            return Err(::ferris_data::FerrisError::QueryParseError(
                                format!("colonne de tri inconnue : {}", sort.field),
                            ));
                        }
                        sql.push_str(&format!(" ORDER BY {} {}", sort.field, sort.direction.as_sql()));
                    }
                    sql.push_str(&format!(" LIMIT {} OFFSET {}", pageable.size, pageable.offset()));

                    let content = ::ferris_data::sqlx::query_as::<#db, #entity>(&sql)
                        .fetch_all(&self.pool)
                        .await?;
                    let count_sql = format!(#sql_count, #table);
                    let total: i64 = ::ferris_data::sqlx::query_scalar::<#db, i64>(&count_sql)
                        .fetch_one(&self.pool)
                        .await?;
                    Ok(::ferris_data::Page::new(content, total, &pageable))
                }
            }

            #tr

            impl #trait_ident for #struct_ident {
                #( #methods )*
            }

            #( #asserts )*
        })
    }

    fn generate_method(
        &self,
        f: &TraitItemFn,
        ast: &QueryAst,
    ) -> syn::Result<(TokenStream, Vec<TokenStream>)> {
        let sig = &f.sig;
        if sig.asyncness.is_none() {
            return Err(syn::Error::new_spanned(sig, "les méthodes d'un repository doivent être `async fn`"));
        }
        let mut inputs = sig.inputs.iter();
        match inputs.next() {
            Some(FnArg::Receiver(_)) => {}
            _ => return Err(syn::Error::new_spanned(sig, "attendu : `&self` en premier paramètre")),
        }
        let mut args: Vec<Ident> = Vec::new();
        for a in inputs {
            match a {
                FnArg::Typed(pt) => match &*pt.pat {
                    Pat::Ident(pi) => args.push(pi.ident.clone()),
                    other => {
                        return Err(syn::Error::new_spanned(other, "paramètre simple (ident) attendu"))
                    }
                },
                _ => unreachable!(),
            }
        }

        let (_, db) = self.db_types();
        let entity = &self.entity;
        let table = quote!(<#entity as ::ferris_data::EntityMetadata>::TABLE_NAME);
        let binds = quote!( #( .bind(#args) )* );
        let mut b = SqlDialectBuilder::new(self.dialect);
        let mut asserts = Vec::new();

        let body = if let QueryAction::CustomSql(raw) = &ast.action {
            let sql = b.rewrite_placeholders(raw);
            match CustomKind::from_return(&sig.output, &sig.ident)? {
                CustomKind::Many(t) => quote! {
                    Ok(::ferris_data::sqlx::query_as::<#db, #t>(#sql) #binds
                        .fetch_all(&self.pool).await?)
                },
                CustomKind::Optional(t) => quote! {
                    Ok(::ferris_data::sqlx::query_as::<#db, #t>(#sql) #binds
                        .fetch_optional(&self.pool).await?)
                },
                CustomKind::Affected => quote! {
                    let res = ::ferris_data::sqlx::query::<#db>(#sql) #binds
                        .execute(&self.pool).await?;
                    Ok(res.rows_affected())
                },
                CustomKind::Scalar(t) => quote! {
                    Ok(::ferris_data::sqlx::query_scalar::<#db, #t>(#sql) #binds
                        .fetch_one(&self.pool).await?)
                },
            }
        } else {
            // --- query derived from method name
            if ast.param_count() != args.len() {
                return Err(syn::Error::new_spanned(
                    sig,
                    format!(
                        "`{}` attend {} paramètre(s) d'après son nom, {} déclaré(s)",
                        sig.ident,
                        ast.param_count(),
                        args.len()
                    ),
                ));
            }
            // compile-time column validation (const assert)
            let cols = ast
                .conditions
                .iter()
                .map(|c| &c.column)
                .chain(ast.order_by.iter().map(|o| &o.column));
            for col in cols {
                let msg = format!(
                    "ferris_data : colonne `{col}` inconnue (méthode `{}`)",
                    sig.ident
                );
                asserts.push(quote! {
                    const _: () = assert!(
                        ::ferris_data::__private::has_column(
                            <#entity as ::ferris_data::EntityMetadata>::COLUMNS, #col
                        ),
                        #msg
                    );
                });
            }

            match ast.action {
                QueryAction::Find | QueryAction::FindFirst => {
                    let sql = b.build_select("{}", ast).map_err(|e| syn::Error::new_spanned(sig, e))?;
                    let fetch = if ast.action == QueryAction::Find {
                        quote!(fetch_all)
                    } else {
                        quote!(fetch_optional)
                    };
                    quote! {
                        let sql = format!(#sql, #table);
                        Ok(::ferris_data::sqlx::query_as::<#db, #entity>(&sql) #binds
                            .#fetch(&self.pool).await?)
                    }
                }
                QueryAction::Count | QueryAction::Exists => {
                    let sql = b.build_count("{}", ast).map_err(|e| syn::Error::new_spanned(sig, e))?;
                    let tail = if ast.action == QueryAction::Count {
                        quote!(Ok(n))
                    } else {
                        quote!(Ok(n > 0))
                    };
                    quote! {
                        let sql = format!(#sql, #table);
                        let n: i64 = ::ferris_data::sqlx::query_scalar::<#db, i64>(&sql) #binds
                            .fetch_one(&self.pool).await?;
                        #tail
                    }
                }
                QueryAction::Delete => {
                    let sql = b.build_delete("{}", ast).map_err(|e| syn::Error::new_spanned(sig, e))?;
                    quote! {
                        let sql = format!(#sql, #table);
                        let res = ::ferris_data::sqlx::query::<#db>(&sql) #binds
                            .execute(&self.pool).await?;
                        Ok(res.rows_affected())
                    }
                }
                QueryAction::CustomSql(_) => unreachable!(),
            }
        };

        Ok((quote! { #sig { #body } }, asserts))
    }
}

fn to_syn(e: crate::lexer::ParseError) -> syn::Error {
    syn::Error::new(proc_macro2::Span::call_site(), e)
}
