//! "Did you mean …?" hints for names that are not found.

/// `" ('X' деп жазғыңыз келді ме?)"` for the candidate closest to `name`, when one is close
/// enough to be a typo; an empty string otherwise.
pub fn did_you_mean<'a>(name: &str, candidates: impl IntoIterator<Item = &'a str>) -> String {
    match closest(name, candidates) {
        Some(found) => format!(" ('{found}' деп жазғыңыз келді ме?)"),
        None => String::new(),
    }
}

/// The candidate with the fewest character edits from `name`, if the edits are few: at
/// most a third of the name's length (at least one), and fewer than its length.
pub fn closest<'a>(name: &str, candidates: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let length = name.chars().count();
    let limit = (length / 3).max(1);
    let mut best: Option<(usize, &str)> = None;
    for candidate in candidates {
        if candidate == name {
            continue;
        }
        let distance = edit_distance(name, candidate);
        let better = match best {
            None => true,
            Some((d, c)) => distance < d || (distance == d && candidate < c),
        };
        if distance <= limit && distance < length && better {
            best = Some((distance, candidate));
        }
    }
    best.map(|(_, candidate)| candidate)
}

/// Levenshtein distance, in characters.
fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut current = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            current.push(
                (previous[j] + cost)
                    .min(previous[j + 1] + 1)
                    .min(current[j] + 1),
            );
        }
        previous = current;
    }
    previous[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typos_are_found() {
        assert_eq!(closest("жас", ["жаз", "оқы"]), Some("жаз"));
        assert_eq!(closest("ұзындк", ["ұзындық", "жаз"]), Some("ұзындық"));
        assert_eq!(closest("а", ["б"]), None);
        assert_eq!(closest("мүлдем", ["жаз", "оқы"]), None);
        assert_eq!(
            did_you_mean("саны", ["сана"]),
            " ('сана' деп жазғыңыз келді ме?)"
        );
        assert_eq!(did_you_mean("x", ["жаз"]), "");
    }
}
