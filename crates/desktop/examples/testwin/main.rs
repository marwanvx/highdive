//! The window the Windows desktop tests look at and act on: it writes down every message it gets, one JSON object a
//! line on standard output, and takes commands, one a line, on standard input. It ends when that input closes, so a
//! test that dies leaves no window behind. Never shipped.
//!
//! Arguments: `--title T`, `--at X Y` and `--size W H` (client area, physical pixels), `--monitor N` (the primary
//! is 0, the rest left to right; `--at` is then relative to it), `--borderless`, `--topmost`, `--tool`. For overlays:
//! `--bare` (no controls or menu), `--no-activate`, `--click-through`, `--disabled`, `--composition`, `--alpha N`,
//! `--color-key` (the grey is see-through), `--per-pixel W H` (opaque in that top-left part only), `--region W H`.
//!
//! With `--release-guard` alone it is instead the process that releases held keys after a kill, and with
//! `--guard-lines FILE` one that only writes down what that process is told.
//!
//! Commands: `freeze`, `thaw`, `hide` (from capture), `show`, `minimize`, `disable`, `enable`, `paint` (the background,
//! grey or magenta), `fade` (half transparent), `solid`, `menu` (opens it), `cancel` (closes it), `state`, `close`.
#![windows_subsystem = "windows"]

#[cfg(windows)]
mod window;

fn main() {
    #[cfg(windows)]
    match std::env::args().nth(1).as_deref() {
        Some("--release-guard") => highdive_desktop::release_guard(),
        Some("--guard-lines") => {
            let file = std::env::args().nth(2).expect("--guard-lines FILE");
            let mut file = std::fs::File::create(file).unwrap();
            std::io::copy(&mut std::io::stdin(), &mut file).unwrap();
        }
        _ => window::run(),
    }
}
