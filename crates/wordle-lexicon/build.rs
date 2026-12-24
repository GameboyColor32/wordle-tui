use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=data/words.txt");
    let source = fs::read_to_string("data/words.txt").expect("read word list");
    let mut words: Vec<[u8; 5]> = source
        .lines()
        .map(|line| {
            assert!(
                line.bytes().all(|b| b.is_ascii_lowercase()),
                "invalid word: {line}"
            );
            line.to_ascii_uppercase()
                .as_bytes()
                .try_into()
                .expect("five letters")
        })
        .collect();
    words.sort_unstable();
    assert!(
        !words.is_empty() && words.windows(2).all(|w| w[0] != w[1]),
        "empty or duplicate list"
    );
    let path = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("words.bin");
    fs::write(path, words.as_flattened()).expect("write compact dictionary");
}
