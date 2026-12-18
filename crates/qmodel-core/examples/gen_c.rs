use qmodel_core::codegen::{generate_files, Language};
use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 2 {
        eprintln!("usage: gen_c <model.qmodel> <out_dir> [c|rust]");
        std::process::exit(2);
    }
    let lang = match args.get(2).map(|s| s.to_ascii_lowercase()).as_deref() {
        Some("rust") | Some("rs") => Language::Rust,
        _ => Language::C,
    };
    let text = std::fs::read_to_string(&args[0]).expect("read model");
    let out = PathBuf::from(&args[1]);
    let files = generate_files(&text, lang).unwrap_or_else(|e| {
        eprintln!("error: {}", e);
        std::process::exit(1);
    });
    for f in &files {
        let p = out.join(&f.path);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).expect("mkdir");
        }
        std::fs::write(&p, &f.content).expect("write");
        println!("generated {}", p.display());
    }
}
