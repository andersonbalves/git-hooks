//! Line diffs for previews. Everything that changes a file shows the change
//! first, so a small diff of text lines is needed; this is the classic
//! longest-common-subsequence diff, capped so huge inputs cannot exhaust memory.

/// What happened to a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Keep,
    Add,
    Remove,
}

impl Kind {
    /// The marker used by unified diffs.
    pub fn marker(self) -> &'static str {
        match self {
            Self::Keep => " ",
            Self::Add => "+",
            Self::Remove => "-",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: Kind,
    pub text: String,
}

/// Cap on the comparison table: about 16 MB of `u32` cells.
const MAX_CELLS: usize = 4_000_000;

/// Diffs two texts line by line. Within a changed run, removals come before
/// additions, as in a unified diff.
pub fn lines(before: &str, after: &str) -> Vec<DiffLine> {
    fn split(text: &str) -> Vec<&str> {
        match text.is_empty() {
            true => Vec::new(),
            false => text
                .strip_suffix('\n')
                .unwrap_or(text)
                .split('\n')
                .collect(),
        }
    }
    let a = split(before);
    let b = split(after);
    let (n, m) = (a.len(), b.len());

    if n * m > MAX_CELLS {
        return a
            .iter()
            .chain(&b)
            .enumerate()
            .map(|(index, text)| DiffLine {
                kind: if index < n { Kind::Remove } else { Kind::Add },
                text: (*text).to_string(),
            })
            .collect();
    }

    // `table[i][j]` is the length of the longest common subsequence of
    // `a[i..]` and `b[j..]`.
    let mut table = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            table[i][j] = if a[i] == b[j] {
                table[i + 1][j + 1] + 1
            } else {
                table[i + 1][j].max(table[i][j + 1])
            };
        }
    }

    let mut out = Vec::with_capacity(n.max(m));
    let mut push = |kind, text: &str| {
        out.push(DiffLine {
            kind,
            text: text.to_string(),
        })
    };
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if a[i] == b[j] {
            push(Kind::Keep, a[i]);
            i += 1;
            j += 1;
        } else if table[i + 1][j] >= table[i][j + 1] {
            push(Kind::Remove, a[i]);
            i += 1;
        } else {
            push(Kind::Add, b[j]);
            j += 1;
        }
    }
    for text in &a[i..] {
        push(Kind::Remove, text);
    }
    for text in &b[j..] {
        push(Kind::Add, text);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(diff: &[DiffLine]) -> Vec<Kind> {
        diff.iter().map(|line| line.kind).collect()
    }

    #[test]
    fn equal_texts_are_all_kept() {
        let diff = lines("a\nb\n", "a\nb\n");
        assert_eq!(kinds(&diff), [Kind::Keep, Kind::Keep]);
    }

    #[test]
    fn a_changed_line_is_shown_as_removed_then_added() {
        let diff = lines("a\nb\nc\n", "a\nB\nc\n");
        assert_eq!(
            kinds(&diff),
            [Kind::Keep, Kind::Remove, Kind::Add, Kind::Keep]
        );
        assert_eq!(diff[1].text, "b");
        assert_eq!(diff[2].text, "B");
        assert_eq!((diff[1].kind.marker(), diff[2].kind.marker()), ("-", "+"));
    }

    #[test]
    fn additions_and_removals_at_either_end() {
        assert_eq!(kinds(&lines("b\n", "a\nb\n")), [Kind::Add, Kind::Keep]);
        assert_eq!(kinds(&lines("a\nb\n", "a\n")), [Kind::Keep, Kind::Remove]);
        assert_eq!(kinds(&lines("", "x\n")), [Kind::Add]);
    }
}
