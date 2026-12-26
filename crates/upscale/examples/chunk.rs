//! Один кусок без сервера: `… --example chunk '{"source": …}'`
fn main() -> anyhow::Result<()> {
    dalycinema_upscale::work::command_line(&std::env::args().skip(1).collect::<Vec<_>>())
}
