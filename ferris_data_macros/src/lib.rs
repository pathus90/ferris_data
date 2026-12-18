//! Procedural macros for `ferris_data` (compile-time).
//!
//! * `#[derive(Entity)]`  → `EntityMetadata` + `BindFields<DB>`
//! * `#[repository(entity = User, id = i64, dialect = "sqlite")]` on a trait → `<Trait>Impl` struct
//! * `#[query("SELECT ...")]` on a trait method → raw SQL query

mod ast;
mod codegen;
mod entity;
mod lexer;
mod sql_builder;

use ast::QueryAst;
use codegen::RustCodeGenerator;
use entity::EntityInspector;
use ferris_data_core::SqlDialect;
use lexer::MethodDslLexer;
use proc_macro::TokenStream;
use proc_macro2::TokenStream as TokenStream2;
use quote::ToTokens;
use syn::{
    parse::Parser, parse_macro_input, punctuated::Punctuated, DeriveInput, Expr, ExprLit,
    ItemTrait, Lit, LitStr, MetaNameValue, Token, TraitItem, TraitItemFn, Type,
};

#[proc_macro_derive(Entity, attributes(entity, id, auto_increment, column))]
pub fn derive_entity(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    match EntityInspector::parse(&input) {
        Ok(inspector) => RustCodeGenerator::generate_entity_impl(&inspector).into(),
        Err(e) => e.to_compile_error().into(),
    }
}

#[proc_macro_attribute]
pub fn repository(args: TokenStream, item: TokenStream) -> TokenStream {
    match expand_repository(args.into(), item.into()) {
        Ok(ts) => ts.into(),
        Err(e) => e.to_compile_error().into(),
    }
}

/// Marker attribute: `#[repository]` reads and strips this attribute from trait methods.
#[proc_macro_attribute]
pub fn query(_args: TokenStream, item: TokenStream) -> TokenStream {
    item
}

struct RepositoryArgs {
    entity: Type,
    id: Type,
    dialect: SqlDialect,
}

impl RepositoryArgs {
    fn parse(args: TokenStream2) -> syn::Result<Self> {
        let span_err = |m: &str| syn::Error::new(proc_macro2::Span::call_site(), m.to_string());
        let list = Punctuated::<MetaNameValue, Token![,]>::parse_terminated.parse2(args)?;
        let (mut entity, mut id, mut dialect) = (None, None, SqlDialect::Sqlite);
        for nv in list {
            let key = nv
                .path
                .get_ident()
                .map(|i| i.to_string())
                .unwrap_or_default();
            match key.as_str() {
                "entity" => entity = Some(syn::parse2::<Type>(nv.value.to_token_stream())?),
                "id" => id = Some(syn::parse2::<Type>(nv.value.to_token_stream())?),
                "dialect" => {
                    if let Expr::Lit(ExprLit {
                        lit: Lit::Str(s), ..
                    }) = &nv.value
                    {
                        dialect = SqlDialect::from_name(&s.value()).ok_or_else(|| {
                            syn::Error::new_spanned(
                                s,
                                "dialect must be \"postgres\", \"sqlite\", or \"mysql\"",
                            )
                        })?;
                    } else {
                        return Err(syn::Error::new_spanned(
                            &nv.value,
                            "expected dialect = \"...\"",
                        ));
                    }
                }
                _ => {
                    return Err(syn::Error::new_spanned(
                        &nv.path,
                        "unknown key (expected entity, id, or dialect)",
                    ))
                }
            }
        }
        Ok(Self {
            entity: entity.ok_or_else(|| span_err("`entity = Type` is required"))?,
            id: id.ok_or_else(|| span_err("`id = Type` is required"))?,
            dialect,
        })
    }
}

/// Extracts (and removes) `#[query("...")]` from a method.
fn take_query_attr(m: &mut TraitItemFn) -> syn::Result<Option<String>> {
    let mut sql = None;
    let mut err = None;
    m.attrs.retain(|a| {
        if a.path().is_ident("query") {
            match a.parse_args::<LitStr>() {
                Ok(l) => sql = Some(l.value()),
                Err(e) => err = Some(e),
            }
            false
        } else {
            true
        }
    });
    match err {
        Some(e) => Err(e),
        None => Ok(sql),
    }
}

fn expand_repository(args: TokenStream2, item: TokenStream2) -> syn::Result<TokenStream2> {
    let cfg = RepositoryArgs::parse(args)?;
    let mut tr: ItemTrait = syn::parse2(item)?;

    let mut asts: Vec<QueryAst> = Vec::new();
    for it in &mut tr.items {
        if let TraitItem::Fn(m) = it {
            let ast = match take_query_attr(m)? {
                Some(sql) => QueryAst::custom(sql),
                None => MethodDslLexer::parse(&m.sig.ident.to_string())
                    .map_err(|e| syn::Error::new_spanned(&m.sig.ident, e))?,
            };
            asts.push(ast);
        }
    }

    RustCodeGenerator::new(cfg.entity, cfg.id, cfg.dialect).generate_repository_impl(&tr, &asts)
}
