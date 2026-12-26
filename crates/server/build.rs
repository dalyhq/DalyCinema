//! Вшивает в сервер фразы из `locales/<код>/`: новый язык — новая папка, код не меняется.
//! `server.json` — фразы под ключами, `phrases.json` — переводы того, что в коде записано по-русски.

use std::{env, error::Error, fs, path::Path};

fn main() -> Result<(), Box<dyn Error>> {
    let locales = Path::new(&env::var("CARGO_MANIFEST_DIR")?).join("../../locales").canonicalize()?;
    // Папка целиком: так пересборку вызывает и новый язык
    println!("cargo:rerun-if-changed={}", locales.display());
    let mut dirs: Vec<_> = fs::read_dir(&locales)?.map(|d| d.map(|d| d.path())).collect::<Result<_, _>>()?;
    dirs.sort();
    for (name, out) in [("server.json", "locales.rs"), ("phrases.json", "phrases.rs")] {
        let mut list = String::from("const FILES: &[(&str, &str)] = &[\n");
        for dir in &dirs {
            let (file, code) = (dir.join(name), dir.file_name().unwrap_or_default().to_string_lossy());
            if file.is_file() {
                list += &format!("    ({code:?}, include_str!({file:?})),\n");
            }
        }
        fs::write(Path::new(&env::var("OUT_DIR")?).join(out), list + "];\n")?;
    }
    Ok(())
}
