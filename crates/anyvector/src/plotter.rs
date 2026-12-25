//! File ▸ Send to Cutter: the machines with their connections, and the thread that hands a job to one. A cutter takes its
//! data as fast as it cuts, which can be minutes: they go out in small pieces, and the rest can be held back.

pub mod serial;

use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};
use vector_io::knife::Knife;

/// The type of a file in the save dialog, too.
pub const FILE_TYPE: &str = "Plotter file (*.plt)";

/// How a machine is connected. Every system knows them all: settings can come from another one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Link {
    /// A printer queue, which passes the data on as they are.
    #[default]
    Printer,
    Serial,
    /// A network address, or a USB cutter on a print server.
    Network,
    /// A device file (Linux).
    Device,
    /// A file, for the program of the machine.
    File,
}

impl Link {
    /// The connections of this system.
    pub const ALL: &'static [Link] = if cfg!(windows) { &[Link::Printer, Link::Serial, Link::Network, Link::File] } else { &[Link::Printer, Link::Serial, Link::Network, Link::Device, Link::File] };

    pub fn name(self) -> &'static str {
        match self {
            Link::Printer => "Printer",
            Link::Serial => "Serial port",
            Link::Network => "Network",
            Link::Device => "Device file",
            Link::File => FILE_TYPE,
        }
    }
}

/// The set-up of a cutter, kept in the settings under its name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Machine {
    pub name: String,
    pub link: Link,
    pub printer: String,
    pub port: String,
    pub line: serial::Line,
    pub host: String,
    pub tcp_port: u16,
    pub device: String,
    pub units_per_inch: f64,
    /// Curve resolution in points.
    pub tolerance: f64,
    /// Speed in cm/s and force in grams; None leaves what is set on the machine.
    pub velocity: Option<u32>,
    pub force: Option<u32>,
    pub knife: Knife,
}

impl Default for Machine {
    fn default() -> Self {
        Machine {
            name: String::new(),
            link: Link::default(),
            printer: String::new(),
            port: String::new(),
            line: serial::Line::default(),
            host: String::new(),
            tcp_port: 9100,
            device: String::new(),
            units_per_inch: 1016.0,
            // 0.025 mm, the step of most cutters: the corners of the short lines do not show
            tolerance: 0.025 / 25.4 * 72.0,
            velocity: None,
            force: None,
            knife: Knife { inner_first: true, ..Default::default() },
        }
    }
}

impl Machine {
    /// Whether it is said where the cutter is.
    pub fn is_connected(&self) -> bool {
        match self.link {
            Link::Printer => !self.printer.is_empty(),
            Link::Serial => !self.port.trim().is_empty(),
            Link::Network => !self.host.trim().is_empty(),
            Link::Device => cfg!(not(windows)) && !self.device.trim().is_empty(),
            Link::File => true,
        }
    }
}

/// How the sending ended, when it did not fail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Sent,
    Stopped,
}

/// A job on its way to a cutter.
pub struct Sending {
    /// The name of the machine.
    pub machine: String,
    ctl: Arc<Control>,
    rx: mpsc::Receiver<Result<End, String>>,
}

/// What the window and the thread tell each other.
struct Control {
    stop: AtomicBool,
    sent: AtomicUsize,
    total: usize,
    /// The machine has taken nothing for a while.
    waiting: AtomicBool,
    repaint: egui::Context,
}

/// So long nothing may move until it is said that the program waits for the cutter.
const PAUSE: Duration = Duration::from_secs(3);
/// So long a stopped job still tries to end its last command and to lift the knife.
const PATIENCE: Duration = Duration::from_secs(10);
/// So long a machine in the network has to answer, and to take the last data before the connection is closed.
const ANSWER: Duration = Duration::from_secs(10);
const LAST_DATA: Duration = Duration::from_secs(30);

