//! Tid per adress, tid att läsa in listorna och minne. Samma upplägg som i Blood-versionen.
use crate::{blocks, cases, engine};
use adblock::{Engine, url_parser};
use std::{fs, hint::black_box, time::Instant};

pub fn run(path: &str, rounds: usize, lists: &[String]) {
    let text = fs::read_to_string(path).unwrap();
    let cases = cases(&text);
    let before = memory();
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
    println!("minne_fore_byte;{before}");
    println!("minne_efter_byte;{}", memory());
}

/// Privat minne enligt Windows, samma mått som i Blood-versionen.
fn memory() -> usize {
    #[repr(C)]
    #[derive(Default)]
    struct Counters {
        cb: u32,
        faults: u32,
        sizes: [usize; 9],
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> isize;
        fn K32GetProcessMemoryInfo(process: isize, counters: *mut Counters, cb: u32) -> i32;
    }
    let mut c = Counters::default();
    // SAFETY: strukturen följer PROCESS_MEMORY_COUNTERS_EX och storleken anges.
    unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, size_of::<Counters>() as u32) };
    c.sizes[8]
}
