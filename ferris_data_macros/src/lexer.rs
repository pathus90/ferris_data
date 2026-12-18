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

        let actions: [(&[&str], QueryAction); 5] = [
            (&["find", "first", "by"], QueryAction::FindFirst),
            (&["find", "by"], QueryAction::Find),
            (&["count", "by"], QueryAction::Count),
            (&["exists", "by"], QueryAction::Exists),
            (&["delete", "by"], QueryAction::Delete),
        ];

        let mut tokens = Vec::new();
        let mut i = 0;

        let mut found = false;
        for (pat, action) in actions {
            if starts(&words, 0, pat) {
                tokens.push(DslToken::Action(action));
                i = pat.len();
                found = true;
                break;
            }
        }
        if !found {
            return Err(ParseError(format!(
                "méthode `{method_name}` : préfixe attendu parmi find_by, find_first_by, count_by, exists_by, delete_by (ou utilisez #[query(\"...\")])"
            )));
        }

        // (pattern, token)
        let table: [(&[&str], DslToken); 17] = [
            (&["is", "not", "null"], DslToken::Op(ComparisonOp::IsNotNull)),
            (&["is", "null"], DslToken::Op(ComparisonOp::IsNull)),
            (&["order", "by"], DslToken::OrderBy),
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
            _ => return Err(ParseError("action manquante".into())),
        };
        let mut ast = QueryAst::new(action.clone());

        // --- conditions ---
        loop {
            let mut words = Vec::new();
            while let Some(DslToken::Word(w)) = it.peek() {
                words.push(w.clone());
                it.next();
            }
            if words.is_empty() {
                return Err(ParseError(format!(
                    "`{method_name}` : nom de colonne attendu dans la condition"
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
                    ast.conditions.push(ConditionNode { column, operator, combinator: Some(l) });
                }
                _ => {
                    ast.conditions.push(ConditionNode { column, operator, combinator: None });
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
                        "`{method_name}` : colonne attendue après order_by"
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
                ast.order_by.push(OrderClause { column: words.join("_"), direction });
                if it.peek().is_none() {
                    break;
                }
            }
        }

        if it.peek().is_some() {
            return Err(ParseError(format!("`{method_name}` : tokens inattendus en fin de nom")));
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
        let ast =
            MethodDslLexer::parse("find_by_role_order_by_last_name_first_name_desc").unwrap();
        assert_eq!(ast.conditions.len(), 1);
        assert_eq!(ast.conditions[0].column, "role");
        assert_eq!(ast.order_by.len(), 1);
        assert_eq!(ast.order_by[0].column, "last_name_first_name");
        assert_eq!(ast.order_by[0].direction, Direction::Desc);

        let ast2 =
            MethodDslLexer::parse("find_by_role_order_by_last_name_asc_age_desc").unwrap();
        assert_eq!(ast2.order_by.len(), 2);
        assert_eq!(ast2.order_by[0].column, "last_name");
        assert_eq!(ast2.order_by[0].direction, Direction::Asc);
        assert_eq!(ast2.order_by[1].column, "age");
        assert_eq!(ast2.order_by[1].direction, Direction::Desc);
    }

    #[test]
    fn between_and_null_arities() {
        let ast =
            MethodDslLexer::parse("count_by_age_between_and_deleted_at_is_not_null").unwrap();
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
}
