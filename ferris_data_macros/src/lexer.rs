//! Lexer and parser for the method-name query DSL: `find_first_by_name_and_age_gt_order_by_age_desc`.
//!
//! Column names use `snake_case`. Known limitation: a column name cannot contain
//! a standalone DSL keyword (`and`, `or`, `in`, `not`, `gt`, `like`, ...).

use crate::ast::*;
use ferris_data_core::Direction;
use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub struct ParseError(pub String);

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum DslToken {
    Action(QueryAction),
    Distinct,
    Limit(usize),
    Word(String),
    Op(ComparisonOp),
    Logic(LogicalOp),
    OrderBy,
    Dir(Direction),
}

pub struct MethodDslLexer;

fn starts(words: &[&str], i: usize, pat: &[&str]) -> bool {
    words.len() >= i + pat.len() && words[i..i + pat.len()] == *pat
}

impl MethodDslLexer {
    pub fn tokenize(method_name: &str) -> Result<Vec<DslToken>, ParseError> {
        let words: Vec<&str> = method_name.split('_').filter(|w| !w.is_empty()).collect();

        let mut tokens = Vec::new();
        let mut i = 0;

        // Prefix parsing:
        // find_top_<n>_by_, find_distinct_by_, find_first_by_, find_by_, count_by_, exists_by_, delete_by_
        let mut found = false;
        if words.len() >= 4 && words[0] == "find" && words[1] == "top" && words[3] == "by" {
            let n: usize = words[2].parse().map_err(|_| {
                ParseError(format!(
                    "method `{method_name}`: expected positive integer after `find_top_`"
                ))
            })?;
            if n == 0 {
                return Err(ParseError(format!(
                    "method `{method_name}`: `find_top_<n>_by_` requires n >= 1"
                )));
            }
            tokens.push(DslToken::Action(QueryAction::Find));
            tokens.push(DslToken::Limit(n));
            i = 4;
            found = true;
        } else if starts(&words, 0, &["find", "distinct", "by"]) {
            tokens.push(DslToken::Action(QueryAction::Find));
            tokens.push(DslToken::Distinct);
            i = 3;
            found = true;
        } else {
            let actions: [(&[&str], QueryAction); 5] = [
                (&["find", "first", "by"], QueryAction::FindFirst),
                (&["find", "by"], QueryAction::Find),
                (&["count", "by"], QueryAction::Count),
                (&["exists", "by"], QueryAction::Exists),
                (&["delete", "by"], QueryAction::Delete),
            ];
            for (pat, action) in actions {
                if starts(&words, 0, pat) {
                    tokens.push(DslToken::Action(action));
                    i = pat.len();
                    found = true;
                    break;
                }
            }
        }
        if !found {
            return Err(ParseError(format!(
                "method `{method_name}`: expected prefix among find_by, find_first_by, find_top_<n>_by, find_distinct_by, count_by, exists_by, delete_by (or use #[query(\"...\")])"
            )));
        }

        // (pattern, token)
        let table: [(&[&str], DslToken); 21] = [
            (
                &["is", "not", "null"],
                DslToken::Op(ComparisonOp::IsNotNull),
            ),
            (&["is", "null"], DslToken::Op(ComparisonOp::IsNull)),
            (&["ignore", "case"], DslToken::Op(ComparisonOp::IgnoreCase)),
            (&["starts", "with"], DslToken::Op(ComparisonOp::StartsWith)),
            (&["ends", "with"], DslToken::Op(ComparisonOp::EndsWith)),
            (&["order", "by"], DslToken::OrderBy),
            (&["containing"], DslToken::Op(ComparisonOp::Containing)),
            (&["and"], DslToken::Logic(LogicalOp::And)),
            (&["or"], DslToken::Logic(LogicalOp::Or)),
            (&["between"], DslToken::Op(ComparisonOp::Between)),
            (&["like"], DslToken::Op(ComparisonOp::Like)),
            (&["gte"], DslToken::Op(ComparisonOp::Gte)),
            (&["gt"], DslToken::Op(ComparisonOp::Gt)),
            (&["lte"], DslToken::Op(ComparisonOp::Lte)),
            (&["lt"], DslToken::Op(ComparisonOp::Lt)),
            (&["in"], DslToken::Op(ComparisonOp::In)),
            (&["not"], DslToken::Op(ComparisonOp::Neq)),
            (&["neq"], DslToken::Op(ComparisonOp::Neq)),
            (&["asc"], DslToken::Dir(Direction::Asc)),
            (&["desc"], DslToken::Dir(Direction::Desc)),
            (&["eq"], DslToken::Op(ComparisonOp::Eq)),
        ];

        'outer: while i < words.len() {
            for (pat, tok) in &table {
                if starts(&words, i, pat) {
                    tokens.push(tok.clone());
                    i += pat.len();
                    continue 'outer;
                }
            }
            tokens.push(DslToken::Word(words[i].to_string()));
            i += 1;
        }
        Ok(tokens)
    }

    /// Tokenizes a method name and builds its `QueryAst`.
    pub fn parse(method_name: &str) -> Result<QueryAst, ParseError> {
        let tokens = Self::tokenize(method_name)?;
        let mut it = tokens.into_iter().peekable();

        let action = match it.next() {
            Some(DslToken::Action(a)) => a,
            _ => return Err(ParseError("missing query action".into())),
        };
        let mut ast = QueryAst::new(action.clone());

        while let Some(tok) = it.peek() {
            match tok {
                DslToken::Distinct => {
                    ast.distinct = true;
                    it.next();
                }
                DslToken::Limit(n) => {
                    ast.limit = Some(*n);
                    it.next();
                }
                _ => break,
            }
        }

        // --- conditions ---
        loop {
            let mut words = Vec::new();
            while let Some(DslToken::Word(w)) = it.peek() {
                words.push(w.clone());
                it.next();
            }
            if words.is_empty() {
                return Err(ParseError(format!(
                    "`{method_name}`: expected column name in condition"
                )));
            }
            let column = words.join("_");
            let operator = match it.peek() {
                Some(DslToken::Op(op)) => {
                    let op = *op;
                    it.next();
                    op
                }
                _ => ComparisonOp::Eq,
            };
            match it.peek() {
                Some(DslToken::Logic(l)) => {
                    let l = *l;
                    it.next();
                    ast.conditions.push(ConditionNode {
                        column,
                        operator,
                        combinator: Some(l),
                    });
                }
                _ => {
                    ast.conditions.push(ConditionNode {
                        column,
                        operator,
                        combinator: None,
                    });
                    break;
                }
            }
        }

        // --- order by ---
        if matches!(it.peek(), Some(DslToken::OrderBy)) {
            it.next();
            loop {
                let mut words = Vec::new();
                while let Some(DslToken::Word(w)) = it.peek() {
                    words.push(w.clone());
                    it.next();
                }
                if words.is_empty() {
                    return Err(ParseError(format!(
                        "`{method_name}`: expected column name after order_by"
                    )));
                }
                let direction = match it.peek() {
                    Some(DslToken::Dir(d)) => {
                        let d = *d;
                        it.next();
                        d
                    }
                    _ => Direction::Asc,
                };
                ast.order_by.push(OrderClause {
                    column: words.join("_"),
                    direction,
                });
                if it.peek().is_none() {
                    break;
                }
            }
        }

        if it.peek().is_some() {
            return Err(ParseError(format!(
                "`{method_name}`: unexpected trailing tokens"
            )));
        }

        if action == QueryAction::FindFirst {
            ast.limit = Some(1);
        }
        Ok(ast)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_complexe() {
        let ast = MethodDslLexer::parse("find_by_name_and_age_gte_order_by_age_desc").unwrap();
        assert_eq!(ast.action, QueryAction::Find);
        assert_eq!(ast.conditions.len(), 2);
        assert_eq!(ast.conditions[0].combinator, Some(LogicalOp::And));
        assert_eq!(ast.conditions[1].operator, ComparisonOp::Gte);
        assert_eq!(ast.order_by[0].direction, Direction::Desc);
        assert_eq!(ast.param_count(), 2);
    }

    #[test]
    fn colonne_composee_et_first() {
        let ast = MethodDslLexer::parse("find_first_by_created_at_is_null").unwrap();
        assert_eq!(ast.limit, Some(1));
        assert_eq!(ast.conditions[0].column, "created_at");
        assert_eq!(ast.conditions[0].operator, ComparisonOp::IsNull);
    }

    #[test]
    fn prefixe_invalide() {
        assert!(MethodDslLexer::parse("get_all").is_err());
    }

    #[test]
    fn multi_column_order_by_and_default_asc() {
        let ast = MethodDslLexer::parse("find_by_role_order_by_last_name_first_name_desc").unwrap();
        assert_eq!(ast.conditions.len(), 1);
        assert_eq!(ast.conditions[0].column, "role");
        assert_eq!(ast.order_by.len(), 1);
        assert_eq!(ast.order_by[0].column, "last_name_first_name");
        assert_eq!(ast.order_by[0].direction, Direction::Desc);

        let ast2 = MethodDslLexer::parse("find_by_role_order_by_last_name_asc_age_desc").unwrap();
        assert_eq!(ast2.order_by.len(), 2);
        assert_eq!(ast2.order_by[0].column, "last_name");
        assert_eq!(ast2.order_by[0].direction, Direction::Asc);
        assert_eq!(ast2.order_by[1].column, "age");
        assert_eq!(ast2.order_by[1].direction, Direction::Desc);
    }

    #[test]
    fn between_and_null_arities() {
        let ast = MethodDslLexer::parse("count_by_age_between_and_deleted_at_is_not_null").unwrap();
        assert_eq!(ast.action, QueryAction::Count);
        assert_eq!(ast.param_count(), 2);
        assert_eq!(ast.conditions[0].operator, ComparisonOp::Between);
        assert_eq!(ast.conditions[1].operator, ComparisonOp::IsNotNull);
    }

    #[test]
    fn rejects_missing_column_or_trailing_tokens() {
        assert!(MethodDslLexer::parse("find_by_").is_err());
        assert!(MethodDslLexer::parse("find_by_name_order_by_").is_err());
        assert!(MethodDslLexer::parse("find_by_name_and_").is_err());
    }

    #[test]
    fn parses_top_n_distinct_and_string_modifiers() {
        let top = MethodDslLexer::parse("find_top_5_by_age_gte_order_by_age_desc").unwrap();
        assert_eq!(top.action, QueryAction::Find);
        assert_eq!(top.limit, Some(5));
        assert!(!top.distinct);

        let distinct = MethodDslLexer::parse("find_distinct_by_name_ignore_case").unwrap();
        assert!(distinct.distinct);
        assert_eq!(distinct.conditions[0].column, "name");
        assert_eq!(distinct.conditions[0].operator, ComparisonOp::IgnoreCase);

        let pat =
            MethodDslLexer::parse("find_by_name_starts_with_and_email_ends_with_or_bio_containing")
                .unwrap();
        assert_eq!(pat.conditions.len(), 3);
        assert_eq!(pat.conditions[0].operator, ComparisonOp::StartsWith);
        assert_eq!(pat.conditions[1].operator, ComparisonOp::EndsWith);
        assert_eq!(pat.conditions[2].operator, ComparisonOp::Containing);
        assert_eq!(pat.param_count(), 3);

        assert!(MethodDslLexer::parse("find_top_0_by_name").is_err());
        assert!(MethodDslLexer::parse("find_top_abc_by_name").is_err());
    }
}
