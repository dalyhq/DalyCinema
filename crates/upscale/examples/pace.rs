//! Скорость сетей на этой машине: `cargo run --release -p dalycinema-upscale --example pace [потоков]`

use std::time::Instant;

use dalycinema_upscale::{Net, file};

fn main() -> anyhow::Result<()> {
    let threads =
        std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or_else(|| std::thread::available_parallelism().map_or(1, usize::from));
    let size = (1920, 1080);
    for name in ["light", "fine", "max"] {
        let net = Net::parse(file(name).unwrap_or_default())?;
        let frame: Vec<f32> = (0..size.0 * size.1 * net.deep()).map(|i| (i % 251) as f32 / 251.0).collect();
        let mut out = vec![0u16; 4 * size.0 * size.1];
        net.run(&frame, size, threads, |v| (v * 1023.0) as u16, &mut out);
        // Лучший из кадров: соседи по машине мешают, но не помогают
        let started = Instant::now();
        let mut best = f64::MAX;
        while started.elapsed().as_secs() < 3 {
            let start = Instant::now();
            net.run(&frame, size, threads, |v| (v * 1023.0) as u16, &mut out);
            best = best.min(start.elapsed().as_secs_f64());
        }
        println!("{name}: {:.1} мс на кадр 1080p, потоков {threads}", best * 1000.0);
    }
    Ok(())
}
