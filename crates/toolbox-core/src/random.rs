//! Random picker: pick items, shuffle, coin flip and dice rolls.
//!
//! All randomness comes from the operating system CSPRNG (`OsRng`).

use rand::rngs::OsRng;
use rand::seq::index::sample;
use rand::seq::SliceRandom;
use rand::Rng;

/// Pick `count` items from `items` in pick order.
///
/// With `unique = true` items are sampled without replacement and it is an
/// error to ask for more items than are available. With `unique = false` the
/// same item may be picked multiple times. `count == 0` returns an empty list.
pub fn pick(items: &[String], count: usize, unique: bool) -> crate::Result<Vec<String>> {
    let indices = pick_index(items.len(), count, unique)?;
    Ok(indices.into_iter().map(|i| items[i].clone()).collect())
}

/// Pick `count` indices in `0..len` in pick order.
///
/// Same `unique` semantics as [`pick`]. Used by wheel/spinner UIs.
pub fn pick_index(len: usize, count: usize, unique: bool) -> crate::Result<Vec<usize>> {
    if count == 0 {
        return Ok(Vec::new());
    }
    if len == 0 {
        return Err("There are no items to pick from".into());
    }
    if unique && count > len {
        return Err(format!(
            "Cannot pick {count} unique items from only {len} items"
        )
        .into());
    }
    let mut rng = OsRng;
    if unique {
        Ok(sample(&mut rng, len, count).into_vec())
    } else {
        Ok((0..count).map(|_| rng.gen_range(0..len)).collect())
    }
}

/// Return a randomly shuffled copy of `items`.
pub fn shuffle(items: &[String]) -> Vec<String> {
    let mut out = items.to_vec();
    out.shuffle(&mut OsRng);
    out
}

/// Fair coin flip: `true` for heads.
pub fn flip_coin() -> bool {
    OsRng.gen_bool(0.5)
}

/// Roll `count` dice with `sides` faces each, returning values in `1..=sides`.
pub fn roll_dice(sides: u32, count: usize) -> crate::Result<Vec<u32>> {
    if sides < 1 {
        return Err("A die must have at least 1 side".into());
    }
    if sides == 1 {
        return Ok(vec![1; count]);
    }
    let mut rng = OsRng;
    Ok((0..count).map(|_| rng.gen_range(1..=sides)).collect())
}

/// Parse a newline-separated list: trim each line, drop empty lines and
/// remove duplicates while preserving first-seen order.
pub fn parse_list(input: &str) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for line in input.lines() {
        let item = line.trim();
        if item.is_empty() {
            continue;
        }
        if seen.insert(item.to_string()) {
            out.push(item.to_string());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn items() -> Vec<String> {
        ["a", "b", "c", "d", "e"].iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn pick_unique_without_replacement() {
        let pool = items();
        let picked = pick(&pool, 5, true).unwrap();
        let set: HashSet<_> = picked.iter().collect();
        assert_eq!(set.len(), 5);
        assert_eq!(picked.len(), 5);

        let picked = pick(&pool, 3, true).unwrap();
        let set: HashSet<_> = picked.iter().collect();
        assert_eq!(set.len(), 3);
        assert!(picked.iter().all(|p| pool.contains(p)));
        assert!(pick(&pool, 6, true).is_err());
    }

    #[test]
    fn pick_validation() {
        let pool = items();
        assert_eq!(pick(&pool, 0, true).unwrap(), Vec::<String>::new());
        assert_eq!(pick(&pool, 0, false).unwrap(), Vec::<String>::new());
        assert!(pick(&[], 1, false).is_err());
        assert!(pick(&[], 1, true).is_err());
        let many = pick(&pool, 20, false).unwrap();
        assert_eq!(many.len(), 20);
        assert!(many.iter().all(|p| pool.contains(p)));
        assert!(pick_index(5, 6, true).is_err());
        assert!(pick_index(0, 1, false).is_err());
        assert!(pick_index(5, 3, true).unwrap().iter().all(|&i| i < 5));
    }

    #[test]
    fn shuffle_keeps_elements() {
        let pool = items();
        let shuffled = shuffle(&pool);
        let mut a = pool.clone();
        let mut b = shuffled.clone();
        a.sort();
        b.sort();
        assert_eq!(a, b);
        // Extremely unlikely to stay sorted for 5 items, but don't assert on
        // randomness; just check repeated shuffles differ at least once.
        let mut differs = false;
        for _ in 0..10 {
            if shuffle(&pool) != pool {
                differs = true;
                break;
            }
        }
        assert!(differs);
        assert!(shuffle(&[]).is_empty());
    }

    #[test]
    fn dice_and_coin() {
        assert!(roll_dice(0, 1).is_err());
        assert!(roll_dice(6, 0).unwrap().is_empty());
        for _ in 0..20 {
            let rolls = roll_dice(6, 10).unwrap();
            assert_eq!(rolls.len(), 10);
            assert!(rolls.iter().all(|&r| (1..=6).contains(&r)));
        }
        assert_eq!(roll_dice(1, 3).unwrap(), vec![1, 1, 1]);
        // Coin should produce both outcomes across many flips.
        let mut heads = false;
        let mut tails = false;
        for _ in 0..100 {
            if flip_coin() {
                heads = true;
            } else {
                tails = true;
            }
        }
        assert!(heads && tails);
    }

    #[test]
    fn parse_list_dedupes_and_trims() {
        let input = " apple \nbanana\n\n  apple\ncherry  \r\nbanana\n";
        assert_eq!(parse_list(input), vec!["apple", "banana", "cherry"]);
        assert!(parse_list("  \n \n").is_empty());
        assert!(parse_list("").is_empty());
    }
}
