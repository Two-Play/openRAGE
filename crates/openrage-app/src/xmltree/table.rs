//! A list of structures of one type as a table: one row per item, a column
//! per simple field every item has. Sorting and filtering work on row
//! numbers, so a window can show tens of thousands of rows lazily.

use std::cmp::Ordering;

use super::Node;
use super::explain::Matcher;

/// One item of the list: its fields as [`Node`] has them.
#[derive(Debug, Clone, Copy)]
pub struct Item<'a> {
    pub keys: &'a [String],
    pub fields: &'a [(String, String)],
    pub ty: Option<&'a str>,
}

impl<'a> Item<'a> {
    pub fn of(n: &'a Node) -> Self {
        Item { keys: &n.keys, fields: &n.fields, ty: n.ty.as_deref() }
    }

    /// The value of the field named `key` in the XML.
    pub fn value(&self, key: &str) -> Option<&'a str> {
        self.keys.iter().position(|k| k == key).map(|i| self.fields[i].1.as_str())
    }
}

/// A column: the field's name in the XML and its readable title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    pub key: String,
    pub title: String,
}

/// The columns of a list, or `None` when it is not a list of structures of
/// one type with at least one simple field in common.
pub fn columns(items: &[Item]) -> Option<Vec<Column>> {
    let first = items.first()?;
    if items.iter().any(|i| i.ty != first.ty) {
        return None;
    }
    let mut seen = std::collections::HashSet::new();
    let columns: Vec<Column> = first
        .keys
        .iter()
        .zip(first.fields)
        .filter(|(k, _)| *k != "Item" && seen.insert(k.as_str()))
        .filter(|(k, _)| items.iter().all(|i| i.keys.contains(k)))
        .map(|(k, (title, _))| Column { key: k.clone(), title: title.clone() })
        .collect();
    (!columns.is_empty()).then_some(columns)
}

/// How a value sorts: numbers by value (before any text), text without case.
#[derive(Debug, Clone, PartialEq)]
enum Key {
    Number(f64),
    Text(String),
}

fn sort_key(value: &str) -> Key {
    let head = value.split([',', ' ']).next().unwrap_or("");
    match head.parse::<f64>() {
        Ok(n) if !n.is_nan() => Key::Number(n),
        _ => Key::Text(value.to_lowercase()),
    }
}

fn compare(a: &Key, b: &Key) -> Ordering {
    match (a, b) {
        (Key::Number(x), Key::Number(y)) => x.total_cmp(y),
        (Key::Number(_), Key::Text(_)) => Ordering::Less,
        (Key::Text(_), Key::Number(_)) => Ordering::Greater,
        (Key::Text(x), Key::Text(y)) => x.cmp(y),
    }
}

/// Sorts `rows` (indices into `items`) by the column `key`; equal values keep their order.
pub fn sort(items: &[Item], rows: &mut [usize], key: &str, descending: bool) {
    let keys: Vec<Key> = items.iter().map(|i| sort_key(i.value(key).unwrap_or(""))).collect();
    rows.sort_by(|&a, &b| {
        let o = compare(&keys[a], &keys[b]);
        if descending { o.reverse() } else { o }
    });
}

/// The rows any of whose values (in `columns`) the filter matches, in list order.
pub fn filter(items: &[Item], columns: &[Column], m: &Matcher) -> Vec<usize> {
    (0..items.len())
        .filter(|&r| m.is_empty() || columns.iter().any(|c| items[r].value(&c.key).is_some_and(|v| m.matches(v))))
        .collect()
}