impl Sending {
    /// Sends `data` to the machine (to `file`, when it is connected to that) in a thread of its own.
    pub fn start(m: &Machine, file: PathBuf, title: String, data: Vec<u8>, repaint: &egui::Context) -> Sending {
        let ctl = Arc::new(Control { stop: AtomicBool::new(false), sent: AtomicUsize::new(0), total: data.len(), waiting: AtomicBool::new(false), repaint: repaint.clone() });
        let (tx, rx) = mpsc::channel();
        let (machine, theirs) = (m.clone(), ctl.clone());
        // without the thread nothing is ever received, which counts as an error
        let _ = std::thread::Builder::new().name("cutter".into()).spawn(move || {
            let _ = tx.send(send(&machine, &file, &title, &data, &theirs));
            let repaint = theirs.repaint.clone();
            drop(theirs);
            repaint.request_repaint();
        });
        Sending { machine: m.name.clone(), ctl, rx }
    }

    /// How it ended, once it has.
    pub fn poll(&self) -> Option<Result<End, String>> {
        match self.rx.try_recv() {
            Ok(end) => Some(end),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("The job could not be sent.".into())),
        }
    }

    /// Whether it has ended, one way or another: the thread has let go of what it shared.
    #[cfg(windows)]
    pub fn is_over(&self) -> bool {
        Arc::strong_count(&self.ctl) == 1
    }

    /// How much has been handed over, 0 to 1.
    pub fn done(&self) -> f32 {
        self.ctl.sent.load(Relaxed) as f32 / self.ctl.total.max(1) as f32
    }

    pub fn is_waiting(&self) -> bool {
        self.ctl.waiting.load(Relaxed)
    }

    /// Hold back the rest of the job.
    pub fn stop(&self) {
        self.ctl.stop.store(true, Relaxed);
    }

    pub fn is_stopping(&self) -> bool {
        self.ctl.stopped()
    }

    /// Before the program ends: waits until a stopped job has lifted the knife, or given up.
    pub fn wait_stopped(&self) {
        if self.is_stopping() {
            // (it is patient twice: until the machine takes the last command, and until it has it)
            let _ = self.rx.recv_timeout(PATIENCE * 2);
        }
    }
}

impl Control {
    fn stopped(&self) -> bool {
        self.stop.load(Relaxed)
    }

    /// Notes that the machine has taken `n` more bytes.
    fn took(&self, n: usize) {
        let part = |n: usize| n * 200 / self.total.max(1);
        let before = self.sent.fetch_add(n, Relaxed);
        if self.waiting.swap(false, Relaxed) || part(before) != part(before + n) {
            self.repaint.request_repaint();
        }
    }

