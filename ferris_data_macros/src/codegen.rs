//! Rust code generation (`EntityMetadata`, `BindFields`, and repository implementations).

use crate::ast::*;
use crate::entity::EntityInspector;
use crate::sql_builder::SqlDialectBuilder;
use ferris_data_core::SqlDialect;
use proc_macro2::{Span, TokenStream};
use proc_macro_crate::{crate_name, FoundCrate};
use quote::{format_ident, quote};
use syn::{
    parse_quote, FnArg, GenericArgument, Ident, ItemTrait, Pat, PathArguments, ReturnType,
    TraitItem, TraitItemFn, Type,
};

fn crate_root() -> TokenStream {
    match crate_name("ferris_data") {
        Ok(FoundCrate::Itself) => quote!(::ferris_data),
        Ok(FoundCrate::Name(name)) => {
            let ident = Ident::new(&name, Span::call_site());
            quote!(::#ident)
        }
        Err(_) => quote!(::ferris_data),
    }
}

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
                "expected return type: Result<Vec<T> | Option<T> | u64 | Scalar, FerrisError>",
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

fn is_page_return(output: &ReturnType) -> bool {
    if let ReturnType::Type(_, ty) = output {
        if let Some(ok) = first_generic(ty) {
            return last_ident(&ok).as_deref() == Some("Page");
        }
    }
    false
}

/// Emits code that executes a query builder expression against `self.executor` (either Pool or Tx).
fn exec_with(root: &TokenStream, query_expr: TokenStream, method: TokenStream) -> TokenStream {
    quote! {
        match &self.executor {
            #root::DbExecutor::Pool(__pool) => {
                let __q = { #query_expr };
                __q.#method(__pool).await?
            }
            #root::DbExecutor::Tx(__tx) => {
                let mut __guard = __tx.inner().lock().await;
                let __conn = __guard.as_mut().ok_or_else(|| {
                    #root::FerrisError::QueryParseError(
                        ::std::string::String::from("transaction has already been closed"),
                    )
                })?;
                let __q = { #query_expr };
                __q.#method(&mut **__conn).await?
            }
        }
    }
}

impl RustCodeGenerator {
    pub fn new(entity: Type, id_type: Type, dialect: SqlDialect) -> Self {
        Self {
            entity,
            id_type,
            dialect,
        }
    }

