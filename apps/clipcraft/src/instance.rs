//! One ClipCraft per history folder. The first instance holds a lock file and
//! listens on a loopback port; a second launch asks it to show its window and
//! exits.

use std::fs::{File, TryLockError};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::Path;
use std::thread;

use crate::{AppEvent, EventSender};

const SHOW: &[u8] = b"show";

pub struct Primary {
    _lock: File,
    listener: TcpListener,
}

/// `Ok(None)` means another instance owns `dir` and was asked to show itself.
pub fn claim(dir: &Path) -> std::io::Result<Option<Primary>> {
    let lock = File::options().create(true).truncate(false).write(true).open(dir.join("instance.lock"))?;
    let port_file = dir.join("instance.port");
    match lock.try_lock() {
        Ok(()) => {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
            std::fs::write(&port_file, listener.local_addr()?.port().to_string())?;
            Ok(Some(Primary { _lock: lock, listener }))
        }
        Err(TryLockError::WouldBlock) => {
            let port: u16 = std::fs::read_to_string(&port_file)?.trim().parse().map_err(std::io::Error::other)?;
            TcpStream::connect((Ipv4Addr::LOCALHOST, port))?.write_all(SHOW)?;
            Ok(None)
        }
        Err(TryLockError::Error(e)) => Err(e),
    }
}

impl Primary {
    /// Shows the window whenever another launch knocks. Keeps the lock for
    /// the life of the process.
    pub fn serve(self, events: EventSender) -> PrimaryGuard {
        let listener = self.listener.try_clone();
        if let Ok(listener) = listener {
            thread::Builder::new()
                .name("clipcraft-instance".into())
                .spawn(move || {
                    for stream in listener.incoming().flatten() {
                        let mut message = [0u8; 8];
                        let read = (&stream).take(8).read(&mut message).unwrap_or(0);
                        if &message[..read] == SHOW {
                            events.send(AppEvent::ShowWindow);
                        }
                    }
                })
                .ok();
        }
        PrimaryGuard { _primary: self }
    }
}

/// Holds the instance lock until dropped.
pub struct PrimaryGuard {
    _primary: Primary,
}
