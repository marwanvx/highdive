use crate::{
    adapters::{Button, Input, InputEvent},
    capture::filter::gnome::Shell,
    keymap::{Active, Keymap, Step},
    keys::Injected,
};
use futures_util::StreamExt;
use highdive_core::action::Text;
use reis::{
    ei,
    event::{Connection, Device, DeviceCapability as Cap, EiEvent},
};
use rustix::io::Errno;
use std::{
    fs::File,
    io,
    os::{
        fd::OwnedFd,
        unix::{fs::FileExt, net::UnixStream},
    },
    time::Duration,
};
use tokio::sync::watch;

pub struct EisInput {
    devices: watch::Receiver<Vec<Device>>,
    /// Latest (layout group, locked modifiers) the compositor reported for the keyboard.
    modifiers: watch::Receiver<(u32, u32)>,
    connection: Connection,
    injected: Injected,
    /// Types text the active keyboard layout lacks.
    any_text: Option<Shell>,
}

fn disconnected() -> io::Error {
    io::Error::new(
        io::ErrorKind::NotConnected,
        "EIS disconnected or device unavailable",
    )
}

async fn drive(
    fd: OwnedFd,
    send: watch::Sender<Vec<Device>>,
    modifiers: watch::Sender<(u32, u32)>,
    ready: tokio::sync::oneshot::Sender<Connection>,
) -> io::Result<()> {
    let context = ei::Context::new(UnixStream::from(fd))?;
    let (conn, mut events) = tokio::time::timeout(
        Duration::from_secs(3),
        context.handshake_tokio("highdive", ei::handshake::ContextType::Sender),
    )
    .await?
    .map_err(io::Error::other)?;
    ready.send(conn.clone()).map_err(|_| disconnected())?;
    let mut sequence = 0u32;
    loop {
        let event = tokio::select! {
            _ = send.closed() => return Ok(()),
            event = events.next() => event.ok_or_else(disconnected)?.map_err(io::Error::other)?,
        };
        match event {
            EiEvent::SeatAdded(e) => e.seat.bind_capabilities(
                Cap::PointerAbsolute | Cap::Pointer | Cap::Button | Cap::Scroll | Cap::Keyboard,
            ),
            EiEvent::DeviceResumed(e) => {
                sequence = sequence.wrapping_add(1);
                e.device.device().start_emulating(conn.serial(), sequence);
                send.send_modify(|list| list.push(e.device));
            }
            EiEvent::KeyboardModifiers(e) => {
                modifiers.send_replace((e.group, e.locked));
            }
            EiEvent::DevicePaused(e) => send.send_modify(|list| list.retain(|d| *d != e.device)),
            EiEvent::DeviceRemoved(e) => send.send_modify(|list| list.retain(|d| *d != e.device)),
            EiEvent::Disconnected(_) => return Err(disconnected()),
            _ => {}
        }
        flush(&conn).await?;
    }
}

const FLUSH_LIMIT: Duration = Duration::from_secs(2);
/// Text is written in runs of about this many key steps, so the socket is never asked for all of it
/// and a Stop takes effect between runs.
const RUN: usize = 64;

async fn flush(connection: &Connection) -> io::Result<()> {
    let connection = connection.clone();
    drain(move || connection.flush()).await
}

/// Write what is queued, waiting while the socket is full. A cancelled wait hands the rest to a
/// thread: a press already sent must not lose its release.
async fn drain<F>(flush: F) -> io::Result<()>
where
    F: Fn() -> rustix::io::Result<()> + Clone + Send + 'static,
{
    struct Rest<F: Fn() -> rustix::io::Result<()> + Send + 'static>(Option<F>);
    impl<F: Fn() -> rustix::io::Result<()> + Send + 'static> Drop for Rest<F> {
        fn drop(&mut self) {
            if let Some(flush) = self.0.take() {
                std::thread::spawn(move || {
                    let until = std::time::Instant::now() + FLUSH_LIMIT;
                    while flush() == Err(Errno::AGAIN) && std::time::Instant::now() < until {
                        std::thread::sleep(Duration::from_millis(2));
                    }
                });
            }
        }
    }
    let until = tokio::time::Instant::now() + highdive_core::budget::scaled(FLUSH_LIMIT);
    let mut rest = Rest(Some(flush.clone()));
    loop {
        match flush() {
            Err(Errno::AGAIN) if tokio::time::Instant::now() < until => {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
            done => {
                rest.0 = None;
                return done.map_err(io::Error::from);
            }
        }
    }
}