    fn db_types(&self, root: &TokenStream) -> (TokenStream, TokenStream, TokenStream) {
        match self.dialect {
            SqlDialect::Sqlite => (
                quote!(#root::sqlx::SqlitePool),
                quote!(#root::sqlx::Sqlite),
                quote!(#root::SqlDialect::Sqlite),
            ),
            SqlDialect::Postgres => (
                quote!(#root::sqlx::PgPool),
                quote!(#root::sqlx::Postgres),
                quote!(#root::SqlDialect::Postgres),
            ),
            SqlDialect::Mysql => (
                quote!(#root::sqlx::MySqlPool),
                quote!(#root::sqlx::MySql),
                quote!(#root::SqlDialect::Mysql),
            ),
        }
    }

    // ------------------------------------------------------------------ entity

    /// Generates `impl EntityMetadata` and `impl BindFields<DB>` for each enabled database feature.
    pub fn generate_entity_impl(e: &EntityInspector) -> TokenStream {
        let root = crate_root();
        let name = &e.struct_name;
        let table = &e.table_name;
        let id_col = &e.id_field.column_name;
        let auto_inc = e.id_field.is_auto_increment;
        let cols: Vec<&String> = e.fields.iter().map(|f| &f.column_name).collect();
        let all_idents: Vec<&Ident> = e.fields.iter().map(|f| &f.rust_name).collect();
        let insert_idents: Vec<&Ident> = e
            .fields
            .iter()
            .filter(|f| !(f.is_primary_key && f.is_auto_increment))
            .map(|f| &f.rust_name)
            .collect();

        let mut out = quote! {
            impl #root::EntityMetadata for #name {
                const TABLE_NAME: &'static str = #table;
                const ID_COLUMN: &'static str = #id_col;
                const COLUMNS: &'static [&'static str] = &[ #( #cols ),* ];
                const AUTO_INCREMENT: bool = #auto_inc;
            }
        };

        let mut targets: Vec<(SqlDialect, TokenStream)> = Vec::new();
        if cfg!(feature = "sqlite") {
            targets.push((SqlDialect::Sqlite, quote!(#root::sqlx::Sqlite)));
        }
        if cfg!(feature = "postgres") {
            targets.push((SqlDialect::Postgres, quote!(#root::sqlx::Postgres)));
        }
        if cfg!(feature = "mysql") {
            targets.push((SqlDialect::Mysql, quote!(#root::sqlx::MySql)));
        }

        for (dialect, db) in targets {
            let upsert_sql = SqlDialectBuilder::new(dialect).build_insert_or_update(e);
            let insert_sql = SqlDialectBuilder::new(dialect).build_insert(e);
            out.extend(quote! {
                impl #root::BindFields<#db> for #name {
                    const UPSERT_SQL: &'static str = #upsert_sql;
                    const INSERT_SQL: &'static str = #insert_sql;

                    fn bind_all<'q>(
                        &'q self,
                        query: #root::sqlx::query::Query<
                            'q, #db, <#db as #root::sqlx::Database>::Arguments<'q>
                        >,
                    ) -> #root::sqlx::query::Query<
                            'q, #db, <#db as #root::sqlx::Database>::Arguments<'q>
                        >
                    {
                        query #( .bind(&self.#all_idents) )*
                    }

                    fn bind_insert<'q>(
                        &'q self,
                        query: #root::sqlx::query::Query<
                            'q, #db, <#db as #root::sqlx::Database>::Arguments<'q>
                        >,
                    ) -> #root::sqlx::query::Query<
                            'q, #db, <#db as #root::sqlx::Database>::Arguments<'q>
                        >
                    {
                        query #( .bind(&self.#insert_idents) )*
                    }

                    fn bind_insert_as<'q>(
                        &'q self,
                        query: #root::sqlx::query::QueryAs<
                            'q, #db, Self, <#db as #root::sqlx::Database>::Arguments<'q>
                        >,
                    ) -> #root::sqlx::query::QueryAs<
                            'q, #db, Self, <#db as #root::sqlx::Database>::Arguments<'q>
                        >
                    {
                        query #( .bind(&self.#insert_idents) )*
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
        let root = crate_root();
        let entity = &self.entity;
        let id = &self.id_type;
        let (pool, db, dialect_tok) = self.db_types(&root);

        let mut tr = item.clone();
        tr.colon_token.get_or_insert_with(Default::default);
        tr.supertraits
            .push(parse_quote!(#root::PagingAndSortingRepository<#entity, #id>));

        let trait_ident = tr.ident.clone();
        let vis = tr.vis.clone();
        let struct_ident = format_ident!("{}Impl", trait_ident);

        let fns: Vec<&TraitItemFn> = tr
            .items
            .iter()
            .filter_map(|i| {
                if let TraitItem::Fn(f) = i {
                    Some(f)
                } else {
                    None
                }
            })
            .collect();

        let mut methods = Vec::new();
        let mut asserts = Vec::new();
        for (f, ast) in fns.iter().zip(asts) {
            let (m, a) = self.generate_method(f, ast, &root)?;
            methods.push(m);
            asserts.extend(a);
        }

        // ---- CRUD SQL (table, columns, and id column quoted & interpolated at runtime)
        let mut b = SqlDialectBuilder::new(self.dialect);
        let by_id = QueryAst {
            action: QueryAction::Find,
            distinct: false,
            conditions: vec![ConditionNode {
                column: "{}".into(),
                operator: ComparisonOp::Eq,
                combinator: None,
            }],
            order_by: vec![],
            limit: None,
        };
        let all = QueryAst::new(QueryAction::Find);
        let sql_find_by_id = b.build_select("{}", "{}", &by_id).map_err(to_syn)?;
        let sql_exists = b.build_count("{}", &by_id).map_err(to_syn)?;
        let sql_delete = b.build_delete("{}", &by_id).map_err(to_syn)?;
        let sql_all = b.build_select("{}", "{}", &all).map_err(to_syn)?;
        let sql_count = b.build_count("{}", &all).map_err(to_syn)?;

        let table_raw = quote!(<#entity as #root::EntityMetadata>::TABLE_NAME);
        let id_col_raw = quote!(<#entity as #root::EntityMetadata>::ID_COLUMN);
        let columns_raw = quote!(<#entity as #root::EntityMetadata>::COLUMNS);

        let exec_save = exec_with(
            &root,
            quote! {
                let __q = #root::sqlx::query::<#db>(
                    <#entity as #root::BindFields<#db>>::UPSERT_SQL
                );
                <#entity as #root::BindFields<#db>>::bind_all(entity, __q)
            },
            quote!(execute),
        );

        let insert_body = if self.dialect == SqlDialect::Mysql {
            let exec_ins = exec_with(
                &root,
                quote! {
                    let __q = #root::sqlx::query::<#db>(
                        <#entity as #root::BindFields<#db>>::INSERT_SQL
                    );
                    <#entity as #root::BindFields<#db>>::bind_insert(entity, __q)
                },
                quote!(execute),
            );
            let exec_fetch_last = exec_with(
                &root,
                quote! {
                    #root::sqlx::query_as::<#db, #entity>(&__fetch_sql).bind(__last_id)
                },
                quote!(fetch_one),
            );
            quote! {
                let __res = { #exec_ins };
                if <#entity as #root::EntityMetadata>::AUTO_INCREMENT {
                    let __last_id = __res.last_insert_id() as i64;
                    let __cols = #dialect_tok.join_quoted_columns(#columns_raw);
                    let __table = #dialect_tok.quote_ident(#table_raw);
                    let __id_col = #dialect_tok.quote_ident(#id_col_raw);
                    let __fetch_sql = format!(#sql_find_by_id, __cols, __table, __id_col);
                    Ok({ #exec_fetch_last })
                } else {
                    Ok(::core::clone::Clone::clone(entity))
                }
            }
        } else {
            let exec_ins_ret = exec_with(
                &root,
                quote! {
                    let __q = #root::sqlx::query_as::<#db, #entity>(
                        <#entity as #root::BindFields<#db>>::INSERT_SQL
                    );
                    <#entity as #root::BindFields<#db>>::bind_insert_as(entity, __q)
                },
                quote!(fetch_one),
            );
            quote! {
                Ok({ #exec_ins_ret })
            }
        };

        let exec_find_by_id = exec_with(
            &root,
            quote!(#root::sqlx::query_as::<#db, #entity>(&sql).bind(id)),
            quote!(fetch_optional),
        );
        let exec_exists = exec_with(
            &root,
            quote!(#root::sqlx::query_scalar::<#db, i64>(&sql).bind(id)),
            quote!(fetch_one),
        );
        let exec_find_all = exec_with(
            &root,
            quote!(#root::sqlx::query_as::<#db, #entity>(&sql)),
            quote!(fetch_all),
        );
        let exec_count = exec_with(
            &root,
            quote!(#root::sqlx::query_scalar::<#db, i64>(&sql)),
            quote!(fetch_one),
        );
        let exec_delete_by_id = exec_with(
            &root,
            quote!(#root::sqlx::query::<#db>(&sql).bind(id)),
            quote!(execute),
        );
        let exec_delete_all = exec_with(
            &root,
            quote! {
                let mut __q = #root::sqlx::query::<#db>(&sql);
                for __id in ids {
                    __q = __q.bind(__id);
                }
                __q
            },
            quote!(execute),
        );
        let exec_paged_content = exec_with(
            &root,
            quote!(#root::sqlx::query_as::<#db, #entity>(&sql)),
            quote!(fetch_all),
        );
        let exec_paged_count = exec_with(
            &root,
            quote!(#root::sqlx::query_scalar::<#db, i64>(&count_sql)),
            quote!(fetch_one),
        );

        Ok(quote! {
            #vis struct #struct_ident {
                executor: #root::DbExecutor<#db>,
            }

            impl #struct_ident {
                #vis fn new(pool: #pool) -> Self {
                    Self { executor: #root::DbExecutor::Pool(pool) }
                }
                #vis fn from_tx(tx: &#root::Tx<#db>) -> Self {
                    Self { executor: #root::DbExecutor::Tx(::core::clone::Clone::clone(tx)) }
                }
                #vis fn pool(&self) -> ::core::option::Option<&#pool> {
                    self.executor.pool()
                }
            }

            impl #root::Repository<#entity, #id> for #struct_ident {}

            impl #root::CrudRepository<#entity, #id> for #struct_ident {
                async fn save(&self, entity: &#entity)
                    -> ::core::result::Result<#entity, #root::FerrisError>
                {
                    let _ = { #exec_save };
                    Ok(::core::clone::Clone::clone(entity))
                }

                async fn insert(&self, entity: &#entity)
                    -> ::core::result::Result<#entity, #root::FerrisError>
                {
                    #insert_body
                }

                async fn save_all(&self, entities: &[#entity])
                    -> ::core::result::Result<::std::vec::Vec<#entity>, #root::FerrisError>
                {
                    if entities.is_empty() {
                        return Ok(::std::vec::Vec::new());
                    }
                    match &self.executor {
                        #root::DbExecutor::Pool(__pool) => {
                            let __tx = #root::Tx::begin(__pool).await?;
                            let __tx_repo = Self::from_tx(&__tx);
                            let mut __out = ::std::vec::Vec::with_capacity(entities.len());
                            for __e in entities {
                                __out.push(__tx_repo.save(__e).await?);
                            }
                            __tx.commit().await?;
                            Ok(__out)
                        }
                        #root::DbExecutor::Tx(_) => {
                            let mut __out = ::std::vec::Vec::with_capacity(entities.len());
                            for __e in entities {
                                __out.push(self.save(__e).await?);
                            }
                            Ok(__out)
                        }
                    }
                }

                async fn find_by_id(&self, id: #id)
                    -> ::core::result::Result<::core::option::Option<#entity>, #root::FerrisError>
                {
                    let __cols = #dialect_tok.join_quoted_columns(#columns_raw);
                    let __table = #dialect_tok.quote_ident(#table_raw);
                    let __id_col = #dialect_tok.quote_ident(#id_col_raw);
                    let sql = format!(#sql_find_by_id, __cols, __table, __id_col);
                    Ok({ #exec_find_by_id })
                }

                async fn exists_by_id(&self, id: #id)
                    -> ::core::result::Result<bool, #root::FerrisError>
                {
                    let __table = #dialect_tok.quote_ident(#table_raw);
                    let __id_col = #dialect_tok.quote_ident(#id_col_raw);
                    let sql = format!(#sql_exists, __table, __id_col);
                    let n: i64 = { #exec_exists };
                    Ok(n > 0)
                }

                async fn find_all(&self)
                    -> ::core::result::Result<::std::vec::Vec<#entity>, #root::FerrisError>
                {
                    let __cols = #dialect_tok.join_quoted_columns(#columns_raw);
                    let __table = #dialect_tok.quote_ident(#table_raw);
                    let sql = format!(#sql_all, __cols, __table);
                    Ok({ #exec_find_all })
                }

                async fn count(&self)
                    -> ::core::result::Result<i64, #root::FerrisError>
                {
                    let __table = #dialect_tok.quote_ident(#table_raw);
                    let sql = format!(#sql_count, __table);
                    Ok({ #exec_count })
                }

                async fn delete_by_id(&self, id: #id)
                    -> ::core::result::Result<bool, #root::FerrisError>
                {
                    let __table = #dialect_tok.quote_ident(#table_raw);
                    let __id_col = #dialect_tok.quote_ident(#id_col_raw);
                    let sql = format!(#sql_delete, __table, __id_col);
                    let res = { #exec_delete_by_id };
                    Ok(res.rows_affected() > 0)
                }

                async fn delete_all_by_id(&self, ids: &[#id])
                    -> ::core::result::Result<u64, #root::FerrisError>
                {
                    if ids.is_empty() {
                        return Ok(0);
                    }
                    let __table = #dialect_tok.quote_ident(#table_raw);
                    let __id_col = #dialect_tok.quote_ident(#id_col_raw);
                    let __placeholders: ::std::vec::Vec<::std::string::String> = (1..=ids.len())
                        .map(|__i| #dialect_tok.placeholder(__i))
                        .collect();
                    let sql = format!(
                        "DELETE FROM {} WHERE {} IN ({})",
                        __table,
                        __id_col,
                        __placeholders.join(", ")
                    );
                    let res = { #exec_delete_all };
                    Ok(res.rows_affected())
                }
            }

            impl #root::PagingAndSortingRepository<#entity, #id> for #struct_ident {
                async fn find_all_paged(&self, pageable: #root::Pageable)
                    -> ::core::result::Result<#root::Page<#entity>, #root::FerrisError>
                {
                    let __cols = #dialect_tok.join_quoted_columns(#columns_raw);
                    let __table = #dialect_tok.quote_ident(#table_raw);
                    let mut sql = format!(#sql_all, __cols, __table);
                    if let ::core::option::Option::Some(sort) = &pageable.sort {
                        // allowlist: sort field must be a known entity column
                        if !#columns_raw.contains(&sort.field.as_str()) {
                            return Err(#root::FerrisError::QueryParseError(
                                format!("unknown sort column: {}", sort.field),
                            ));
                        }
                        let __sort_col = #dialect_tok.quote_ident(&sort.field);
                        sql.push_str(&format!(" ORDER BY {} {}", __sort_col, sort.direction.as_sql()));
                    }
                    sql.push_str(&format!(" LIMIT {} OFFSET {}", pageable.size, pageable.offset()));

                    let content = { #exec_paged_content };
                    let count_sql = format!(#sql_count, __table);
                    let total: i64 = { #exec_paged_count };
                    Ok(#root::Page::new(content, total, &pageable))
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
        root: &TokenStream,
    ) -> syn::Result<(TokenStream, Vec<TokenStream>)> {
        let sig = &f.sig;
        if sig.asyncness.is_none() {
            return Err(syn::Error::new_spanned(
                sig,
                "repository methods must be `async fn`",
            ));
        }
        let mut inputs = sig.inputs.iter();
        match inputs.next() {
            Some(FnArg::Receiver(_)) => {}
            _ => {
                return Err(syn::Error::new_spanned(
                    sig,
                    "expected `&self` as first parameter",
                ))
            }
        }
        let mut args: Vec<(Ident, Type)> = Vec::new();
        for a in inputs {
            match a {
                FnArg::Typed(pt) => match &*pt.pat {
                    Pat::Ident(pi) => args.push((pi.ident.clone(), (*pt.ty).clone())),
                    other => {
                        return Err(syn::Error::new_spanned(
                            other,
                            "expected simple identifier parameter",
                        ))
                    }
                },
                _ => unreachable!(),
            }
        }

        let (_, db, dialect_tok) = self.db_types(root);
        let entity = &self.entity;
        let table_raw = quote!(<#entity as #root::EntityMetadata>::TABLE_NAME);
        let columns_raw = quote!(<#entity as #root::EntityMetadata>::COLUMNS);
        let mut b = SqlDialectBuilder::new(self.dialect);
        let mut asserts = Vec::new();

        let body = if let QueryAction::CustomSql(raw) = &ast.action {
            let pageable_arg = if is_page_return(&sig.output)
                && args.last().and_then(|(_, ty)| last_ident(ty)).as_deref() == Some("Pageable")
            {
                args.pop().map(|(ident, _)| ident)
            } else {
                None
            };
            let arg_idents: Vec<&Ident> = args.iter().map(|(i, _)| i).collect();
            let binds = quote!( #( .bind(#arg_idents) )* );
            let trimmed_raw = raw.trim().trim_end_matches(';');
            let sql = b.rewrite_placeholders(trimmed_raw);

            if let Some(pageable) = pageable_arg {
                let page_item = match &sig.output {
                    ReturnType::Type(_, ty) => first_generic(ty)
                        .and_then(|ok| first_generic(&ok))
                        .ok_or_else(|| {
                            syn::Error::new_spanned(
                                &sig.ident,
                                "expected return type: Result<Page<T>, FerrisError>",
                            )
                        })?,
                    _ => {
                        return Err(syn::Error::new_spanned(
                            &sig.ident,
                            "expected return type: Result<Page<T>, FerrisError>",
                        ))
                    }
                };
                let count_sql = format!("SELECT COUNT(*) FROM ({sql}) AS __ferris_count");
                let exec_sel = exec_with(
                    root,
                    quote!(#root::sqlx::query_as::<#db, #page_item>(&__sql) #binds),
                    quote!(fetch_all),
                );
                let exec_cnt = exec_with(
                    root,
                    quote!(#root::sqlx::query_scalar::<#db, i64>(#count_sql) #binds),
                    quote!(fetch_one),
                );
                quote! {
                    let mut __sql = ::std::string::String::from(#sql);
                    if let ::core::option::Option::Some(__sort) = &#pageable.sort {
                        if !#columns_raw.contains(&__sort.field.as_str()) {
                            return Err(#root::FerrisError::QueryParseError(
                                format!("unknown sort column: {}", __sort.field),
                            ));
                        }
                        let __sort_col = #dialect_tok.quote_ident(&__sort.field);
                        __sql.push_str(&format!(" ORDER BY {} {}", __sort_col, __sort.direction.as_sql()));
                    }
                    __sql.push_str(&format!(" LIMIT {} OFFSET {}", #pageable.size, #pageable.offset()));
                    let __content = { #exec_sel };
                    let __total: i64 = { #exec_cnt };
                    Ok(#root::Page::new(__content, __total, &#pageable))
                }
            } else {
                match CustomKind::from_return(&sig.output, &sig.ident)? {
                    CustomKind::Many(t) => {
                        let exec = exec_with(
                            root,
                            quote!(#root::sqlx::query_as::<#db, #t>(#sql) #binds),
                            quote!(fetch_all),
                        );
                        quote! { Ok({ #exec }) }
                    }
                    CustomKind::Optional(t) => {
                        let exec = exec_with(
                            root,
                            quote!(#root::sqlx::query_as::<#db, #t>(#sql) #binds),
                            quote!(fetch_optional),
                        );
                        quote! { Ok({ #exec }) }
                    }
                    CustomKind::Affected => {
                        let exec = exec_with(
                            root,
                            quote!(#root::sqlx::query::<#db>(#sql) #binds),
                            quote!(execute),
                        );
                        quote! {
                            let res = { #exec };
                            Ok(res.rows_affected())
                        }
                    }
                    CustomKind::Scalar(t) => {
                        let exec = exec_with(
                            root,
                            quote!(#root::sqlx::query_scalar::<#db, #t>(#sql) #binds),
                            quote!(fetch_one),
                        );
                        quote! { Ok({ #exec }) }
                    }
                }
            }
        } else {
            // --- query derived from method name
            let pageable_arg = if ast.action == QueryAction::Find
                && is_page_return(&sig.output)
                && args.last().and_then(|(_, ty)| last_ident(ty)).as_deref() == Some("Pageable")
            {
                args.pop().map(|(ident, _)| ident)
            } else {
                None
            };

            if ast.param_count() != args.len() {
                return Err(syn::Error::new_spanned(
                    sig,
                    format!(
                        "`{}` expects {} parameter(s) from its name, {} declared",
                        sig.ident,
                        ast.param_count(),
                        args.len()
                    ),
                ));
            }

            // compile-time column validation (const assert)
            let entity_name = quote!(#entity).to_string();
            let cols = ast
                .conditions
                .iter()
                .map(|c| &c.column)
                .chain(ast.order_by.iter().map(|o| &o.column));
            for col in cols {
                let msg = format!(
                    "Column '{col}' does not exist on entity '{entity_name}' (method '{}')",
                    sig.ident
                );
                asserts.push(quote! {
                    const _: () = assert!(
                        #root::__private::has_column(
                            <#entity as #root::EntityMetadata>::COLUMNS, #col
                        ),
                        #msg
                    );
                });
            }

            let has_in = ast
                .conditions
                .iter()
                .any(|c| c.operator == ComparisonOp::In);
            let arg_idents: Vec<&Ident> = args.iter().map(|(i, _)| i).collect();

            if has_in {
                self.generate_dynamic_in_body(ast, &arg_idents, pageable_arg.as_ref(), root)
            } else {
                let bind_stmts = self.build_static_binds(ast, &arg_idents);
                if let Some(pageable) = pageable_arg {
                    let sql_sel = b
                        .build_select("{}", "{}", ast)
                        .map_err(|e| syn::Error::new_spanned(sig, e))?;
                    let sql_cnt = b
                        .build_count("{}", ast)
                        .map_err(|e| syn::Error::new_spanned(sig, e))?;
                    let exec_sel = exec_with(
                        root,
                        quote! {
                            let mut __q = #root::sqlx::query_as::<#db, #entity>(&__sql);
                            #bind_stmts
                            __q
                        },
                        quote!(fetch_all),
                    );
                    let exec_cnt = exec_with(
                        root,
                        quote! {
                            let mut __q = #root::sqlx::query_scalar::<#db, i64>(&__count_sql);
                            #bind_stmts
                            __q
                        },
                        quote!(fetch_one),
                    );
                    quote! {
                        let __cols = #dialect_tok.join_quoted_columns(#columns_raw);
                        let __table = #dialect_tok.quote_ident(#table_raw);
                        let mut __sql = format!(#sql_sel, __cols, __table);
                        if let ::core::option::Option::Some(__sort) = &#pageable.sort {
                            if !#columns_raw.contains(&__sort.field.as_str()) {
                                return Err(#root::FerrisError::QueryParseError(
                                    format!("unknown sort column: {}", __sort.field),
                                ));
                            }
                            let __sort_col = #dialect_tok.quote_ident(&__sort.field);
                            __sql.push_str(&format!(" ORDER BY {} {}", __sort_col, __sort.direction.as_sql()));
                        }
                        __sql.push_str(&format!(" LIMIT {} OFFSET {}", #pageable.size, #pageable.offset()));
                        let __content = { #exec_sel };
                        let __count_sql = format!(#sql_cnt, __table);
                        let __total: i64 = { #exec_cnt };
                        Ok(#root::Page::new(__content, __total, &#pageable))
                    }
                } else {
                    match ast.action {
                        QueryAction::Find | QueryAction::FindFirst => {
                            let sql = b
                                .build_select("{}", "{}", ast)
                                .map_err(|e| syn::Error::new_spanned(sig, e))?;
                            let fetch = if ast.action == QueryAction::Find {
                                quote!(fetch_all)
                            } else {
                                quote!(fetch_optional)
                            };
                            let exec = exec_with(
                                root,
                                quote! {
                                    let mut __q = #root::sqlx::query_as::<#db, #entity>(&__sql);
                                    #bind_stmts
                                    __q
                                },
                                fetch,
                            );
                            quote! {
                                let __cols = #dialect_tok.join_quoted_columns(#columns_raw);
                                let __table = #dialect_tok.quote_ident(#table_raw);
                                let __sql = format!(#sql, __cols, __table);
                                Ok({ #exec })
                            }
                        }
                        QueryAction::Count | QueryAction::Exists => {
                            let sql = b
                                .build_count("{}", ast)
                                .map_err(|e| syn::Error::new_spanned(sig, e))?;
                            let tail = if ast.action == QueryAction::Count {
                                quote!(Ok(__n))
                            } else {
                                quote!(Ok(__n > 0))
                            };
                            let exec = exec_with(
                                root,
                                quote! {
                                    let mut __q = #root::sqlx::query_scalar::<#db, i64>(&__sql);
                                    #bind_stmts
                                    __q
                                },
                                quote!(fetch_one),
                            );
                            quote! {
                                let __table = #dialect_tok.quote_ident(#table_raw);
                                let __sql = format!(#sql, __table);
                                let __n: i64 = { #exec };
                                #tail
                            }
                        }
                        QueryAction::Delete => {
                            let sql = b
                                .build_delete("{}", ast)
                                .map_err(|e| syn::Error::new_spanned(sig, e))?;
                            let exec = exec_with(
                                root,
                                quote! {
                                    let mut __q = #root::sqlx::query::<#db>(&__sql);
                                    #bind_stmts
                                    __q
                                },
                                quote!(execute),
                            );
                            quote! {
                                let __table = #dialect_tok.quote_ident(#table_raw);
                                let __sql = format!(#sql, __table);
                                let __res = { #exec };
                                Ok(__res.rows_affected())
                            }
                        }
                        QueryAction::CustomSql(_) => unreachable!(),
                    }
                }
            }
        };

        Ok((quote! { #sig { #body } }, asserts))
    }

    fn build_static_binds(&self, ast: &QueryAst, args: &[&Ident]) -> TokenStream {
        let mut stmts = Vec::new();
        let mut idx = 0usize;
        for c in &ast.conditions {
            match c.operator {
                ComparisonOp::IsNull | ComparisonOp::IsNotNull => {}
                ComparisonOp::Between => {
                    let a = args[idx];
                    let b = args[idx + 1];
                    idx += 2;
                    stmts.push(quote! { __q = __q.bind(#a).bind(#b); });
                }
                ComparisonOp::StartsWith => {
                    let a = args[idx];
                    idx += 1;
                    stmts.push(quote! { __q = __q.bind(format!("{}%", #a)); });
                }
                ComparisonOp::EndsWith => {
                    let a = args[idx];
                    idx += 1;
                    stmts.push(quote! { __q = __q.bind(format!("%{}", #a)); });
                }
                ComparisonOp::Containing => {
                    let a = args[idx];
                    idx += 1;
                    stmts.push(quote! { __q = __q.bind(format!("%{}%", #a)); });
                }
                _ => {
                    let a = args[idx];
                    idx += 1;
                    stmts.push(quote! { __q = __q.bind(#a); });
                }
            }
        }
        quote! { #( #stmts )* }
    }

    fn generate_dynamic_in_body(
        &self,
        ast: &QueryAst,
        args: &[&Ident],
        pageable_arg: Option<&Ident>,
        root: &TokenStream,
    ) -> TokenStream {
        let (_, db, dialect_tok) = self.db_types(root);
        let entity = &self.entity;
        let table_raw = quote!(<#entity as #root::EntityMetadata>::TABLE_NAME);
        let columns_raw = quote!(<#entity as #root::EntityMetadata>::COLUMNS);

        let mut empty_guards = Vec::new();
        let mut where_stmts = Vec::new();
        let mut bind_stmts = Vec::new();
        let mut arg_idx = 0usize;

        let empty_return = if let Some(pageable) = pageable_arg {
            quote!(return Ok(#root::Page::new(::std::vec::Vec::new(), 0, &#pageable));)
        } else {
            match ast.action {
                QueryAction::Find => quote!(return Ok(::std::vec::Vec::new());),
                QueryAction::FindFirst => quote!(return Ok(::core::option::Option::None);),
                QueryAction::Count => quote!(return Ok(0);),
                QueryAction::Exists => quote!(return Ok(false);),
                QueryAction::Delete => quote!(return Ok(0);),
                QueryAction::CustomSql(_) => unreachable!(),
            }
        };

        for c in &ast.conditions {
            let quoted_col = self.dialect.quote_ident(&c.column);
            match c.operator {
                ComparisonOp::In => {
                    let a = args[arg_idx];
                    arg_idx += 1;
                    empty_guards.push(quote! {
                        if #a.is_empty() {
                            #empty_return
                        }
                    });
                    where_stmts.push(quote! {
                        let mut __phs = ::std::vec::Vec::with_capacity(#a.len());
                        for _ in 0..#a.len() {
                            __p += 1;
                            __phs.push(#dialect_tok.placeholder(__p));
                        }
                        __where.push_str(&format!("{} IN ({})", #quoted_col, __phs.join(", ")));
                    });
                    bind_stmts.push(quote! {
                        for __v in #a {
                            __q = __q.bind(__v);
                        }
                    });
                }
                ComparisonOp::IsNull => {
                    where_stmts.push(quote! {
                        __where.push_str(&format!("{} IS NULL", #quoted_col));
                    });
                }
                ComparisonOp::IsNotNull => {
                    where_stmts.push(quote! {
                        __where.push_str(&format!("{} IS NOT NULL", #quoted_col));
                    });
                }
                ComparisonOp::Between => {
                    let a = args[arg_idx];
                    let b = args[arg_idx + 1];
                    arg_idx += 2;
                    where_stmts.push(quote! {
                        __p += 1;
                        let __p1 = #dialect_tok.placeholder(__p);
                        __p += 1;
                        let __p2 = #dialect_tok.placeholder(__p);
                        __where.push_str(&format!("{} BETWEEN {} AND {}", #quoted_col, __p1, __p2));
                    });
                    bind_stmts.push(quote! { __q = __q.bind(#a).bind(#b); });
                }
                ComparisonOp::IgnoreCase => {
                    let a = args[arg_idx];
                    arg_idx += 1;
                    where_stmts.push(quote! {
                        __p += 1;
                        __where.push_str(&format!("LOWER({}) = LOWER({})", #quoted_col, #dialect_tok.placeholder(__p)));
                    });
                    bind_stmts.push(quote! { __q = __q.bind(#a); });
                }
                ComparisonOp::StartsWith | ComparisonOp::EndsWith | ComparisonOp::Containing => {
                    let a = args[arg_idx];
                    arg_idx += 1;
                    where_stmts.push(quote! {
                        __p += 1;
                        __where.push_str(&format!("{} LIKE {}", #quoted_col, #dialect_tok.placeholder(__p)));
                    });
                    let fmt_expr = match c.operator {
                        ComparisonOp::StartsWith => quote!(format!("{}%", #a)),
                        ComparisonOp::EndsWith => quote!(format!("%{}", #a)),
                        ComparisonOp::Containing => quote!(format!("%{}%", #a)),
                        _ => unreachable!(),
                    };
                    bind_stmts.push(quote! { __q = __q.bind(#fmt_expr); });
                }
                op => {
                    let a = args[arg_idx];
                    arg_idx += 1;
                    let sql_op = match op {
                        ComparisonOp::Eq => "=",
                        ComparisonOp::Neq => "<>",
                        ComparisonOp::Like => "LIKE",
                        ComparisonOp::Gt => ">",
                        ComparisonOp::Gte => ">=",
                        ComparisonOp::Lt => "<",
                        ComparisonOp::Lte => "<=",
                        _ => unreachable!(),
                    };
                    where_stmts.push(quote! {
                        __p += 1;
                        __where.push_str(&format!("{} {} {}", #quoted_col, #sql_op, #dialect_tok.placeholder(__p)));
                    });
                    bind_stmts.push(quote! { __q = __q.bind(#a); });
                }
            }
            if let Some(l) = c.combinator {
                let comb = match l {
                    LogicalOp::And => " AND ",
                    LogicalOp::Or => " OR ",
                };
                where_stmts.push(quote! { __where.push_str(#comb); });
            }
        }

        let order_tail = if ast.order_by.is_empty() {
            String::new()
        } else {
            let parts: Vec<String> = ast
                .order_by
                .iter()
                .map(|o| {
                    format!(
                        "{} {}",
                        self.dialect.quote_ident(&o.column),
                        o.direction.as_sql()
                    )
                })
                .collect();
            format!(" ORDER BY {}", parts.join(", "))
        };
        let limit_tail = match ast.limit {
            Some(n) => format!(" LIMIT {n}"),
            None => String::new(),
        };
        let distinct_kw = if ast.distinct { "DISTINCT " } else { "" };

        let build_where = quote! {
            #( #empty_guards )*
            let mut __where = ::std::string::String::from(" WHERE ");
            let mut __p: usize = 0;
            #( #where_stmts )*
        };

        if let Some(pageable) = pageable_arg {
            let exec_sel = exec_with(
                root,
                quote! {
                    let mut __q = #root::sqlx::query_as::<#db, #entity>(&__sql);
                    #( #bind_stmts )*
                    __q
                },
                quote!(fetch_all),
            );
            let exec_cnt = exec_with(
                root,
                quote! {
                    let mut __q = #root::sqlx::query_scalar::<#db, i64>(&__count_sql);
                    #( #bind_stmts )*
                    __q
                },
                quote!(fetch_one),
            );
            quote! {
                #build_where
                let __cols = #dialect_tok.join_quoted_columns(#columns_raw);
                let __table = #dialect_tok.quote_ident(#table_raw);
                let mut __sql = format!("SELECT {}{} FROM {}{}{}", #distinct_kw, __cols, __table, __where, #order_tail);
                if let ::core::option::Option::Some(__sort) = &#pageable.sort {
                    if !#columns_raw.contains(&__sort.field.as_str()) {
                        return Err(#root::FerrisError::QueryParseError(
                            format!("unknown sort column: {}", __sort.field),
                        ));
                    }
                    let __sort_col = #dialect_tok.quote_ident(&__sort.field);
                    __sql.push_str(&format!(" ORDER BY {} {}", __sort_col, __sort.direction.as_sql()));
                }
                __sql.push_str(&format!(" LIMIT {} OFFSET {}", #pageable.size, #pageable.offset()));
                let __content = { #exec_sel };
                let __count_sql = format!("SELECT COUNT(*) FROM {}{}", __table, __where);
                let __total: i64 = { #exec_cnt };
                Ok(#root::Page::new(__content, __total, &#pageable))
            }
        } else {
            match ast.action {
                QueryAction::Find | QueryAction::FindFirst => {
                    let fetch = if ast.action == QueryAction::Find {
                        quote!(fetch_all)
                    } else {
                        quote!(fetch_optional)
                    };
                    let exec = exec_with(
                        root,
                        quote! {
                            let mut __q = #root::sqlx::query_as::<#db, #entity>(&__sql);
                            #( #bind_stmts )*
                            __q
                        },
                        fetch,
                    );
                    quote! {
                        #build_where
                        let __cols = #dialect_tok.join_quoted_columns(#columns_raw);
                        let __table = #dialect_tok.quote_ident(#table_raw);
                        let __sql = format!(
                            "SELECT {}{} FROM {}{}{}{}",
                            #distinct_kw, __cols, __table, __where, #order_tail, #limit_tail
                        );
                        Ok({ #exec })
                    }
                }
                QueryAction::Count | QueryAction::Exists => {
                    let tail = if ast.action == QueryAction::Count {
                        quote!(Ok(__n))
                    } else {
                        quote!(Ok(__n > 0))
                    };
                    let exec = exec_with(
                        root,
                        quote! {
                            let mut __q = #root::sqlx::query_scalar::<#db, i64>(&__sql);
                            #( #bind_stmts )*
                            __q
                        },
                        quote!(fetch_one),
                    );
                    quote! {
                        #build_where
                        let __table = #dialect_tok.quote_ident(#table_raw);
                        let __sql = format!("SELECT COUNT(*) FROM {}{}", __table, __where);
                        let __n: i64 = { #exec };
                        #tail
                    }
                }
                QueryAction::Delete => {
                    let exec = exec_with(
                        root,
                        quote! {
                            let mut __q = #root::sqlx::query::<#db>(&__sql);
                            #( #bind_stmts )*
                            __q
                        },
                        quote!(execute),
                    );
                    quote! {
                        #build_where
                        let __table = #dialect_tok.quote_ident(#table_raw);
                        let __sql = format!("DELETE FROM {}{}", __table, __where);
                        let __res = { #exec };
                        Ok(__res.rows_affected())
                    }
                }
                QueryAction::CustomSql(_) => unreachable!(),
            }
        }
    }
}

fn to_syn(e: crate::lexer::ParseError) -> syn::Error {
    syn::Error::new(proc_macro2::Span::call_site(), e)
}
