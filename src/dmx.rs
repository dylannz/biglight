//! DMX output over an Enttec DMX USB Pro compatible interface.
//!
//! The wire protocol is the Enttec Pro "Output Only Send DMX Packet" (label 6):
//! start byte, label, little-endian length, the DMX start code, 512 channel
//! bytes and an end byte. Enttec DMX USB Pro, DMXking ultraDMX (Micro, Pro,
//! Max) and most "Pro compatible" boxes speak it. The cheap Enttec *Open* DMX
//! (a bare FTDI chip with no processor) does not, and is not supported yet.
//!
//! Nobody should have to pick a port: [`DmxOutput::send`] looks for a likely
//! interface every few seconds while none is connected, and drops the port on
//! the first write error so that unplugging and replugging just works.

use std::io::Write;
use std::time::{Duration, Instant};

use serde::Serialize;
use serialport::{SerialPort, SerialPortType};

pub const UNIVERSE_SIZE: usize = 512;

const START_OF_MESSAGE: u8 = 0x7E;
const END_OF_MESSAGE: u8 = 0xE7;
const LABEL_SEND_DMX: u8 = 6;
const RESCAN_EVERY: Duration = Duration::from_secs(3);

/// What the phone shows about the interface.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct OutputStatus {
    pub connected: bool,
    pub name: Option<String>,
    pub port: Option<String>,
    /// The last thing that went wrong, in plain words.
    pub problem: Option<String>,
}

pub struct DmxOutput {
    port: Option<(Box<dyn SerialPort>, String, String)>,
    last_scan: Option<Instant>,
    frame: Vec<u8>,
    pub status: OutputStatus,
    /// A specific port to use instead of auto-detecting, from settings.
    pub preferred_port: Option<String>,
}

impl Default for DmxOutput {
    fn default() -> Self {
        Self::new()
    }
}

impl DmxOutput {
    pub fn new() -> Self {
        Self {
            port: None,
            last_scan: None,
            frame: Vec::with_capacity(UNIVERSE_SIZE + 6),
            status: OutputStatus::default(),
            preferred_port: None,
        }
    }

    /// Send one universe, connecting first if an interface has appeared.
    pub fn send(&mut self, channels: &[u8; UNIVERSE_SIZE]) {
        if self.port.is_none() {
            let due = self.last_scan.is_none_or(|t| t.elapsed() >= RESCAN_EVERY);
            if !due {
                return;
            }
            self.last_scan = Some(Instant::now());
            self.try_connect();
        }
        let Some((port, _, _)) = self.port.as_mut() else {
            return;
        };
        encode_frame(channels, &mut self.frame);
        if let Err(e) = port.write_all(&self.frame) {
            tracing::warn!("DMX write failed, will look for the interface again: {e}");
            self.port = None;
            self.status = OutputStatus {
                problem: Some(format!("Lost the DMX interface ({e})")),
                ..OutputStatus::default()
            };
        }
    }

    fn try_connect(&mut self) {
        let candidates = match &self.preferred_port {
            Some(p) => vec![PortInfo {
                port: p.clone(),
                name: p.clone(),
            }],
            None => likely_ports(),
        };
        if candidates.is_empty() {
            self.status = OutputStatus {
                problem: Some("No DMX interface plugged in".into()),
                ..OutputStatus::default()
            };
            return;
        }
        for c in candidates {
            match serialport::new(&c.port, 57_600)
                .timeout(Duration::from_millis(200))
                .open()
            {
                Ok(port) => {
                    tracing::info!(port = %c.port, name = %c.name, "DMX interface connected");
                    self.status = OutputStatus {
                        connected: true,
                        name: Some(c.name.clone()),
                        port: Some(c.port.clone()),
                        problem: None,
                    };
                    self.port = Some((port, c.port, c.name));
                    return;
                }
                Err(e) => {
                    let hint = if e.to_string().contains("ermission") {
                        " - is the user in the dialout group?"
                    } else {
                        ""
                    };
                    self.status = OutputStatus {
                        problem: Some(format!("Could not open {}: {e}{hint}", c.port)),
                        ..OutputStatus::default()
                    };
                }
            }
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct PortInfo {
    pub port: String,
    pub name: String,
}

/// Every serial port, for the settings screen.
pub fn all_ports() -> Vec<PortInfo> {
    serialport::available_ports()
        .unwrap_or_default()
        .iter()
        .map(describe)
        .collect()
}

/// Ports that look like DMX interfaces: FTDI chips (Enttec and DMXking use
/// them) or anything that calls itself DMX. On a Mac each device shows up as
/// both /dev/tty.* and /dev/cu.*; only the cu.* one is wanted.
fn likely_ports() -> Vec<PortInfo> {
    serialport::available_ports()
        .unwrap_or_default()
        .iter()
        .filter(|p| !p.port_name.starts_with("/dev/tty."))
        .filter(|p| match &p.port_type {
            SerialPortType::UsbPort(usb) => {
                let text = format!(
                    "{} {}",
                    usb.product.as_deref().unwrap_or(""),
                    usb.manufacturer.as_deref().unwrap_or("")
                )
                .to_lowercase();
                usb.vid == 0x0403
                    || usb.vid == 0x1fc9 && text.contains("dmxking")
                    || text.contains("ftdi")
                    || text.contains("dmx")
                    || text.contains("enttec")
            }
            _ => false,
        })
        .map(describe)
        .collect()
}

fn describe(info: &serialport::SerialPortInfo) -> PortInfo {
    let name = match &info.port_type {
        SerialPortType::UsbPort(usb) => usb
            .product
            .clone()
            .or_else(|| usb.manufacturer.clone())
            .unwrap_or_else(|| info.port_name.clone()),
        _ => info.port_name.clone(),
    };
    PortInfo {
        port: info.port_name.clone(),
        name,
    }
}

/// Build an Enttec Pro "send DMX" packet for the universe into `out`.
pub fn encode_frame(channels: &[u8; UNIVERSE_SIZE], out: &mut Vec<u8>) {
    let length = (UNIVERSE_SIZE + 1) as u16; // start code plus channels
    out.clear();
    out.push(START_OF_MESSAGE);
    out.push(LABEL_SEND_DMX);
    out.push((length & 0xFF) as u8);
    out.push((length >> 8) as u8);
    out.push(0); // DMX start code
    out.extend_from_slice(channels);
    out.push(END_OF_MESSAGE);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_is_framed_for_the_enttec_pro() {
        let mut channels = [0u8; UNIVERSE_SIZE];
        channels[0] = 255;
        channels[511] = 7;
        let mut frame = Vec::new();
        encode_frame(&channels, &mut frame);
        assert_eq!(frame.len(), 518);
        assert_eq!(&frame[..5], &[0x7E, 6, 0x01, 0x02, 0x00]);
        assert_eq!(frame[5], 255);
        assert_eq!(frame[516], 7);
        assert_eq!(frame[517], 0xE7);
    }

    #[test]
    fn a_missing_preferred_port_is_reported_not_fatal() {
        let mut out = DmxOutput::new();
        out.preferred_port = Some("/dev/definitely-not-here".into());
        out.send(&[0; UNIVERSE_SIZE]);
        assert!(!out.status.connected);
        assert!(out.status.problem.is_some());
    }
}
