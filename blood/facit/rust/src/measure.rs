//! Tid per adress och tid att läsa in listorna. Samma upplägg som i Blood-versionen.
use crate::{blocks, cases, engine};
use adblock::{Engine, url_parser};
use std::{fs, hint::black_box, time::Instant};

pub fn run(path: &str, rounds: usize, lists: &[String]) {
    let text = fs::read_to_string(path).unwrap();
    let cases = cases(&text);
    let start = Instant::now();
    let built = engine(lists);
    let build = start.elapsed();
    let data = built.serialize();
    drop(built);

    let mut loaded = Engine::default();
    let start = Instant::now();
    loaded.deserialize(&data).unwrap();
    let load = start.elapsed();
    let sources: Vec<_> = cases.iter().map(|c| url_parser::parse_url(c.1)).collect();
    println!("inlasning_text_us;{}", build.as_micros());
    println!("inlasning_fardig_us;{}", load.as_micros());
    println!("motor_byte;{}", data.len());
    for round in 0..rounds {
        let start = Instant::now();
        let mut hits = 0u64;
        for ((url, _, kind), source) in cases.iter().zip(&sources) {
            hits += u64::from(black_box(blocks(&loaded, url, source.as_ref(), kind)));
        }
        let ns = start.elapsed().as_nanos() as f64 / cases.len() as f64;
        println!("adress_ns;{ns:.1};varv={round};stoppade={hits}");
    }
}

/// En färdig motor som bara används då och då, som i webbläsaren. Den som startade programmet
/// läser av minnet när det har skrivit "redo", och stänger sedan dess indata.
pub fn rest(path: &str, addresses: &str) {
    let mut loaded = Engine::default();
    loaded.deserialize(&fs::read(path).unwrap()).unwrap();
    let mut hits = 0u64;
    {
        let text = fs::read_to_string(addresses).unwrap();
        for (url, page, kind) in cases(&text).into_iter().take(2000) {
            hits += u64::from(blocks(&loaded, url, url_parser::parse_url(page).as_ref(), kind));
        }
    }
    println!("redo;{hits}");
    let _ = std::io::stdin().read_line(&mut String::new());
    drop(loaded);
}
