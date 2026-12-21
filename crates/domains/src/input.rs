use plzdiagram_core::Issue;

pub(crate) fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

pub(crate) fn issue(
    code: &'static str,
    path: String,
    message: impl Into<String>,
    hint: impl Into<String>,
) -> Issue {
    Issue {
        code,
        path,
        message: message.into(),
        hint: hint.into(),
    }
}

/// The catalog type within two edits of `kind`, ignoring case, if exactly one is closest.
pub(crate) fn closest_kind(
    kind: &str,
    kinds: impl IntoIterator<Item = &'static str>,
) -> Option<&'static str> {
    let kind = kind.to_ascii_lowercase();
    let mut best: Option<(usize, &'static str)> = None;
    let mut tied = false;
    for candidate in kinds {
        let distance = edit_distance(&kind, candidate);
        match best {
            Some((d, _)) if distance > d => {}
            Some((d, _)) if distance == d => tied = true,
            _ => {
                best = Some((distance, candidate));
                tied = false;
            }
        }
    }
    best.filter(|&(d, _)| d <= 2 && !tied).map(|(_, kind)| kind)
}

/// Levenshtein distance over characters.
fn edit_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, &cb) in b.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = (above + 1)
                .min(row[j] + 1)
                .min(diagonal + usize::from(ca != cb));
            diagonal = above;
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn misspelled_types_suggest_the_closest_kind() {
        let kinds = ["start", "process", "decision", "end"];
        assert_eq!(closest_kind("proces", kinds), Some("process"));
        assert_eq!(closest_kind("Decision", kinds), Some("decision"));
        assert_eq!(closest_kind("bulb", kinds), None);
        assert_eq!(edit_distance("", "end"), 3);
        assert_eq!(edit_distance("start", "start"), 0);
    }
}
