//! Текстовый WebAssembly со входа → модуль на выход: `cargo run -p dalycinema-plugin --example wat < in.wat > out.wasm`.
use std::io::{self, Read, Write};

fn main() -> io::Result<()> {
    let mut text = String::new();
    io::stdin().read_to_string(&mut text)?;
    io::stdout().write_all(&wat::parse_str(&text).map_err(io::Error::other)?)
}
