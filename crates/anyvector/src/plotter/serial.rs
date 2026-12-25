//! Serial ports (RS-232, and the USB adapters that act as one), for sending only: 8 data bits and 1 stop bit, the setting of
//! nearly every cutter.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Parity {
    #[default]
    None,
    Even,
    Odd,
}

/// How the machine holds back data that it has no room for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Handshake {
    None,
    /// The RTS and CTS lines.
    #[default]
    Hardware,
    /// XON and XOFF characters.
    Software,
}

impl Parity {
    pub const ALL: [Parity; 3] = [Parity::None, Parity::Even, Parity::Odd];
    pub fn name(self) -> &'static str {
        match self {
            Parity::None => "No parity",
            Parity::Even => "Even parity",
            Parity::Odd => "Odd parity",
        }
    }
}

impl Handshake {
    pub const ALL: [Handshake; 3] = [Handshake::None, Handshake::Hardware, Handshake::Software];
    pub fn name(self) -> &'static str {
        match self {
            Handshake::None => "None",
            Handshake::Hardware => "Hardware (RTS/CTS)",
            Handshake::Software => "Software (XON/XOFF)",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Line {
    pub baud: u32,
    pub parity: Parity,
    pub handshake: Handshake,
}

impl Default for Line {
    fn default() -> Self {
        Line { baud: 9600, parity: Parity::None, handshake: Handshake::default() }
    }
}

pub const BAUD_RATES: [u32; 9] = [1200, 2400, 4800, 9600, 19200, 38400, 57600, 115200, 230400];

pub use system::{ports, Port};

/// The error of a system call as one of a file.
#[cfg(windows)]
fn failed(e: windows::core::Error) -> std::io::Error {
    // an HRESULT holds the system's error number in its lower half
    std::io::Error::from_raw_os_error(e.code().0 & 0xffff)
}

#[cfg(windows)]
mod system {
    use super::{failed, Handshake, Line, Parity};
    use std::fs::{File, OpenOptions};
    use std::io::{self, Write};
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows::core::{w, PWSTR};
    use windows::Win32::Devices::Communication::*;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::Registry::{RegCloseKey, RegEnumValueW, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ};

    /// The ports of this computer: "COM3".
    pub fn ports() -> Vec<String> {
        let mut key = HKEY::default();
        if unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, w!(r"HARDWARE\DEVICEMAP\SERIALCOMM"), None, KEY_READ, &mut key) }.is_err() {
            return vec![];
        }
        let mut out = vec![];
        for i in 0.. {
            // the name of the device, and the port it is as the value
            let (mut name, mut port) = ([0u16; 512], [0u8; 512]);
            let (mut n, mut size) = (name.len() as u32, port.len() as u32);
            if unsafe { RegEnumValueW(key, i, Some(PWSTR(name.as_mut_ptr())), &mut n, None, None, Some(port.as_mut_ptr()), Some(&mut size)) }.is_err() {
                break;
            }
            let text: Vec<u16> = port[..size as usize].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
            out.push(String::from_utf16_lossy(&text));
        }
        let _ = unsafe { RegCloseKey(key) };
        // COM9 before COM10
        out.sort_by_key(|p| (p.len(), p.clone()));
        out
    }

    /// The line settings as Windows takes them.
    pub fn dcb(line: &Line) -> DCB {
        // the bits of the DCB
        const BINARY: u32 = 1;
        const CHECK_PARITY: u32 = 1 << 1;
        const WAIT_FOR_CTS: u32 = 1 << 2;
        const DTR_ON: u32 = 1 << 4;
        const WAIT_AFTER_XOFF: u32 = 1 << 8;
        const RTS_ON: u32 = 1 << 12;
        let parity = match line.parity {
            Parity::None => NOPARITY,
            Parity::Even => EVENPARITY,
            Parity::Odd => ODDPARITY,
        };
        let mut bits = BINARY | DTR_ON | RTS_ON;
        if line.parity != Parity::None {
            bits |= CHECK_PARITY;
        }
        bits |= match line.handshake {
            Handshake::None => 0,
            Handshake::Hardware => WAIT_FOR_CTS,
            Handshake::Software => WAIT_AFTER_XOFF,
        };
        DCB { DCBlength: size_of::<DCB>() as u32, BaudRate: line.baud, _bitfield: bits, XonLim: 512, XoffLim: 512, ByteSize: 8, Parity: parity, StopBits: ONESTOPBIT, XonChar: 0x11, XoffChar: 0x13, ..Default::default() }
    }

