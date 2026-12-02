#![forbid(unsafe_code)]

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Node {
    pub depth: u8,
    pub prefix: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edit {
    pub node: Node,
    pub mask: Option<u16>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mutation {
    Insert,
    Delete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrderError<E> {
    Read(E),
    Corrupt,
    AlreadyPresent,
    Absent,
}

const LEVELS: u8 = 16;
const LEAF_DEPTH: u8 = LEVELS - 1;
const ROOT: Node = Node {
    depth: 0,
    prefix: 0,
};

fn digit_at(position: u64, depth: u8) -> u8 {
    ((position >> (4 * (LEAF_DEPTH - depth))) & 0xf) as u8
}

fn append_digit(prefix: u64, digit: u8) -> u64 {
    (prefix << 4) | u64::from(digit)
}

fn child(node: Node, digit: u8) -> Node {
    Node {
        depth: node.depth + 1,
        prefix: append_digit(node.prefix, digit),
    }
}

// req: MAP-ORDER-RECORD-1
fn read_mask<E>(
    node: Node,
    required: bool,
    read: &mut impl FnMut(Node) -> Result<Option<u16>, E>,
) -> Result<u16, OrderError<E>> {
    match (required, read(node).map_err(OrderError::Read)?) {
        (false, None) => Ok(0),
        (true, Some(mask)) if mask != 0 => Ok(mask),
        _ => Err(OrderError::Corrupt),
    }
}

// req: MAP-ORDER-NEXT-1, MAP-ORDER-RECORD-1, MAP-ORDER-WORK-1
fn branch_minimum<E>(
    mut node: Node,
    mut digit: u8,
    read: &mut impl FnMut(Node) -> Result<Option<u16>, E>,
) -> Result<u64, OrderError<E>> {
    // The caller selects a set bit. Each subsequent read supplies a nonzero mask.
    while node.depth < LEAF_DEPTH {
        node = child(node, digit);
        digit = read_mask(node, true, read)?.trailing_zeros() as u8;
    }
    Ok(append_digit(node.prefix, digit))
}

// req: MAP-ORDER-NEXT-1, MAP-ORDER-RECORD-1, MAP-ORDER-WORK-1
pub fn successor<E>(
    nonempty: bool,
    after: Option<u64>,
    mut read: impl FnMut(Node) -> Result<Option<u16>, E>,
) -> Result<Option<u64>, OrderError<E>> {
    let mut node = ROOT;
    let mut mask = read_mask(node, nonempty, &mut read)?;
    if mask == 0 || after == Some(u64::MAX) {
        return Ok(None);
    }
    let Some(position) = after else {
        return branch_minimum(node, mask.trailing_zeros() as u8, &mut read).map(Some);
    };

    // A higher branch at a deeper node precedes every higher branch already seen.
    // Save its first digit so starting the final descent needs no parent reread.
    let mut next_branch = None;
    loop {
        let digit = digit_at(position, node.depth);
        let bit = 1u16 << digit;
        let higher = mask & !(bit | (bit - 1));
        if higher != 0 {
            next_branch = Some((node, higher.trailing_zeros() as u8));
        }
        if node.depth == LEAF_DEPTH || mask & bit == 0 {
            break;
        }
        node = child(node, digit);
        mask = read_mask(node, true, &mut read)?;
    }

    next_branch
        .map(|(parent, digit)| branch_minimum(parent, digit, &mut read))
        .transpose()
}

// req: MAP-ORDER-UPDATE-1, MAP-ORDER-RECORD-1, MAP-ORDER-WORK-1
pub fn update<E>(
    nonempty: bool,
    position: u64,
    mutation: Mutation,
    mut read: impl FnMut(Node) -> Result<Option<u16>, E>,
) -> Result<Vec<Edit>, OrderError<E>> {
    let mut node = ROOT;
    let mut mask = read_mask(node, nonempty, &mut read)?;
    let mut path = [(ROOT, 0); LEVELS as usize];
    for step in &mut path {
        *step = (node, mask);
        let digit = digit_at(position, node.depth);
        let present = mask & (1u16 << digit) != 0;
        if node.depth == LEAF_DEPTH {
            match (mutation, present) {
                (Mutation::Insert, true) => return Err(OrderError::AlreadyPresent),
                (Mutation::Delete, false) => return Err(OrderError::Absent),
                _ => break,
            }
        }
        node = child(node, digit);
        // A clear bit makes the entire remaining path absent in this view.
        mask = if present {
            read_mask(node, true, &mut read)?
        } else {
            0
        };
    }

    let mut edits = Vec::new();
    for (node, mask) in path.into_iter().rev() {
        let bit = 1u16 << digit_at(position, node.depth);
        let updated = match mutation {
            Mutation::Insert => mask | bit,
            Mutation::Delete => mask & !bit,
        };
        edits.push(Edit {
            node,
            mask: (updated != 0).then_some(updated),
        });
        // The parent needs an edit only if this node's presence changes.
        if mask != 0 && updated != 0 {
            break;
        }
    }
    edits.reverse();
    Ok(edits)
}
