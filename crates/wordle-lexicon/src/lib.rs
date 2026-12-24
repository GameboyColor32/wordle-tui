//! The sorted dictionary is memory-mapped as part of the executable.
//! No startup allocation, hash table, or per-guess case conversion.
const WORDS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/words.bin"));

pub fn contains(uppercase: &[u8; 5]) -> bool {
    WORDS.as_chunks::<5>().0.binary_search(uppercase).is_ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn all_entries_are_searchable() {
        for word in include_str!("../data/words.txt").lines() {
            assert!(super::contains(
                word.to_ascii_uppercase().as_bytes().try_into().unwrap()
            ));
        }
        assert!(!super::contains(b"ZZZZZ"));
    }
}
