use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Top-level filter expression.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FilterExpr {
    /// Logical AND of all children — empty list means "match all".
    And {
        #[serde(default)]
        conditions: Vec<FilterExpr>,
    },
    /// Logical OR of all children — empty list means "match none".
    Or {
        #[serde(default)]
        conditions: Vec<FilterExpr>,
    },
    /// Negate a single expression.
    Not {
        condition: Box<FilterExpr>,
    },
    /// Leaf: compare a metadata field against a value.
    Condition {
        field: String,
        op: FilterOp,
        #[serde(rename = "value")]
        operand: Value,
    },
}

/// Supported comparison operators.
///
/// Not every backend supports every operator — adapters should
/// return a clear error rather than silently fabricating semantics.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum FilterOp {
    Eq,
    Neq,
    Gt,
    Gte,
    Lt,
    Lte,
    In,
    Nin,
    Contains,
    Regex,
    Exists,
}

impl FilterExpr {
    pub fn and(conditions: Vec<FilterExpr>) -> Self {
        FilterExpr::And { conditions }
    }
    pub fn or(conditions: Vec<FilterExpr>) -> Self {
        FilterExpr::Or { conditions }
    }
    pub fn not(inner: FilterExpr) -> Self {
        FilterExpr::Not {
            condition: Box::new(inner),
        }
    }
    pub fn cond(field: impl Into<String>, op: FilterOp, value: Value) -> Self {
        FilterExpr::Condition {
            field: field.into(),
            op,
            operand: value,
        }
    }

    /// Returns true for the "match all" sentinel (empty AND).
    pub fn is_match_all(&self) -> bool {
        matches!(self, FilterExpr::And { conditions } if conditions.is_empty())
    }
}

/// Convenience builder that collects conditions into an AND.
#[derive(Debug, Default, Clone)]
pub struct FilterBuilder {
    conditions: Vec<FilterExpr>,
}

impl FilterBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(mut self, cond: FilterExpr) -> Self {
        self.conditions.push(cond);
        self
    }

    pub fn eq(self, field: impl Into<String>, value: Value) -> Self {
        self.push(FilterExpr::cond(field, FilterOp::Eq, value))
    }

    pub fn gt(self, field: impl Into<String>, value: Value) -> Self {
        self.push(FilterExpr::cond(field, FilterOp::Gt, value))
    }

    pub fn in_list(self, field: impl Into<String>, values: Vec<Value>) -> Self {
        self.push(FilterExpr::cond(field, FilterOp::In, Value::Array(values)))
    }

    pub fn build(self) -> FilterExpr {
        if self.conditions.len() == 1 {
            self.conditions.into_iter().next().unwrap()
        } else {
            FilterExpr::And {
                conditions: self.conditions,
            }
        }
    }
}