    /// Notes that it has taken nothing `since` then, and waits a moment.
    fn wait(&self, since: Instant) {
        if since.elapsed() > PAUSE && !self.waiting.swap(true, Relaxed) {
            self.repaint.request_repaint();
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Whether the machine is none: a file, an address of this PC, a pseudo-terminal. Tests reach nothing else.
fn is_none(m: &Machine) -> bool {
    match m.link {
        Link::File => true,
        Link::Network => ["127.0.0.1", "localhost"].contains(&m.host.trim()),
        Link::Serial => m.port.starts_with("/dev/pts/"),
        Link::Device => Path::new(&m.device).starts_with(std::env::temp_dir()),
        Link::Printer => false,
    }
}

fn send(m: &Machine, file: &Path, title: &str, data: &[u8], ctl: &Control) -> Result<End, String> {
    if cfg!(test) && !is_none(m) {
        return Err("a test must not send to a machine".into());
    }
    let lost = |e: io::Error| format!("The connection to the cutter was lost:\n{e}");
    match m.link {
        Link::Printer => crate::printing::send_raw(&m.printer, title, data, &mut |n| {
            ctl.took(n);
            !ctl.stopped()
        })
        .map(|sent| if sent { End::Sent } else { End::Stopped }),
        Link::Serial => {
            let name = m.port.trim();
            let mut port = serial::Port::open(name, &m.line).map_err(|e| not_open(name, &e))?;
            let end = feed(&mut port, data, ctl).map_err(lost)?;
            empty(&port, m.line.baud, ctl).map_err(lost)?;
            Ok(end)
        }
        Link::Network => {
            let mut stream = connect(m.host.trim(), m.tcp_port)?;
            let end = feed(&mut stream, data, ctl).map_err(lost)?;
            hang_up(stream, ctl);
            Ok(end)
        }
        #[cfg(windows)]
        Link::Device => Err(not_open(&m.device, &io::ErrorKind::NotFound.into())),
        #[cfg(not(windows))]
        Link::Device => {
            use std::os::unix::fs::OpenOptionsExt;
            let name = m.device.trim();
            // a write must not wait for the machine
            let flags = (rustix::fs::OFlags::NOCTTY | rustix::fs::OFlags::NONBLOCK).bits() as i32;
            let mut device = std::fs::OpenOptions::new().write(true).custom_flags(flags).open(name).map_err(|e| not_open(name, &e))?;
            let end = feed(&mut device, data, ctl).map_err(lost)?;
            taken(&device, ctl).map_err(lost)?;
            Ok(end)
        }
        Link::File => std::fs::write(file, data).map(|()| End::Sent).map_err(|e| format!("The file could not be written:\n{e}")),
    }
}

/// Hands the job over piece by piece. A stopped one lifts the knife.
fn feed(out: &mut dyn Write, data: &[u8], ctl: &Control) -> io::Result<End> {
    let mut at = 0;
    while at < data.len() {
        if ctl.stopped() {
            if at > 0 {
                let inside = data[..at].trim_ascii_end().last() != Some(&b';');
                give(out, if inside { b";PU;SP0;\n" } else { b"PU;SP0;\n" }, ctl)?;
            }
            return Ok(End::Stopped);
        }
        let n = piece(&data[at..]);
        if !give(out, &data[at..at + n], ctl)? {
            return Ok(End::Stopped);
        }
        at += n;
    }
    Ok(End::Sent)
}

/// Writes all of `bytes`, however long the machine takes. False when the job was stopped and the machine took nothing any more.
fn give(out: &mut dyn Write, mut bytes: &[u8], ctl: &Control) -> io::Result<bool> {
    let mut since = Instant::now();
    let mut stopped = None;
    while !bytes.is_empty() {
        match out.write(bytes) {
            Ok(n) if n > 0 => {
                bytes = &bytes[n..];
                ctl.took(n);
                since = Instant::now();
                stopped = None;
                continue;
            }
            Err(e) if !matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted) => return Err(e),
            _ => {}
        }
        if ctl.stopped() && stopped.get_or_insert_with(Instant::now).elapsed() > PATIENCE {
            return Ok(false);
        }
        ctl.wait(since);
    }
    Ok(true)
}

/// How many bytes go out at once: some hundred, up to the end of a command or of a point in a long line. Between two pieces
/// the job can end without a number cut in half, which would send the knife across the material.
fn piece(data: &[u8]) -> usize {
    const MOST: usize = 256;
    if data.len() <= MOST {
        return data.len();
    }
    if let Some(end) = data[..MOST].iter().rposition(|c| *c == b'\n') {
        return end + 1;
    }
    // "PD1,2,3,4" or ",5,6,7,8": every second comma is between two points
    let commas = (1..MOST).filter(|i| data[*i] == b',').collect::<Vec<_>>();
    match commas.len() / 2 {
        0 => MOST,
        points => commas[points * 2 - 1],
    }
}

/// Waits until the port has sent what it was given.
fn empty(port: &serial::Port, baud: u32, ctl: &Control) -> io::Result<()> {
    let (mut left, mut since) = (usize::MAX, Instant::now());
    loop {
        let n = port.waiting()?;
        if n == 0 {
            // an adapter holds a few hundred bytes more, which it forgets when it is closed
            std::thread::sleep(Duration::from_secs_f64((256.0 * 10.0 / baud.max(1) as f64).min(3.0)));
            return Ok(());
        }
        if n != left {
            (left, since) = (n, Instant::now());
        }
        if ctl.stopped() && since.elapsed() > PATIENCE {
            port.discard();
            return Ok(());
        }
        ctl.wait(since);
    }
}

/// Waits until the machine has taken the last piece written to its device file: closing the file ends a transfer that is still
/// under way, and the knife would stay down.
#[cfg(not(windows))]
fn taken(device: &std::fs::File, ctl: &Control) -> io::Result<()> {
    use rustix::event::{poll, PollFd, PollFlags, Timespec};
    let (start, mut stopped) = (Instant::now(), None);
    loop {
        let mut fd = [PollFd::new(device, PollFlags::OUT)];
        match poll(&mut fd, Some(&Timespec { tv_sec: 0, tv_nsec: 0 })) {
            Err(rustix::io::Errno::INTR) => continue,
            Err(e) => return Err(e.into()),
            Ok(_) => {}
        }
        let now = fd[0].revents();
        if now.intersects(PollFlags::ERR | PollFlags::HUP) {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        if now.contains(PollFlags::OUT) || ctl.stopped() && stopped.get_or_insert_with(Instant::now).elapsed() > PATIENCE {
            return Ok(());
        }
        ctl.wait(start);
    }
}

fn connect(host: &str, port: u16) -> Result<TcpStream, String> {
    let mut why = None;
    for a in (host, port).to_socket_addrs().map_err(|e| format!("There is no \"{host}\" in the network:\n{e}"))? {
        match TcpStream::connect_timeout(&a, ANSWER).and_then(|s| set_up(&s).map(|()| s)) {
            Ok(s) => return Ok(s),
            Err(e) => why = Some(e),
        }
    }
    Err(format!("No answer from \"{host}\". Is the cutter switched on and in the same network?\n{}", why.map(|e| e.to_string()).unwrap_or_default()))
}

/// Writing does not wait, and only little is kept on this side: what the system holds can't be held back any more, and the
/// progress would run ahead of the machine.
fn set_up(s: &TcpStream) -> io::Result<()> {
    const KEPT: i32 = 8192;
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawSocket;
        use windows::Win32::Networking::WinSock::{setsockopt, SOCKET, SOL_SOCKET, SO_SNDBUF};
        if unsafe { setsockopt(SOCKET(s.as_raw_socket() as usize), SOL_SOCKET, SO_SNDBUF, Some(&KEPT.to_ne_bytes())) } != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    #[cfg(not(windows))]
    rustix::net::sockopt::set_socket_send_buffer_size(s, KEPT as usize)?;
    s.set_nonblocking(true)
}

/// Closes the connection when the machine has read everything. One that never says so is not waited for long.
fn hang_up(mut s: TcpStream, ctl: &Control) {
    let _ = s.set_nonblocking(false);
    let _ = s.set_read_timeout(Some(Duration::from_millis(200)));
    let _ = s.shutdown(std::net::Shutdown::Write);
    let start = Instant::now();
    while start.elapsed() < if ctl.stopped() { PATIENCE } else { LAST_DATA } {
        match s.read(&mut [0; 256]) {
            Ok(0) => break,
            Err(e) if !matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted) => break,
            _ => {}
        }
    }
}

/// Why a port or device file does not open.
fn not_open(name: &str, e: &io::Error) -> String {
    match e.kind() {
        io::ErrorKind::NotFound => format!("There is no \"{name}\" on this computer. Is the cutter connected and switched on?"),
        #[cfg(not(windows))]
        io::ErrorKind::PermissionDenied => match group_of(name) {
            Some(g) => format!("You are not allowed to use \"{name}\". Add your user to the group \"{g}\", then log out and in again."),
            None => format!("\"{name}\" could not be opened:\n{e}"),
        },
        #[cfg(windows)]
        io::ErrorKind::PermissionDenied => format!("Another program is using \"{name}\"."),
        io::ErrorKind::ResourceBusy => format!("Another program is using \"{name}\"."),
        _ => format!("\"{name}\" could not be opened:\n{e}"),
    }
}

/// The name of the group a file belongs to.
#[cfg(not(windows))]
fn group_of(path: &str) -> Option<String> {
    let id = std::os::unix::fs::MetadataExt::gid(&std::fs::metadata(path).ok()?).to_string();
    // name:password:number:members
    let groups = std::fs::read_to_string("/etc/group").ok()?;
    groups.lines().map(|l| l.split(':').collect::<Vec<_>>()).find(|g| g.get(2) == Some(&id.as_str())).map(|g| g[0].to_string())
}

/// The device files a cutter on a USB cable can have.
#[cfg(not(windows))]
pub fn devices() -> Vec<String> {
    let names = std::fs::read_dir("/dev/usb").into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok());
    let mut out: Vec<String> = names.filter(|n| n.starts_with("lp")).map(|n| format!("/dev/usb/{n}")).collect();
    out.sort_by_key(|p| (p.len(), p.clone()));
    out
}
#[cfg(windows)]
pub fn devices() -> Vec<String> {
    vec![]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    /// A job of many lines: letters of some points each, and one long line.
    fn job(lines: usize) -> Vec<u8> {
        let mut s = String::from("IN;\nPA;\nSP1;\n");
        for i in 0..lines {
            s += &format!("PU{},{};\nPD{},{},{},{};\n", i * 40, i * 7, i * 40 + 1016, i * 7, i * 40 + 1016, i * 7 + 508);
        }
        let long: Vec<String> = (0..lines * 2).map(|i| format!("{},{}", 10000 + i * 3, 20000 + i * 11)).collect();
        s += &format!("PU9999,19999;\nPD{};\nPU;\nSP0;\n", long.join(","));
        s.into_bytes()
    }

    fn end(s: &Sending) -> Result<End, String> {
        let start = Instant::now();
        loop {
            if let Some(end) = s.poll() {
                return end;
            }
            assert!(start.elapsed() < Duration::from_secs(60), "the job does not end");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn network(port: u16) -> Machine {
        Machine { name: "Cutter".into(), link: Link::Network, host: "127.0.0.1".into(), tcp_port: port, ..Default::default() }
    }

    /// `got` is the start of the job up to the end of a command or a point, then the knife goes up.
    fn stopped_cleanly(got: &[u8], data: &[u8]) {
        let text = String::from_utf8_lossy(got);
        let body = text.strip_suffix("PU;SP0;\n").unwrap_or_else(|| panic!("ends with {:?}", &text[text.len().saturating_sub(40)..]));
        let rest = String::from_utf8_lossy(data);
        let (body, inside) = match body.strip_suffix(";") {
            Some(b) if !rest.starts_with(body) => (b, true),
            _ => (body, false),
        };
        assert!(rest.starts_with(body) && body.len() < rest.len(), "not the start of the job");
        if inside {
            assert!(rest[body.len()..].starts_with(','), "a number is cut in half");
            let line = &body[body.rfind("PD").unwrap() + 2..];
            assert_eq!(line.split(',').count() % 2, 0, "a point is cut in half: {line}");
        } else {
            assert!(body.ends_with(";\n"));
        }
    }

    #[test]
    fn pieces_end_with_a_command_or_a_point() {
        for data in [job(3), job(40), job(1000), b"PU1,2;\n".to_vec()] {
            let (mut at, mut sizes) = (0, vec![]);
            while at < data.len() {
                let n = piece(&data[at..]);
                assert!(n > 0 && n <= 256);
                at += n;
                sizes.push(n);
                if at < data.len() {
                    let inside = data[at - 1] != b'\n';
                    let mut got = data[..at].to_vec();
                    got.extend(if inside { &b";PU;SP0;\n"[..] } else { b"PU;SP0;\n" });
                    stopped_cleanly(&got, &data);
                }
            }
            assert!(sizes.len() == 1 || sizes.iter().sum::<usize>() / sizes.len() > 200, "small pieces: {sizes:?}");
        }
    }

    #[test]
    fn a_job_goes_over_the_network_as_it_is() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let data = job(3000);
        let s = Sending::start(&network(l.local_addr().unwrap().port()), PathBuf::new(), "Drawing".into(), data.clone(), &egui::Context::default());
        let mut got = vec![];
        l.accept().unwrap().0.read_to_end(&mut got).unwrap();
        assert!(got == data, "{} of {} bytes", got.len(), data.len());
        assert_eq!(end(&s), Ok(End::Sent));
        assert_eq!(s.done(), 1.0);
    }

    #[test]
    fn a_stopped_job_lifts_the_knife() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let data = job(60000);
        let s = Sending::start(&network(l.local_addr().unwrap().port()), PathBuf::new(), "Drawing".into(), data.clone(), &egui::Context::default());
        let mut machine = l.accept().unwrap().0;
        // the machine takes the start of the job, then nothing: the program waits for it and says so
        let mut got = vec![0; 1000];
        machine.read_exact(&mut got).unwrap();
        let start = Instant::now();
        while !s.is_waiting() {
            assert!(start.elapsed() < Duration::from_secs(30) && s.poll().is_none());
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(s.done() < 1.0, "most of the job is still here");
        s.stop();
        assert!(s.is_stopping());
        // it goes on: what is on its way arrives, then the end
        machine.read_to_end(&mut got).unwrap();
        drop(machine);
        assert_eq!(end(&s), Ok(End::Stopped));
        stopped_cleanly(&got, &data);
        assert!(got.len() < data.len() * 9 / 10, "{} of {} bytes went out", got.len(), data.len());
    }

    /// Stop, then the window is closed at once: the program ends only when the knife is up.
    #[test]
    fn the_program_waits_for_the_knife_of_a_stopped_job() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let data = job(60000);
        let s = Sending::start(&network(l.local_addr().unwrap().port()), PathBuf::new(), "Drawing".into(), data.clone(), &egui::Context::default());
        let mut machine = l.accept().unwrap().0;
        let start = Instant::now();
        while !s.is_waiting() {
            assert!(start.elapsed() < Duration::from_secs(30) && s.poll().is_none());
            std::thread::sleep(Duration::from_millis(10));
        }
        s.stop();
        // the machine is busy for a moment more, then it takes the rest
        let taken = Arc::new(AtomicBool::new(false));
        let all = taken.clone();
        let machine = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            let mut got = vec![];
            machine.read_to_end(&mut got).unwrap();
            // (the connection is closed after this)
            all.store(true, Relaxed);
            got
        });
        s.wait_stopped();
        assert!(start.elapsed() < Duration::from_secs(30) && taken.load(Relaxed), "it did not wait");
        stopped_cleanly(&machine.join().unwrap(), &data);
    }

    #[test]
    fn a_job_stopped_before_it_starts_sends_nothing() {
        let ctl = Control { stop: AtomicBool::new(true), sent: AtomicUsize::new(0), total: 1, waiting: AtomicBool::new(false), repaint: egui::Context::default() };
        let mut out = vec![];
        assert_eq!(feed(&mut out, &job(10), &ctl).unwrap(), End::Stopped);
        assert!(out.is_empty());
    }

    #[test]
    fn a_job_is_written_to_a_file() {
        let dir = std::env::temp_dir().join(format!("anyvector-plotter-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("job.plt");
        let m = Machine { link: Link::File, ..Default::default() };
        let s = Sending::start(&m, file.clone(), "Drawing".into(), job(5), &egui::Context::default());
        assert_eq!(end(&s), Ok(End::Sent));
        assert_eq!(std::fs::read(&file).unwrap(), job(5));
        // a folder that is not there
        let s = Sending::start(&m, dir.join("none").join("job.plt"), "Drawing".into(), job(5), &egui::Context::default());
        let e = end(&s).unwrap_err();
        assert!(e.starts_with("The file could not be written:\n"), "{e}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn errors_say_what_to_do() {
        // nothing listens there
        let taken = TcpListener::bind("127.0.0.1:0").unwrap();
        let client = TcpStream::connect(taken.local_addr().unwrap()).unwrap();
        let s = Sending::start(&network(client.local_addr().unwrap().port()), PathBuf::new(), "Drawing".into(), job(5), &egui::Context::default());
        let e = end(&s).unwrap_err();
        assert!(e.starts_with("No answer from \"127.0.0.1\". Is the cutter switched on and in the same network?\n"), "{e}");
        // the errors of the system for ports
        let of = |kind| not_open("COM3", &io::Error::from(kind));
        assert_eq!(of(io::ErrorKind::NotFound), "There is no \"COM3\" on this computer. Is the cutter connected and switched on?");
        assert_eq!(of(io::ErrorKind::ResourceBusy), "Another program is using \"COM3\".");
        assert!(of(io::ErrorKind::Other).starts_with("\"COM3\" could not be opened:\n"));
        #[cfg(windows)]
        {
            assert_eq!(not_open("COM3", &io::Error::from_raw_os_error(5)), "Another program is using \"COM3\".", "as Windows says it of an open port");
            // a port and a printer that no computer has
            assert_eq!(serial::Port::open("COM4000", &serial::Line::default()).err().unwrap().kind(), io::ErrorKind::NotFound);
            let e = crate::printing::send_raw("No such cutter", "Drawing", b"IN;", &mut |_| true).unwrap_err();
            assert_eq!(e, "The printer \"No such cutter\" is not available.");
        }
    }

    #[test]
    fn machines_are_kept_in_the_settings() {
        let m = Machine { name: "Graphtec".into(), link: Link::Serial, port: "COM3".into(), force: Some(80), knife: Knife { offset: 1.2, ..Default::default() }, ..Default::default() };
        let text = serde_json::to_string(&m).unwrap();
        assert_eq!(serde_json::from_str::<Machine>(&text).unwrap(), m);
        // settings of an older or newer version
        let old: Machine = serde_json::from_str(r#"{"name":"Old","link":"Device","device":"/dev/usb/lp0","later":1}"#).unwrap();
        assert_eq!((old.link, old.tcp_port, old.knife.inner_first, old.line.baud), (Link::Device, 9100, true, 9600));
    }

    #[test]
    fn a_machine_needs_a_connection() {
        let m = Machine::default();
        for (m, ok) in [
            (Machine { ..m.clone() }, false),
            (Machine { printer: "Cutter".into(), ..m.clone() }, true),
            (Machine { link: Link::Serial, printer: "Cutter".into(), ..m.clone() }, false),
            (Machine { link: Link::Serial, port: "COM3".into(), ..m.clone() }, true),
            (Machine { link: Link::Network, host: " ".into(), ..m.clone() }, false),
            (Machine { link: Link::Network, host: "192.168.0.9".into(), ..m.clone() }, true),
            (Machine { link: Link::Device, device: "/dev/usb/lp0".into(), ..m.clone() }, cfg!(not(windows))),
            (Machine { link: Link::File, ..m.clone() }, true),
        ] {
            assert_eq!(m.is_connected(), ok, "{m:?}");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_job_goes_over_a_serial_port() {
        let (mut machine, name) = serial::pseudo_terminal();
        let data = job(500);
        let m = Machine { link: Link::Serial, port: name, line: serial::Line { baud: 115200, handshake: serial::Handshake::Software, ..Default::default() }, ..Default::default() };
        let s = Sending::start(&m, PathBuf::new(), "Drawing".into(), data.clone(), &egui::Context::default());
        let mut got = vec![];
        let mut buf = [0; 4096];
        while got.len() < data.len() {
            let n = machine.read(&mut buf).unwrap();
            got.extend_from_slice(&buf[..n]);
        }
        assert!(got == data, "sent as it is, line ends too");
        assert_eq!(end(&s), Ok(End::Sent));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_job_goes_to_a_device_file() {
        let dir = std::env::temp_dir().join(format!("anyvector-device-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // a pipe takes its data as a machine does
        let device = dir.join("lp0");
        assert!(std::process::Command::new("mkfifo").arg(&device).status().unwrap().success());
        let reader = std::thread::spawn({
            let device = device.clone();
            move || std::fs::read(device).unwrap()
        });
        // it can only be opened for writing without waiting when it is read
        let m = Machine { link: Link::Device, device: device.to_string_lossy().into(), ..Default::default() };
        let data = job(2000);
        let mut end_of = Err(String::new());
        for _ in 0..100 {
            end_of = end(&Sending::start(&m, PathBuf::new(), "Drawing".into(), data.clone(), &egui::Context::default()));
            if end_of.is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(end_of, Ok(End::Sent));
        assert!(reader.join().unwrap() == data);
        // a missing one, and the group that may use one
        let m = Machine { device: dir.join("lp1").to_string_lossy().into(), ..m };
        assert!(end(&Sending::start(&m, PathBuf::new(), "Drawing".into(), data, &egui::Context::default())).unwrap_err().contains("Is the cutter connected"));
        assert_eq!(group_of("/etc/passwd").as_deref(), Some("root"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