/// The length of the next run of key steps: `RUN` or more, ending where no key is down.
fn run_len(steps: &[Step]) -> usize {
    let mut down = 0i32;
    for (i, step) in steps.iter().enumerate() {
        if let Step::Key { down: press, .. } = step {
            down += if *press { 1 } else { -1 };
        }
        if down == 0 && i + 1 >= RUN {
            return i + 1;
        }
    }
    steps.len()
}

impl EisInput {
    pub async fn connect(fd: OwnedFd) -> io::Result<Self> {
        let (send, mut devices) = watch::channel(Vec::new());
        let (mods_tx, modifiers) = watch::channel((0, 0));
        let (ready, rx) = tokio::sync::oneshot::channel();
        // reis's event converter is !Send. Keep it on one thread and publish only resumed devices.
        std::thread::Builder::new()
            .name("highdive-eis".into())
            .spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()?;
                runtime.block_on(drive(fd, send, mods_tx, ready))
            })?;
        tokio::time::timeout(Duration::from_secs(3), async {
            let connection = rx.await.map_err(|_| disconnected())?;
            devices
                .wait_for(|list| {
                    list.iter().any(|d| d.has_capability(Cap::Keyboard))
                        && list.iter().any(|d| d.has_capability(Cap::Button))
                        && list.iter().any(|d| d.has_capability(Cap::PointerAbsolute))
                        && list.iter().any(|d| d.has_capability(Cap::Scroll))
                })
                .await
                .map_err(|_| disconnected())?;
            Ok(Self {
                devices,
                modifiers,
                connection,
                injected: Injected::default(),
                any_text: None,
            })
        })
        .await?
    }
}

impl EisInput {
    pub fn type_any_text_with(&mut self, shell: &Shell) {
        self.any_text = shell.text_input();
    }

    /// Text with a character the layout lacks. Sensitive text never goes over the session bus.
    async fn commit(&self, text: &Text, lacking: io::Error) -> io::Result<()> {
        let why = match &self.any_text {
            _ if text.sensitive => "sensitive text is typed with keys only",
            None => "typing it anyway needs the current Highdive extension: log out and in once",
            Some(shell) if shell.commit_text(&text.text).await? => return Ok(()),
            Some(_) => "the focused place takes only what the keyboard types",
        };
        Err(io::Error::new(lacking.kind(), format!("{lacking}; {why}")))
    }

    pub fn key_code(&self, c: char, alone: bool) -> io::Result<u32> {
        let devices = self.devices.borrow();
        let d = devices
            .iter()
            .find(|d| d.has_capability(Cap::Keyboard))
            .ok_or_else(disconnected)?;
        let keymap = Keymap::from_text(&keymap_text(d)?)?;
        let (group, locked) = *self.modifiers.borrow();
        let active = Active {
            group,
            locked,
            ime: false,
            switch_group: false,
        };
        let codes = keymap.shortcut(&[], c, active, alone)?;
        codes
            .last()
            .copied()
            .ok_or(io::ErrorKind::InvalidInput.into())
    }

    /// When this input pressed Escape, for the double Escape watcher to tell it from the user's.
    pub fn injected(&self) -> Injected {
        self.injected.clone()
    }
}

fn keymap_text(device: &Device) -> io::Result<Vec<u8>> {
    let map = device.keymap().ok_or_else(disconnected)?;
    if map.type_ != ei::keyboard::KeymapType::Xkb {
        return Err(io::ErrorKind::Unsupported.into());
    }
    let mut text = vec![0; map.size as usize];
    File::from(map.fd.try_clone()?).read_exact_at(&mut text, 0)?;
    while text.last() == Some(&0) {
        text.pop();
    }
    Ok(text)
}

const KEY_ESC: u32 = 1;

fn timestamp() -> u64 {
    let now = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
    now.tv_sec as u64 * 1_000_000 + now.tv_nsec as u64 / 1000
}

