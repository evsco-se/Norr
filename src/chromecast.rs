//! Google Cast is independent of WebView2 Remote Playback and Windows Win+K.
//! Only the trusted menu can discover devices, choose a target or send commands.
mod discovery;
mod media;
mod transport;
mod youtube;

use crate::{App, CAST_RESULT};
pub(crate) use media::{Candidate, Media, youtube_id};
use serde_json::{Value, json};
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use transport::State;
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::WindowsAndMessaging::PostMessageW,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub name: String,
    pub addr: SocketAddr,
}

fn manual_device(text: &str) -> Result<Device, &'static str> {
    let ip = text
        .trim()
        .parse::<Ipv4Addr>()
        .ok()
        .filter(|ip| discovery::allowed_ip(*ip))
        .ok_or("Ange en lokal IPv4-adress till din Chromecast, till exempel 192.168.1.40.")?;
    Ok(Device {
        name: ip.to_string(),
        addr: (ip, 8009).into(),
    })
}

type Pause = Box<dyn FnOnce()>;
const INVALID: &str = "Välj en Chromecast i listan igen.";
const FAILED: &str = "Kunde inte starta Chromecast. Försök igen.";
const TIMEOUT: Duration = Duration::from_secs(8);
struct Selection {
    id: u64,
    device: Device,
    start: Instant,
}
enum Control {
    Pause,
    Play,
    Stop,
}

struct Link {
    name: String,
    state: Option<State>,
    controls: Sender<Control>,
    pause_local: Option<Pause>,
    waiting: bool,
}
enum Event {
    Devices(Result<Vec<Device>, String>),
    Playback(Result<State, String>),
}
struct Notify {
    window: usize,
    events: Sender<Event>,
}
impl Notify {
    fn send(&self, event: Event) {
        if self.events.send(event).is_ok() {
            let hwnd = HWND(self.window as *mut _);
            let _ = unsafe { PostMessageW(Some(hwnd), CAST_RESULT, WPARAM(0), LPARAM(0)) };
        }
    }
}

// One worker owns the entire socket, including heartbeat and remote controls.
// Closing the menu does not interrupt an active session.
fn playback(
    device: Device,
    media: Media,
    controls: Receiver<Control>,
    notify: &Notify,
) -> Result<(), String> {
    let mut session = transport::Session::start(&device, &media)?;
    notify.send(Event::Playback(Ok(State::Playing)));
    loop {
        let state = match controls.recv_timeout(Duration::from_secs(4)) {
            Ok(Control::Pause) => session.pause()?,
            Ok(Control::Play) => session.play()?,
            Ok(Control::Stop) => {
                session.stop()?;
                break;
            }
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => session.poll()?,
        };
        if state == State::Ended {
            break;
        }
        notify.send(Event::Playback(Ok(state)));
    }
    Ok(())
}

struct Backend {
    discover: fn() -> Result<Vec<Device>, String>,
    playback: fn(Device, Media, Receiver<Control>, &Notify) -> Result<(), String>,
}

impl Default for Backend {
    fn default() -> Self {
        Self {
            discover: discovery::discover,
            playback,
        }
    }
}

