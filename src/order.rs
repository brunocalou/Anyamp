//! Reordering lists the user sees, which may be filtered views of longer
//! ones: a block of selected items dragged to a place, or nudged up or down
//! one step, written back into the full list without moving what the view
//! hides.

use std::collections::BTreeSet;

/// `visible` with the `moving` items taken out and put back, in their
/// order, where the item dragged from `from` was dropped (`to`, an index of
/// `visible`).
pub fn drop_block(visible: &[String], moving: &BTreeSet<String>, from: usize, to: usize) -> Vec<String> {
    let to = to.min(visible.len().saturating_sub(1));
    let block: Vec<String> = visible.iter().filter(|id| moving.contains(*id)).cloned().collect();
    let rest: Vec<String> = visible.iter().filter(|id| !moving.contains(*id)).cloned().collect();
    // Where the block goes among the rest: after the items that end up
    // above the drop point.
    let at = if to >= from {
        visible[..=to].iter().filter(|id| !moving.contains(*id)).count()
    } else {
        visible[..to].iter().filter(|id| !moving.contains(*id)).count()
    };
    let mut out = rest;
    let at = at.min(out.len());
    out.splice(at..at, block);
    out
}

/// `visible` with each of `moving` one step up (`by` < 0) or down, past
/// the nearest item not moving; a block at an end stays.
pub fn nudge(visible: &[String], moving: &BTreeSet<String>, by: i32) -> Vec<String> {
    let mut out = visible.to_vec();
    if by < 0 {
        for i in 1..out.len() {
            if moving.contains(&out[i]) && !moving.contains(&out[i - 1]) {
                out.swap(i, i - 1);
            }
        }
    } else {
        for i in (0..out.len().saturating_sub(1)).rev() {
            if moving.contains(&out[i]) && !moving.contains(&out[i + 1]) {
                out.swap(i, i + 1);
            }
        }
    }
    out
}

/// Writes a view's new order back into `full`: the slots the view's items
/// had keep holding view items, now in `new_order`; the rest stay.
pub fn apply<T: Clone>(full: &mut [T], id: impl Fn(&T) -> &str, new_order: &[String]) {
    let wanted: BTreeSet<&str> = new_order.iter().map(String::as_str).collect();
    let slots: Vec<usize> = (0..full.len()).filter(|i| wanted.contains(id(&full[*i]))).collect();
    let items: Vec<T> = new_order
        .iter()
        .filter_map(|want| full.iter().find(|t| id(t) == want).cloned())
        .collect();
    for (slot, item) in slots.into_iter().zip(items) {
        full[slot] = item;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    fn set(items: &[&str]) -> BTreeSet<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn drags_one_down_and_up() {
        let list = v(&["a", "b", "c", "d"]);
        assert_eq!(drop_block(&list, &set(&["a"]), 0, 2), v(&["b", "c", "a", "d"]));
        assert_eq!(drop_block(&list, &set(&["d"]), 3, 0), v(&["d", "a", "b", "c"]));
        assert_eq!(drop_block(&list, &set(&["b"]), 1, 1), list);
    }

    #[test]
    fn drags_a_block_together() {
        let list = v(&["a", "b", "c", "d", "e"]);
        assert_eq!(drop_block(&list, &set(&["a", "c"]), 0, 3), v(&["b", "d", "a", "c", "e"]));
        assert_eq!(drop_block(&list, &set(&["b", "e"]), 4, 0), v(&["b", "e", "a", "c", "d"]));
    }

    #[test]
    fn nudges_selections() {
        let list = v(&["a", "b", "c", "d"]);
        assert_eq!(nudge(&list, &set(&["c"]), -1), v(&["a", "c", "b", "d"]));
        assert_eq!(nudge(&list, &set(&["a", "b"]), -1), list);
        assert_eq!(nudge(&list, &set(&["a", "c"]), 1), v(&["b", "a", "d", "c"]));
    }

    #[test]
    fn writes_a_filtered_view_back() {
        // The view shows b, c, e; d and a stay where they are.
        let mut full = v(&["a", "b", "c", "d", "e"]);
        apply(&mut full, |s| s.as_str(), &v(&["e", "b", "c"]));
        assert_eq!(full, v(&["a", "e", "b", "d", "c"]));
    }
}