fn validate_chord(keys: &[u32]) -> io::Result<()> {
    if keys.is_empty()
        || keys.len() > 16
        || keys
            .iter()
            .enumerate()
            .any(|(i, k)| !(1..=0x2ff).contains(k) || keys[..i].contains(k))
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(())
}

fn evdev(button: Button) -> u32 {
    match button {
        Button::Left => 0x110,
        Button::Right => 0x111,
        Button::Middle => 0x112,
    }
}

fn wheel(steps: i32) -> io::Result<i32> {
    steps
        .checked_mul(120)
        .ok_or(io::ErrorKind::InvalidInput.into())
}

fn target<'a, T: 'a>(mut matches: impl Iterator<Item = &'a T>) -> io::Result<&'a T> {
    let first = matches.next().ok_or_else(disconnected)?;
    if matches.next().is_some() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(first)
}

impl Input for EisInput {
    async fn dispatch(
        &mut self,
        authorized: highdive_core::action::Authorized,
    ) -> io::Result<Option<crate::adapters::HeldButton>> {
        let highdive_core::action::Effect::Input(event) = authorized.into_action().effect else {
            return Err(io::Error::other("unsupported EIS action"));
        };
        self.devices.has_changed().map_err(|_| disconnected())?;
        let devices = self.devices.borrow().clone();
        let find = |cap| {
            devices
                .iter()
                .find(|d| d.has_capability(cap))
                .ok_or_else(disconnected)
        };
        let frame = |device: &Device| device.device().frame(self.connection.serial(), timestamp());
        let pointer = |x: f64, y: f64| {
            target(devices.iter().filter(|d| {
                d.has_capability(Cap::PointerAbsolute)
                    && d.regions().iter().any(|r| {
                        let (left, top) = (f64::from(r.x), f64::from(r.y));
                        (left..left + f64::from(r.width)).contains(&x)
                            && (top..top + f64::from(r.height)).contains(&y)
                    })
            }))
        };
        let motion = |d: &Device, x: f64, y: f64| {
            d.interface::<ei::PointerAbsolute>()
                .ok_or_else(disconnected)?
                .motion_absolute(x as f32, y as f32);
            frame(d);
            io::Result::Ok(())
        };
        let hold = matches!(event, InputEvent::Hold(_));
        match event {
            InputEvent::Move { x, y } => motion(pointer(x, y)?, x, y)?,
            InputEvent::Drag { x, y, button } => {
                use ei::button::ButtonState::*;
                pointer(x, y)?;
                let d = find(Cap::Button)?.clone();
                let buttons = d
                    .interface::<ei::Button>()
                    .ok_or_else(disconnected)?
                    .clone();
                let connection = self.connection.clone();
                let code = evdev(button);
                buttons.button(code, Press);
                frame(&d);
                let held = crate::adapters::HeldButton::new(move || {
                    buttons.button(code, Released);
                    d.device().frame(connection.serial(), timestamp());
                    connection.flush()?;
                    Ok(())
                });
                flush(&self.connection).await?;
                return Ok(Some(held));
            }
            InputEvent::Click(button) | InputEvent::DoubleClick(button) => {
                use ei::button::ButtonState::*;
                let d = find(Cap::Button)?;
                let buttons = d.interface::<ei::Button>().ok_or_else(disconnected)?;
                let code = evdev(button);
                let count = if matches!(event, InputEvent::DoubleClick(_)) {
                    2
                } else {
                    1
                };
                for _ in 0..count {
                    for state in [Press, Released] {
                        buttons.button(code, state);
                        frame(d);
                    }
                }
            }
            InputEvent::Scroll { dx, dy } => {
                let d = find(Cap::Scroll)?;
                let (x, y) = (wheel(dx)?, wheel(dy)?);
                if (x, y) == (0, 0) {
                    return Ok(None);
                }
                let axis = d.interface::<ei::Scroll>().ok_or_else(disconnected)?;
                axis.scroll_discrete(x, y);
                frame(d);
            }
            InputEvent::Text(text) => {
                use ei::keyboard::KeyState::*;
                let d = find(Cap::Keyboard)?;
                let keyboard = d.interface::<ei::Keyboard>().ok_or_else(disconnected)?;
                // The keymap is not Send, so it goes before the first wait.
                let steps = {
                    let keymap = Keymap::from_text(&keymap_text(d)?)?;
                    let (group, locked) = *self.modifiers.borrow();
                    // EIS has no way to change the user's layout, so other groups are refused.
                    let active = Active {
                        group,
                        locked,
                        ime: false,
                        switch_group: false,
                    };
                    keymap.plan(&text.text, active)
                };
                let steps = match steps {
                    Err(e) if e.kind() == io::ErrorKind::Unsupported => {
                        self.commit(&text, e).await?;
                        return Ok(None);
                    }
                    steps => steps?,
                };
                let mut left = steps.as_slice();
                while !left.is_empty() {
                    let (run, after) = left.split_at(run_len(left));
                    for step in run {
                        let Step::Key { code, down } = *step else {
                            return Err(io::ErrorKind::Unsupported.into());
                        };
                        keyboard.key(code, if down { Press } else { Released });
                        frame(d);
                    }
                    flush(&self.connection).await?;
                    // Lets the stop watcher run between runs.
                    tokio::task::yield_now().await;
                    left = after;
                }
            }
            // Accessibility's job (`Values::set`), never injected input.
            InputEvent::Element(_) => return Err(io::ErrorKind::Unsupported.into()),
            InputEvent::Chord(keys) | InputEvent::Hold(keys) => {
                use ei::keyboard::KeyState::*;
                validate_chord(&keys)?;
                let d = find(Cap::Keyboard)?.clone();
                let keyboard = d
                    .interface::<ei::Keyboard>()
                    .ok_or_else(disconnected)?
                    .clone();
                if keys.contains(&KEY_ESC) {
                    self.injected.escape(std::time::Instant::now());
                }
                for &k in &keys {
                    keyboard.key(k, Press);
                    frame(&d);
                }
                let connection = self.connection.clone();
                let held = crate::adapters::HeldButton::new(move || {
                    for &k in keys.iter().rev() {
                        keyboard.key(k, Released);
                        d.device().frame(connection.serial(), timestamp());
                    }
                    connection.flush()?;
                    Ok(())
                });
                if hold {
                    flush(&self.connection).await?;
                    return Ok(Some(held));
                }
                held.release()?;
            }
        }
        flush(&self.connection).await?;
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuses_missing_or_ambiguous_pointer_targets() {
        assert!(target([0u8; 0].iter()).is_err());
        assert!(target([1, 2].iter()).is_err());
        assert_eq!(target([1].iter()).unwrap(), &1);
    }

    #[tokio::test]
    async fn closed_eis_socket_cannot_enable_input() {
        let (socket, peer) = UnixStream::pair().unwrap();
        drop(peer);
        assert!(EisInput::connect(socket.into()).await.is_err());
    }

    #[test]
    fn cancellation_and_normal_completion_release_exactly_once() {
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };
        let count = Arc::new(AtomicUsize::new(0));
        for cancel in [true, false] {
            let shared = count.clone();
            let held = crate::adapters::HeldButton::new(move || {
                shared.fetch_add(1, Ordering::Relaxed);
                Ok(())
            });
            if cancel {
                drop(held)
            } else {
                held.release().unwrap()
            }
        }
        assert_eq!(count.load(Ordering::Relaxed), 2);
    }

    /// A socket with more queued than it takes, and a reader that starts late and is slow.
    fn queued() -> (ei::Context, std::thread::JoinHandle<usize>, usize) {
        use std::io::Read;
        let (socket, mut peer) = UnixStream::pair().unwrap();
        let context = ei::Context::new(socket).unwrap();
        let handshake = context.handshake();
        const NAMES: usize = 4096;
        for _ in 0..NAMES {
            handshake.name(&"x".repeat(200));
        }
        let reader = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            let (mut chunk, mut total) = ([0; 8192], 0);
            peer.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
            while let Ok(n @ 1..) = peer.read(&mut chunk) {
                total += n;
                std::thread::sleep(Duration::from_millis(1));
            }
            total
        });
        (context, reader, NAMES * 200)
    }

    #[tokio::test]
    async fn a_full_socket_is_waited_for_and_a_cancelled_wait_still_sends_the_rest() {
        for cancel in [false, true] {
            let (context, reader, least) = queued();
            // What one plain flush did with this much queued.
            assert_eq!(context.flush(), Err(Errno::AGAIN));
            let shared = context.clone();
            let sent = drain(move || shared.flush());
            if cancel {
                tokio::time::timeout(Duration::from_millis(20), sent)
                    .await
                    .expect_err("the reader has not started");
            } else {
                sent.await.unwrap();
            }
            assert!(reader.join().unwrap() > least, "cancel: {cancel}");
        }
    }

    #[test]
    fn a_run_of_typing_ends_with_no_key_down() {
        let key = |down| Step::Key { code: 30, down };
        // Shift held over many letters stays in one run.
        let mut steps = vec![key(true)];
        (0..RUN).for_each(|_| steps.extend([key(true), key(false)]));
        steps.push(key(false));
        steps.extend([key(true), key(false)]);
        assert_eq!(run_len(&steps), steps.len() - 2);
        assert_eq!(run_len(&steps[steps.len() - 2..]), 2);
    }

    #[test]
    fn wheel_units_do_not_wrap() {
        assert_eq!(wheel(-3).unwrap(), -360);
        assert!(wheel(i32::MAX).is_err());
    }

    #[test]
    fn refuses_invalid_chords_before_pressing_any_key() {
        for keys in [&[][..], &[42, 42], &[0], &[42, 0x300], &[1; 17]] {
            assert!(validate_chord(keys).is_err());
        }
        validate_chord(&[42, 30]).unwrap();
    }
    #[tokio::test]
    #[ignore = "requires an isolated GNOME Wayland desktop with a remembered input grant"]
    async fn gtk_delivery() -> io::Result<()> {
        use std::{
            io::{BufRead, BufReader},
            process::{Command, Stdio},
        };
        if !crate::linux::live_portal_enabled() {
            return Ok(());
        }
        fn authorize(event: InputEvent) -> highdive_core::action::Authorized {
            use highdive_core::action::*;
            let target = if matches!(event, InputEvent::Chord(_)) {
                Target::Focused
            } else {
                Target::Pointer
            };
            let action = Action {
                target,
                effect: Effect::Input(event),
            };
            let mut executor = Executor::new(action.target.clone(), action.effect.clone());
            let context = highdive_core::action::Context::focused(1);
            match executor.execute_in(action.clone(), context.clone(), |a| a) {
                Ok(authorized) => authorized,
                Err(Blocked::Confirm(prompt)) => {
                    executor.approve(prompt);
                    executor
                        .execute_in(action, context, |a| a)
                        .unwrap_or_else(|_| panic!("blocked test input"))
                }
                Err(_) => panic!("blocked test input"),
            }
        }
        let mut session =
            crate::portal::PortalSession::open(crate::portal::Authorization::Restore).await?;
        let fd = session
            .take_eis()
            .ok_or_else(|| io::Error::other("no EIS connection"))?;
        let mut input = EisInput::connect(fd).await?;
        let mut child = Command::new("python3")
            .arg("tests/manual/eis.py")
            .stdout(Stdio::piped())
            .spawn()?;
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let mut observed = |stage: usize| -> io::Result<()> {
            let line = lines
                .next()
                .ok_or_else(|| io::Error::other(format!("GTK timeout at stage {stage}")))??;
            assert_eq!(line, stage.to_string());
            println!("GTK observed stage {stage}");
            Ok(())
        };
        let result = async {
            observed(1)?;
            input
                .dispatch(authorize(InputEvent::Move { x: 350., y: 250. }))
                .await?;
            tokio::time::sleep(Duration::from_millis(50)).await;
            for (i, event) in [
                InputEvent::Move { x: 307., y: 223. },
                InputEvent::Click(Button::Left),
                InputEvent::Scroll { dx: 0, dy: 3 },
                InputEvent::Chord(vec![66]),
            ]
            .into_iter()
            .enumerate()
            {
                input.dispatch(authorize(event)).await?;
                observed(i + 2)?;
            }
            Ok(())
        }
        .await;
        let _ = child.kill();
        child.wait()?;
        session.close().await.map_err(io::Error::other)?;
        result
    }
}
