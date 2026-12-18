//! Inspection of a struct annotated with `#[derive(Entity)]`.

use syn::{Data, DeriveInput, Fields, Ident, LitStr, Type};

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct FieldMeta {
    pub rust_name: Ident,
    pub column_name: String,
    pub rust_type: Type,
    pub is_primary_key: bool,
    pub is_auto_increment: bool,
}

#[derive(Debug, Clone)]
pub struct EntityInspector {
    pub struct_name: Ident,
    pub table_name: String,
    pub id_field: FieldMeta,
    pub fields: Vec<FieldMeta>,
}

fn to_snake_case(s: &str) -> String {
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if c.is_uppercase() {
            if i != 0 {
                out.push('_');
            }
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

impl EntityInspector {
    pub fn parse(input: &DeriveInput) -> syn::Result<Self> {
        let struct_name = input.ident.clone();
        let mut table_name = None;

        for attr in &input.attrs {
            if attr.path().is_ident("entity") {
                attr.parse_nested_meta(|meta| {
                    if meta.path.is_ident("table") {
                        let v: LitStr = meta.value()?.parse()?;
                        table_name = Some(v.value());
                        Ok(())
                    } else {
                        Err(meta.error("unknown attribute, expected: table = \"...\""))
                    }
                })?;
            }
        }
        let table_name =
            table_name.unwrap_or_else(|| format!("{}s", to_snake_case(&struct_name.to_string())));

        let named = match &input.data {
            Data::Struct(s) => match &s.fields {
                Fields::Named(n) => n,
                _ => {
                    return Err(syn::Error::new_spanned(
                        input,
                        "Entity requires a struct with named fields",
                    ))
                }
            },
            _ => {
                return Err(syn::Error::new_spanned(
                    input,
                    "Entity can only be derived for structs",
                ))
            }
        };

        let mut fields = Vec::new();
        for f in &named.named {
            let rust_name = f.ident.clone().expect("named field");
            let mut column_name = rust_name.to_string();
            let mut is_pk = false;
            let mut is_ai = false;
            for attr in &f.attrs {
                if attr.path().is_ident("id") {
                    is_pk = true;
                } else if attr.path().is_ident("auto_increment") {
                    is_ai = true;
                } else if attr.path().is_ident("column") {
                    attr.parse_nested_meta(|meta| {
                        if meta.path.is_ident("name") {
                            let v: LitStr = meta.value()?.parse()?;
                            column_name = v.value();
                            Ok(())
                        } else {
                            Err(meta.error("expected: #[column(name = \"...\")]"))
                        }
                    })?;
                }
            }
            fields.push(FieldMeta {
                rust_name,
                column_name,
                rust_type: f.ty.clone(),
                is_primary_key: is_pk,
                is_auto_increment: is_ai,
            });
        }

        if !fields.iter().any(|f| f.is_primary_key) {
            if let Some(f) = fields.iter_mut().find(|f| f.rust_name == "id") {
                f.is_primary_key = true;
            }
        }
        let pks: Vec<&FieldMeta> = fields.iter().filter(|f| f.is_primary_key).collect();
        let id_field = match pks.as_slice() {
            [one] => (*one).clone(),
            [] => {
                return Err(syn::Error::new_spanned(
                    input,
                    "no primary key found: add #[id] on a field (or name it `id`)",
                ))
            }
            _ => {
                return Err(syn::Error::new_spanned(
                    input,
                    "composite primary keys are not supported: only one #[id] is allowed",
                ))
            }
        };

        Ok(Self {
            struct_name,
            table_name,
            id_field,
            fields,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use syn::parse_quote;

    #[test]
    fn defaults_table_name_and_implicit_id() {
        let input: DeriveInput = parse_quote! {
            struct BlogPost {
                id: i64,
                title: String,
            }
        };
        let e = EntityInspector::parse(&input).unwrap();
        assert_eq!(e.table_name, "blog_posts");
        assert_eq!(e.id_field.column_name, "id");
        assert_eq!(e.fields.len(), 2);
    }

    #[test]
    fn custom_table_id_and_column_name() {
        let input: DeriveInput = parse_quote! {
            #[entity(table = "accounts")]
            struct Account {
                #[id]
                #[column(name = "account_id")]
                uid: i64,
                #[column(name = "full_name")]
                name: String,
            }
        };
        let e = EntityInspector::parse(&input).unwrap();
        assert_eq!(e.table_name, "accounts");
        assert_eq!(e.id_field.column_name, "account_id");
        assert_eq!(e.fields[1].column_name, "full_name");
    }

    #[test]
    fn rejects_missing_primary_key() {
        let input: DeriveInput = parse_quote! {
            struct NoPk {
                name: String,
            }
        };
        assert!(EntityInspector::parse(&input).is_err());
    }

    #[test]
    fn rejects_composite_primary_key() {
        let input: DeriveInput = parse_quote! {
            struct CompositePk {
                #[id]
                a: i64,
                #[id]
                b: i64,
            }
        };
        assert!(EntityInspector::parse(&input).is_err());
    }

    #[test]
    fn rejects_tuple_struct_and_enum() {
        let tuple: DeriveInput = parse_quote! { struct Tuple(i64); };
        assert!(EntityInspector::parse(&tuple).is_err());

        let en: DeriveInput = parse_quote! { enum Kind { A, B } };
        assert!(EntityInspector::parse(&en).is_err());
    }
}