    pub struct Port(File);

    impl Port {
        pub fn open(name: &str, line: &Line) -> io::Result<Port> {
            // the ports from COM10 on only open by this form of their name
            let path = if name.starts_with(r"\\") { name.to_string() } else { format!(r"\\.\{name}") };
            let port = Port(OpenOptions::new().read(true).write(true).share_mode(0).open(path)?);
            // a write gives up after half a second, with what it has written by then
            let times = COMMTIMEOUTS { ReadIntervalTimeout: u32::MAX, WriteTotalTimeoutConstant: 500, ..Default::default() };
            unsafe {
                SetCommState(port.handle(), &dcb(line)).map_err(failed)?;
                SetCommTimeouts(port.handle(), &times).map_err(failed)?;
            }
            Ok(port)
        }

        fn handle(&self) -> HANDLE {
            HANDLE(self.0.as_raw_handle())
        }

        /// How many bytes have not gone out yet.
        pub fn waiting(&self) -> io::Result<usize> {
            let (mut errors, mut state) = (CLEAR_COMM_ERROR_FLAGS::default(), COMSTAT::default());
            unsafe { ClearCommError(self.handle(), Some(&mut errors), Some(&mut state)) }.map_err(failed)?;
            Ok(state.cbOutQue as usize)
        }

        /// Forget them.
        pub fn discard(&self) {
            let _ = unsafe { PurgeComm(self.handle(), PURGE_TXABORT | PURGE_TXCLEAR) };
        }
    }

    impl Write for Port {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.write(bytes)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
}

#[cfg(target_os = "linux")]
mod system {
    use super::{Handshake, Line, Parity};
    use rustix::fs::OFlags;
    use rustix::termios::{tcflush, tcgetattr, tcsetattr, ControlModes, InputModes, OptionalActions, QueueSelector};
    use std::fs::{File, OpenOptions};
    use std::io::{self, Write};
    use std::os::unix::fs::OpenOptionsExt;

    /// The ports of this computer: "/dev/ttyUSB0".
    pub fn ports() -> Vec<String> {
        // the kernel names more built-in ports than there are: the type of the others is 0
        let there = |name: &str| !name.starts_with("ttyS") || std::fs::read_to_string(format!("/sys/class/tty/{name}/type")).is_ok_and(|t| t.trim() != "0");
        let names = std::fs::read_dir("/dev").into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok());
        let mut out: Vec<String> = names.filter(|n| ["ttyUSB", "ttyACM", "ttyAMA", "ttyS", "rfcomm"].iter().any(|p| n.starts_with(p)) && there(n)).map(|n| format!("/dev/{n}")).collect();
        // the USB adapters come first
        out.sort_by_key(|p| (!p.starts_with("/dev/ttyUSB") && !p.starts_with("/dev/ttyACM"), p.len(), p.clone()));
        out
    }

    pub struct Port(File);

    impl Port {
        pub fn open(name: &str, line: &Line) -> io::Result<Port> {
            // it neither waits for a carrier here nor for the machine when it is written to
            let port = OpenOptions::new().read(true).write(true).custom_flags((OFlags::NOCTTY | OFlags::NONBLOCK).bits() as i32).open(name)?;
            let mut t = tcgetattr(&port)?;
            t.make_raw();
            t.set_speed(line.baud)?;
            t.control_modes.remove(ControlModes::CSTOPB | ControlModes::PARENB | ControlModes::PARODD | ControlModes::CRTSCTS);
            t.control_modes.insert(ControlModes::CS8 | ControlModes::CREAD | ControlModes::CLOCAL);
            t.control_modes.insert(match line.parity {
                Parity::None => ControlModes::empty(),
                Parity::Even => ControlModes::PARENB,
                Parity::Odd => ControlModes::PARENB | ControlModes::PARODD,
            });
            t.input_modes.remove(InputModes::IXON | InputModes::IXOFF | InputModes::IXANY);
            match line.handshake {
                Handshake::None => {}
                Handshake::Hardware => t.control_modes.insert(ControlModes::CRTSCTS),
                Handshake::Software => t.input_modes.insert(InputModes::IXON),
            }
            tcsetattr(&port, OptionalActions::Now, &t)?;
            Ok(Port(port))
        }

