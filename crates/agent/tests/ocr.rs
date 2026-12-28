#![cfg(target_os = "linux")]
use highdive_agent::{run::Tools, tools::parse, x11::X11Desktop};
use highdive_desktop::x11::X11;
use x11rb::{connection::Connection, protocol::xproto::*};

#[tokio::test]
#[ignore = "dedicated Xvfb and session bus, and Tesseract with English data, its own or downloaded"]
async fn read_an_image_only_field() {
    assert_eq!(std::env::var("HIGHDIVE_TEST_XVFB").as_deref(), Ok("1"));
    let (c, screen) = x11rb::connect(None).unwrap();
    let screen = &c.setup().roots[screen];
    let win = c.generate_id().unwrap();
    c.create_window(
        0,
        win,
        screen.root,
        40,
        30,
        400,
        200,
        0,
        WindowClass::INPUT_OUTPUT,
        0,
        &CreateWindowAux::new(),
    )
    .unwrap()
    .check()
    .unwrap();
    c.map_window(win).unwrap().check().unwrap();
    c.set_input_focus(InputFocus::PARENT, win, 0u32)
        .unwrap()
        .check()
        .unwrap();
    let gc = c.generate_id().unwrap();
    c.create_gc(gc, win, &CreateGCAux::new())
        .unwrap()
        .check()
        .unwrap();
    let mut tools = Tools::new(X11Desktop::new(X11::connect().unwrap()), |_| {
        std::future::ready(false)
    });
    for (pgm, expected) in [
        (include_bytes!("fixtures/ocr/eng.pgm"), "Hello world"),
        (include_bytes!("fixtures/ocr/time.pgm"), "Meeting at 10:30"),
    ] {
        let data: Vec<_> = pgm
            .strip_prefix(b"P5\n300 60\n255\n")
            .unwrap()
            .iter()
            .flat_map(|&v| [v, v, v, 0])
            .collect();
        c.put_image(
            ImageFormat::Z_PIXMAP,
            win,
            gc,
            300,
            60,
            10,
            20,
            0,
            screen.root_depth,
            &data,
        )
        .unwrap()
        .check()
        .unwrap();
        let shot = tools.run("1", parse("screenshot", "{}").unwrap()).await;
        assert!(shot.ok, "{}", shot.text);
        let request = parse("read_text", r#"{"region":{"x":10,"y":20,"w":300,"h":60}}"#).unwrap();
        let result = tools.run("2", request).await;
        assert!(
            result.ok && result.text.contains(expected),
            "{}",
            result.text
        );
    }
}
