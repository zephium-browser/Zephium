//! CPU-only measurement. Never starts the desktop or a page engine.
fn main() -> anyhow::Result<()> {
    zephium_shell::measure::canvas_cost()
}