        /// How many bytes have not gone out yet.
        pub fn waiting(&self) -> io::Result<usize> {
            const TIOCOUTQ: rustix::ioctl::Opcode = 0x5411;
            let n: i32 = unsafe { rustix::ioctl::ioctl(&self.0, rustix::ioctl::Getter::<TIOCOUTQ, i32>::new()) }?;
            Ok(n.max(0) as usize)
        }

        /// Forget them.
        pub fn discard(&self) {
            let _ = tcflush(&self.0, QueueSelector::OFlush);
        }
    }

    impl Write for Port {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.write(bytes)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn line_settings_for_windows() {
        use windows::Win32::Devices::Communication::*;
        // binary, DTR on, RTS on
        let on = 0x1011;
        let of = |parity, handshake| system::dcb(&Line { baud: 38400, parity, handshake });
        let d = of(Parity::None, Handshake::None);
        assert_eq!((d.DCBlength, d.BaudRate, d.ByteSize, d.Parity, d.StopBits, d._bitfield), (28, 38400, 8, NOPARITY, ONESTOPBIT, on));
        // with the bits for the parity check, for waiting on CTS and for stopping at XOFF
        let d = of(Parity::Even, Handshake::Hardware);
        assert_eq!((d.Parity, d._bitfield), (EVENPARITY, on | 0x02 | 0x04));
        let d = of(Parity::Odd, Handshake::Software);
        assert_eq!((d.Parity, d._bitfield, d.XonChar, d.XoffChar), (ODDPARITY, on | 0x02 | 0x100, 0x11, 0x13));
    }

    /// A pseudo-terminal stands in for the port: it takes and shows the same settings.
    #[cfg(target_os = "linux")]
    #[test]
    fn line_settings_for_linux() {
        use rustix::termios::{tcgetattr, ControlModes, InputModes};
        let (machine, name) = pseudo_terminal();
        let set = |baud, parity, handshake| {
            let port = Port::open(&name, &Line { baud, parity, handshake }).unwrap();
            let t = tcgetattr(&machine).unwrap();
            drop(port);
            t
        };
        let c = ControlModes::PARENB | ControlModes::PARODD | ControlModes::CRTSCTS | ControlModes::CSTOPB;
        let t = set(9600, Parity::None, Handshake::None);
        assert_eq!((t.output_speed(), t.control_modes & c, t.input_modes.contains(InputModes::IXON)), (9600, ControlModes::empty(), false));
        let t = set(38400, Parity::None, Handshake::Hardware);
        assert_eq!((t.output_speed(), t.control_modes & c, t.input_modes.contains(InputModes::IXON)), (38400, ControlModes::CRTSCTS, false));
        let t = set(115200, Parity::None, Handshake::Software);
        assert_eq!((t.output_speed(), t.control_modes & c, t.input_modes.contains(InputModes::IXON)), (115200, ControlModes::empty(), true));
    }
}

/// The machine's side of a pseudo-terminal, and the name of the port that leads to it.
#[cfg(all(test, target_os = "linux"))]
pub fn pseudo_terminal() -> (std::fs::File, String) {
    use rustix::pty::{grantpt, openpt, ptsname, unlockpt, OpenptFlags};
    let machine = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
    grantpt(&machine).unwrap();
    unlockpt(&machine).unwrap();
    let name = ptsname(&machine, vec![]).unwrap().into_string().unwrap();
    (machine.into(), name)
}