#[derive(Default)]
pub(super) struct Controller {
    backend: Backend,
    queue: Option<(Sender<Event>, Receiver<Event>)>,
    devices: Vec<Device>,
    searching: bool,
    discovery_error: Option<String>,
    next_id: u64,
    selection: Option<Selection>,
    link: Option<Link>,
    error: Option<String>,
}
impl Controller {
    pub(super) fn cancel_selection(&mut self) {
        self.selection = None;
    }
    fn notify(&mut self, hwnd: HWND) -> Notify {
        let (sender, _) = self.queue.get_or_insert_with(mpsc::channel);
        Notify {
            window: hwnd.0 as usize,
            events: sender.clone(),
        }
    }
    fn search(&mut self, hwnd: HWND) -> Result<(), &'static str> {
        if self.link.is_some() || self.selection.is_some() || self.searching {
            return Ok(());
        }
        let notify = self.notify(hwnd);
        let discover = self.backend.discover;
        std::thread::Builder::new()
            .name("norr-cast-discovery".into())
            .spawn(move || {
                notify.send(Event::Devices(discover()));
            })
            .map_err(|_| FAILED)?;
        self.searching = true;
        self.devices.clear();
        self.discovery_error = None;
        Ok(())
    }
    fn choose(&mut self, data: &Value) -> Result<u64, &'static str> {
        if self.link.is_some() || self.selection.is_some() {
            return Err("En castning pågår redan.");
        }
        let device = if let Some(ip) = data["ip"].as_str() {
            manual_device(ip)?
        } else {
            let index = data["index"].as_u64().ok_or(INVALID)? as usize;
            self.devices
                .get(index)
                .filter(|d| data["address"] == d.addr.to_string())
                .cloned()
                .ok_or(INVALID)?
        };
        self.error = None;
        self.next_id = self.next_id.wrapping_add(1);
        self.selection = Some(Selection {
            id: self.next_id,
            device,
            start: Instant::now(),
        });
        Ok(self.next_id)
    }
    fn connect(
        &mut self,
        hwnd: HWND,
        selection: Selection,
        media: Media,
        pause_local: Pause,
    ) -> Result<(), &'static str> {
        let notify = self.notify(hwnd);
        let (controls, receiver) = mpsc::channel();
        let name = selection.device.name.clone();
        let playback = self.backend.playback;
        std::thread::Builder::new()
            .name("norr-chromecast".into())
            .spawn(move || {
                let result = playback(selection.device, media, receiver, &notify);
                notify.send(Event::Playback(result.map(|_| State::Ended)));
            })
            .map_err(|_| FAILED)?;
        self.link = Some(Link {
            name,
            state: None,
            controls,
            pause_local: Some(pause_local),
            waiting: false,
        });
        Ok(())
    }
    fn control(&mut self, command: Control) -> Result<(), &'static str> {
        let link = self
            .link
            .as_mut()
            .filter(|link| link.state.is_some() && !link.waiting)
            .ok_or(INVALID)?;
        link.controls
            .send(command)
            .map_err(|_| "Anslutningen till Chromecast har stängts.")?;
        link.waiting = true;
        Ok(())
    }
    fn handle(&mut self, event: Event) -> Option<Pause> {
        match event {
            Event::Devices(result) => {
                self.searching = false;
                match result {
                    Ok(devices) => self.devices = devices,
                    Err(message) => self.discovery_error = Some(message),
                }
            }
            Event::Playback(Ok(State::Ended)) => self.link = None,
            Event::Playback(Err(message)) => {
                self.link = None;
                self.error = Some(message);
            }
            Event::Playback(Ok(state)) => {
                let link = self.link.as_mut()?;
                link.state = Some(state);
                link.waiting = false;
                if state == State::Playing {
                    return link.pause_local.take();
                }
            }
        }
        None
    }
    fn message(&self) -> Value {
        let devices: Vec<_> = self.devices.iter().map(|d| {
            json!({"name":d.name,"address":d.addr.to_string(),"ip":d.addr.ip().to_string()})
        }).collect();
        let active = self.link.as_ref().map(|link| {
            json!({
                "name":link.name,"waiting":link.waiting,
                "state": match link.state {
                    Some(State::Playing) => "playing",
                    Some(State::Paused) => "paused",
                    Some(State::Buffering) => "buffering",
                    _ => "connecting"
                }
            })
        });
        json!({"event":"chromecast", "searching": self.searching, "devices": devices,
            "searchError": self.discovery_error, "error": self.error, "active": active,
            "selecting":self.selection.as_ref().map(|s|&s.device.name)})
    }
}
impl App {
    pub(super) fn cast_command(&self, data: &Value) -> Result<(), &'static str> {
        let mut cast = self.cast.borrow_mut();
        match data["op"].as_str() {
            Some("search") => cast.search(self.hwnd)?,
            Some("start") => {
                let t = self
                    .current()
                    .filter(|t| t.actual_url().is_some_and(|url| url != crate::web::HOME))
                    .ok_or("Öppna en video för att casta.")?;
                let id = cast.choose(data)?;
                drop(cast);
                self.cast_update();
                t.chromecast(id);
                return Ok(());
            }
            Some("pause") => cast.control(Control::Pause)?,
            Some("play") => cast.control(Control::Play)?,
            Some("stop") => cast.control(Control::Stop)?,
            Some("leave") => {
                cast.cancel_selection();
                return Ok(());
            }
            _ => return Err(INVALID),
        }
        drop(cast);
        self.cast_update();
        Ok(())
    }

    pub(crate) fn cast_source(&self, id: u64, source: Result<(Media, Pause), &'static str>) {
        let mut cast = self.cast.borrow_mut();
        let Some(selection) = cast.selection.take_if(|s| s.id == id) else {
            return;
        };
        let result = source.and_then(|(media, pause)| {
            if selection.start.elapsed() > TIMEOUT {
                return Err("Försök välja videon igen.");
            }
            cast.connect(self.hwnd, selection, media, pause)
        });
        if let Err(message) = result {
            cast.error = Some(message.into());
        }
        drop(cast);
        self.cast_update();
    }

    pub(super) fn cast_tick(&self) {
        let mut cast = self.cast.borrow_mut();
        if cast
            .selection
            .as_ref()
            .is_some_and(|s| s.start.elapsed() > TIMEOUT)
        {
            cast.cancel_selection();
            cast.error = Some("Spelaren svarade inte. Försök igen.".into());
            drop(cast);
            self.cast_update();
        }
    }

    pub(super) fn cast_result(&self) {
        loop {
            let mut cast = self.cast.borrow_mut();
            let Some(event) = cast.queue.as_ref().and_then(|(_, rx)| rx.try_recv().ok()) else {
                break;
            };
            let pause = cast.handle(event);
            drop(cast);
            if let Some(pause) = pause {
                pause();
            }
            self.cast_update();
        }
    }
    fn cast_update(&self) {
        let data = self.cast.borrow().message();
        self.panel.send(data);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn test_devices() -> Result<Vec<Device>, String> {
        Ok(vec![Device {
            name: "Test-TV".into(),
            addr: "192.168.1.40:8009".parse().unwrap(),
        }])
    }

    fn test_playback(
        _: Device,
        media: Media,
        receiver: Receiver<Control>,
        notify: &Notify,
    ) -> Result<(), String> {
        if media.youtube.as_deref() != Some("abcDEF_9-12") || !media.url.is_empty() {
            return Err("Oväntad video i testet.".into());
        }
        notify.send(Event::Playback(Ok(State::Playing)));
        while let Ok(command) = receiver.recv() {
            let state = match command {
                Control::Pause => State::Paused,
                Control::Play => State::Playing,
                Control::Stop => break,
            };
            notify.send(Event::Playback(Ok(state)));
        }
        Ok(())
    }

    impl Controller {
        pub(crate) fn use_test_receiver(&mut self) {
            self.backend = Backend {
                discover: test_devices,
                playback: test_playback,
            };
        }
    }

    #[test]
    fn only_user_selected_local_destinations() {
        for ip in [
            "localhost",
            "127.0.0.1",
            "0.0.0.0",
            "9.9.9.9",
            "192.168.1.1:2345",
            "example.com",
        ] {
            assert!(manual_device(ip).is_err());
        }
        let device = manual_device("192.168.2.3").unwrap();
        assert_eq!(device.addr.port(), 8009);
        let mut controller = Controller {
            devices: vec![device],
            ..Default::default()
        };
        assert!(
            controller
                .choose(&json!({"index":0,"address":"192.168.2.4:8009"}))
                .is_err()
        );
        let data = json!({"index":0,"address":"192.168.2.3:8009"});
        let id = controller.choose(&data).unwrap();
        assert!(controller.choose(&data).is_err());
        controller.cancel_selection();
        assert_ne!(controller.choose(&data).unwrap(), id);
    }

    #[test]
    fn only_pause_local_player_once_after_playback_is_confirmed() {
        let mut c = Controller {
            link: Some(Link {
                name: "TV".into(),
                state: None,
                controls: mpsc::channel().0,
                pause_local: Some(Box::new(|| {})),
                waiting: false,
            }),
            ..Default::default()
        };
        assert!(c.handle(Event::Playback(Ok(State::Buffering))).is_none());
        assert!(c.handle(Event::Playback(Ok(State::Playing))).is_some());
        assert!(c.handle(Event::Playback(Ok(State::Playing))).is_none());
        c.handle(Event::Playback(Err("Fel".into())));
        assert!(c.link.is_none());
        assert_eq!(c.message()["error"], "Fel");
    }
}
