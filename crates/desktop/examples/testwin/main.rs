//! The window the Windows desktop tests look at and act on: it writes down every message it gets, one JSON object a
//! line on standard output, and takes commands, one a line, on standard input. It ends when that input closes, so a
//! test that dies leaves no window behind. Never shipped.
//!
//! Arguments: `--title T`, `--at X Y` and `--size W H` (client area, physical pixels), `--monitor N` (the primary
//! is 0, the rest left to right; `--at` is then relative to it), `--borderless`, `--topmost`, `--tool`.
//!
//! Commands: `freeze`, `thaw`, `hide` (from capture), `show`, `minimize`, `disable`, `enable`, `paint` (the background,
//! grey or magenta), `fade` (half transparent), `solid`, `menu` (opens it), `cancel` (closes it), `state`, `close`.
#![windows_subsystem = "windows"]

#[cfg(windows)]
mod window;

fn main() {
    #[cfg(windows)]
    window::run();
}
