use std::{error::Error, path::PathBuf};

fn main() -> Result<(), Box<dyn Error>> {
    let output = std::env::args_os()
        .nth(1)
        .map_or_else(|| PathBuf::from("docs/examples"), PathBuf::from);
    tallydesklet::app::render_examples(&output)
}
