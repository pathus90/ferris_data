//! AST for queries derived from repository method names.

use ferris_data_core::Direction;

#[derive(Debug, Clone, PartialEq)]
pub enum QueryAction {
    Find,
    FindFirst,
    Count,
    Exists,
    Delete,
    CustomSql(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComparisonOp {
    Eq,
    Neq,
    Like,
    IgnoreCase,
    StartsWith,
    EndsWith,
    Containing,
    Gt,
    Gte,
    Lt,
    Lte,
    In,
    Between,
    IsNull,
    IsNotNull,
}

impl ComparisonOp {
    /// Number of method parameters consumed by this operator.
    pub fn arity(&self) -> usize {
        match self {
            ComparisonOp::IsNull | ComparisonOp::IsNotNull => 0,
            ComparisonOp::Between => 2,
            _ => 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogicalOp {
    And,
    Or,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ConditionNode {
    pub column: String,
    pub operator: ComparisonOp,
    /// Logical operator joining this condition to the *next* one.
    pub combinator: Option<LogicalOp>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OrderClause {
    pub column: String,
    pub direction: Direction,
}

#[derive(Debug, Clone, PartialEq)]
pub struct QueryAst {
    pub action: QueryAction,
    pub distinct: bool,
    pub conditions: Vec<ConditionNode>,
    pub order_by: Vec<OrderClause>,
    pub limit: Option<usize>,
}

impl QueryAst {
    pub fn new(action: QueryAction) -> Self {
        Self {
            action,
            distinct: false,
            conditions: vec![],
            order_by: vec![],
            limit: None,
        }
    }

    pub fn custom(sql: String) -> Self {
        Self::new(QueryAction::CustomSql(sql))
    }

    pub fn param_count(&self) -> usize {
        self.conditions.iter().map(|c| c.operator.arity()).sum()
    }
}
