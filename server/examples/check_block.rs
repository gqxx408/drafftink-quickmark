//! 开发辅助：打印某区块图每格填涂度，用于阈值诊断。
use quickmark_server::marking::objective::{recognize_choices_with_count, MIN_FILL};

fn main() {
    let path = std::env::args().nth(1).unwrap_or_else(|| {
        "data/scans/blocks/demo_sheet_block02_objective.png".into()
    });
    let img = image::open(&path).unwrap().to_luma8();
    let opts: Vec<String> = ["A", "B", "C", "D"].iter().map(|s| s.to_string()).collect();
    let got = recognize_choices_with_count(&img, &opts, 1, 20, None);
    println!("min fill = {MIN_FILL}");
    for a in got.iter().take(12) {
        let ratios: Vec<String> = a.fill_ratios.iter().map(|r| format!("{r:.2}")).collect();
        println!("q{}: [{}] -> {:?} uncertain={}", a.question_no, ratios.join(","), a.detected, a.uncertain);
    }
}
