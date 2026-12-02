#![forbid(unsafe_code)]

use pigiron_map_order_index::{Edit, Mutation, Node, OrderError, successor, update};
use std::collections::BTreeMap;

const ROOT: Node = Node {
    depth: 0,
    prefix: 0,
};

fn ordinal_path(position: u64) -> Vec<(Node, u16)> {
    (0..16)
        .map(|depth| {
            let prefix = if depth == 0 {
                0
            } else {
                position >> (64 - 4 * depth)
            };
            let digit = (position >> (60 - 4 * depth)) & 15;
            (Node { depth, prefix }, 1u16 << digit)
        })
        .collect()
}

fn assert_verdict(met: bool) -> Result<(), &'static str> {
    if met {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

// check: MAP-ORDER-RECORD-1
#[test]
fn reads_preserve_failure_when_metadata_expects_an_empty_index() -> Result<(), &'static str> {
    let error = "root I/O failed";
    let mut calls = Vec::new();
    let mut read = |node| {
        calls.push(node);
        Err(error)
    };
    let minimum = successor(false, None, &mut read);
    let exhausted = successor(false, Some(u64::MAX), &mut read);
    let insert = update(false, 15, Mutation::Insert, &mut read);
    let delete = update(false, 15, Mutation::Delete, &mut read);
    assert_verdict(
        minimum == Err(OrderError::Read(error))
            && exhausted == Err(OrderError::Read(error))
            && insert == Err(OrderError::Read(error))
            && delete == Err(OrderError::Read(error))
            && calls == [ROOT; 4],
    )
}

// check: MAP-ORDER-RECORD-1
#[test]
fn zero_leaf_under_zero_prefix_is_corrupt() -> Result<(), &'static str> {
    let mut path = ordinal_path(0);
    path[15].1 = 0;
    let read = |node| {
        Ok::<_, ()>(
            path.iter()
                .find(|(key, _)| *key == node)
                .map(|(_, mask)| *mask),
        )
    };
    assert_verdict(
        successor(true, None, read) == Err(OrderError::Corrupt)
            && update(true, 0, Mutation::Insert, read) == Err(OrderError::Corrupt)
            && update(true, 0, Mutation::Delete, read) == Err(OrderError::Corrupt),
    )
}

// check: MAP-ORDER-RECORD-1, MAP-ORDER-WORK-1
#[test]
fn exhausted_cursor_leaves_lower_root_children_unread() -> Result<(), &'static str> {
    let path = ordinal_path(0);
    let mut trace = Vec::new();
    let result = successor(true, Some(u64::MAX), |node| {
        trace.push(node);
        Ok::<_, ()>(
            path.iter()
                .find(|(key, _)| *key == node)
                .map(|(_, mask)| *mask),
        )
    });
    assert_verdict(result == Ok(None) && trace == [ROOT])
}

// check: MAP-ORDER-RECORD-1
#[test]
fn matching_path_failure_cannot_be_hidden_by_a_valid_higher_branch() -> Result<(), &'static str> {
    let higher_path = ordinal_path(1 << 60);
    let checkpoint_failure = 7;
    let read = |node| {
        if node == ROOT {
            Ok(Some(3))
        } else if node
            == (Node {
                depth: 1,
                prefix: 0,
            })
        {
            Err(checkpoint_failure)
        } else {
            Ok(higher_path
                .iter()
                .find(|(key, _)| *key == node)
                .map(|(_, mask)| *mask))
        }
    };
    let result = successor(true, Some(0), read);
    assert_verdict(result == Err(OrderError::Read(checkpoint_failure)))
}

// check: MAP-ORDER-NEXT-1, MAP-ORDER-WORK-1
#[test]
fn minimum_uses_only_its_selected_descent() -> Result<(), &'static str> {
    for runner_up in [1 << 60, 1 << 63] {
        let mut records = BTreeMap::<(u8, u64), u16>::new();
        let minimum = ordinal_path(0);
        for (node, bit) in minimum.iter().copied().chain(ordinal_path(runner_up)) {
            *records.entry((node.depth, node.prefix)).or_default() |= bit;
        }
        let mut trace = Vec::new();
        let result = successor(true, None, |node| {
            trace.push(node);
            Ok::<_, ()>(records.get(&(node.depth, node.prefix)).copied())
        });
        if result != Ok(Some(0))
            || trace
                != minimum
                    .into_iter()
                    .map(|(node, _)| node)
                    .collect::<Vec<_>>()
        {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}

// check: MAP-ORDER-NEXT-1, MAP-ORDER-WORK-1
#[test]
fn clear_cursor_digit_excludes_lower_root_children() -> Result<(), &'static str> {
    let path = ordinal_path(0);
    let mut trace = Vec::new();
    let result = successor(true, Some(1 << 60), |node| {
        trace.push(node);
        Ok::<_, ()>(
            path.iter()
                .find(|(key, _)| *key == node)
                .map(|(_, mask)| *mask),
        )
    });
    assert_verdict(result == Ok(None) && trace == [ROOT])
}

// check: MAP-ORDER-UPDATE-1, MAP-ORDER-WORK-1
#[test]
fn first_insert_at_local_upper_boundary_creates_root_with_ancestors() -> Result<(), &'static str> {
    let mut trace = Vec::new();
    let result = update(false, 15, Mutation::Insert, |node| {
        trace.push(node);
        Ok::<_, ()>(None)
    });
    let expected = ordinal_path(15)
        .into_iter()
        .map(|(node, bit)| Edit {
            node,
            mask: Some(bit),
        })
        .collect::<Vec<_>>();
    assert_verdict(result == Ok(expected) && trace == [ROOT])
}

// check: MAP-ORDER-UPDATE-1
#[test]
fn last_delete_with_rightmost_root_digit_removes_root() -> Result<(), &'static str> {
    let ordinal = 0xf000_0000_0000_0000;
    let path = ordinal_path(ordinal);
    let result = update(true, ordinal, Mutation::Delete, |node| {
        Ok::<_, ()>(
            path.iter()
                .find(|(key, _)| *key == node)
                .map(|(_, mask)| *mask),
        )
    });
    let expected = path
        .into_iter()
        .map(|(node, _)| Edit { node, mask: None })
        .collect::<Vec<_>>();
    assert_verdict(result == Ok(expected))
}

// check: MAP-ORDER-NEXT-1
#[test]
fn two_before_maximum_is_not_exhausted() -> Result<(), &'static str> {
    let path = ordinal_path(u64::MAX);
    let result = successor(true, Some(u64::MAX - 2), |node| {
        Ok::<_, ()>(
            path.iter()
                .find(|(key, _)| *key == node)
                .map(|(_, mask)| *mask),
        )
    });
    assert_verdict(result == Ok(Some(u64::MAX)))
}
