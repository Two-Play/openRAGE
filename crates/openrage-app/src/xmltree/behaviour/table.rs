use super::super::explain::Matcher;
use super::super::table::*;
use super::super::*;

const LIST: &str = r#"<CMapData><entities>
  <Item type="CEntityDef"><archetypeName>beta</archetypeName><lodDist value="100" /><position x="1" y="2" z="3" /><guid value="7" /></Item>
  <Item type="CEntityDef"><archetypeName>Alpha</archetypeName><lodDist value="9.5" /><position x="-4" y="0" z="0" /></Item>
  <Item type="CEntityDef"><archetypeName>gamma</archetypeName><lodDist value="25" /><position x="10" y="0" z="0" /></Item>
</entities></CMapData>"#;

fn entities(xml: &str) -> Node {
    parse(xml).expect("parses").children.remove(0)
}

fn items(n: &Node) -> Vec<Item<'_>> {
    n.children.iter().map(Item::of).collect()
}

fn order(n: &Node, key: &str, descending: bool) -> Vec<usize> {
    let items = items(n);
    let mut rows: Vec<usize> = (0..items.len()).collect();
    sort(&items, &mut rows, key, descending);
    rows
}

#[test]
fn the_columns_are_the_simple_fields_every_item_has_in_the_first_items_order() {
    let n = entities(LIST);
    let cols = columns(&items(&n)).expect("a table");
    let keys: Vec<&str> = cols.iter().map(|c| c.key.as_str()).collect();
    assert_eq!(keys, ["archetypeName", "lodDist", "position"]);
    assert_eq!(cols[0].title, "Archetype name");
    assert_eq!(Item::of(&n.children[0]).value("position"), Some("1, 2, 3"));
    assert_eq!(Item::of(&n.children[1]).value("guid"), None);
}

#[test]
fn items_of_different_types_or_without_simple_fields_make_no_table() {
    let mixed = entities(r#"<R><l><Item type="A"><v>1</v></Item><Item type="B"><v>1</v></Item></l></R>"#);
    assert!(columns(&items(&mixed)).is_none());
    let nested = entities("<R><l><Item><a><b>1</b></a></Item><Item><a><b>2</b></a></Item></l></R>");
    assert!(columns(&items(&nested)).is_none());
    assert!(columns(&[]).is_none());
    let untyped = entities("<R><l><Item><v>1</v></Item><Item><v>2</v></Item></l></R>");
    assert_eq!(columns(&items(&untyped)).map(|c| c.len()), Some(1));
}

#[test]
fn numbers_sort_by_value_and_text_without_case() {
    let n = entities(LIST);
    assert_eq!(order(&n, "lodDist", false), [1, 2, 0]);
    assert_eq!(order(&n, "lodDist", true), [0, 2, 1]);
    assert_eq!(order(&n, "archetypeName", false), [1, 0, 2]);
    // Vectors sort by their first component.
    assert_eq!(order(&n, "position", false), [1, 0, 2]);
}

#[test]
fn numbers_come_before_text_and_equal_values_keep_their_order() {
    let n =
        entities("<R><l><Item><v>b</v></Item><Item><v>2</v></Item><Item><v>a</v></Item><Item><v>2</v></Item></l></R>");
    assert_eq!(order(&n, "v", false), [1, 3, 2, 0]);
    let flags = entities(r#"<R><l><Item><flags value="1572864" /></Item><Item><flags value="16" /></Item></l></R>"#);
    assert_eq!(order(&flags, "flags", false), [1, 0]);
}

#[test]
fn the_filter_keeps_rows_with_a_matching_value_in_a_column() {
    let n = entities(LIST);
    let items = items(&n);
    let cols = columns(&items).expect("a table");
    assert_eq!(filter(&items, &cols, &Matcher::new("ALPHA")), [1]);
    assert_eq!(filter(&items, &cols, &Matcher::new("0")), [0, 1, 2]);
    assert_eq!(filter(&items, &cols, &Matcher::new("")), [0, 1, 2]);
    // `guid` is not a column.
    assert!(filter(&items, &cols, &Matcher::new("7")).is_empty());
}

#[test]
fn a_large_list_sorts_and_filters_quickly() {
    let xml: String = (0..30_000)
        .map(|i| {
            format!(
                "<Item type=\"CEntityDef\"><archetypeName>e{i}</archetypeName><lodDist value=\"{}\" /></Item>",
                30_000 - i
            )
        })
        .collect();
    let n = entities(&format!("<CMapData><entities>{xml}</entities></CMapData>"));
    let started = std::time::Instant::now();
    let rows = order(&n, "lodDist", false);
    assert_eq!((rows[0], rows[29_999]), (29_999, 0));
    let items = items(&n);
    let cols = columns(&items).expect("a table");
    assert_eq!(filter(&items, &cols, &Matcher::new("e2999")).len(), 11);
    assert!(started.elapsed().as_secs() < 10);
}
