use nix::{errno::Errno, libc};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::path::Path;
use std::{fs, io};

// EVIOCGRAB takes an integer by value, despite its _IOW encoding.
nix::ioctl_write_int!(eviocgrab, b'E', 0x90);

// gilrs exposes the event path but not its fd. Opening that path again would
// create a different evdev client and lock gilrs out of its own input stream.
// Run on the gilrs thread while the connected gamepad is borrowed.
pub fn reader(path: &Path) -> io::Result<OwnedFd> {
    let mut reader = None;
    for entry in fs::read_dir("/proc/self/fd")? {
        let entry = entry?;
        if fs::read_link(entry.path()).as_deref().ok() != Some(path) {
            continue;
        }
        let Ok(fd) = entry.file_name().to_string_lossy().parse::<RawFd>() else {
            continue;
        };
        // gilrs also opens a write-only handle for force feedback.
        // SAFETY: F_GETFL takes no argument and doesn't change the descriptor.
        let flags = Errno::result(unsafe { libc::fcntl(fd, libc::F_GETFL) })?;
        if flags & (libc::O_ACCMODE | libc::O_NONBLOCK) != (libc::O_RDWR | libc::O_NONBLOCK) {
            continue;
        }
        if reader.replace(fd).is_some() {
            return Err(io::Error::other("ambiguous gamepad input descriptor"));
        }
    }
    let fd = reader.ok_or_else(|| io::Error::other("gamepad input descriptor not found"))?;
    // SAFETY: F_DUPFD_CLOEXEC returns a fresh descriptor on success. The
    // duplicate keeps this exact client alive even if the pad disconnects.
    let copy = Errno::result(unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 0) })?;
    Ok(unsafe { OwnedFd::from_raw_fd(copy) })
}

pub struct Grab(OwnedFd);

impl Grab {
    pub fn acquire(reader: OwnedFd) -> io::Result<Self> {
        // SAFETY: the evdev fd stays open for the duration of the grab.
        unsafe { eviocgrab(reader.as_raw_fd(), 1) }?;
        Ok(Self(reader))
    }
}

impl Drop for Grab {
    fn drop(&mut self) {
        // Closing just the duplicate would leave the original gilrs fd grabbed.
        loop {
            // SAFETY: we still own the handle used to acquire the grab.
            match unsafe { eviocgrab(self.0.as_raw_fd(), 0) } {
                Ok(_) | Err(Errno::ENODEV) => return,
                Err(Errno::EINTR) => continue,
                Err(err) => {
                    eprintln!("Failed to release gamepad grab: {err}");
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::OpenOptionsExt;

    #[test]
    fn finds_the_input_stream_and_refuses_ambiguous_handles() {
        // Exercise descriptor selection without grabbing a real input device.
        let path = Path::new("/dev/zero");
        let _write_only = fs::OpenOptions::new().write(true).open(path).unwrap();
        let _reader = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(path)
            .unwrap();
        let copy = reader(path).unwrap();
        assert!(reader(path).is_err());
        assert!(Grab::acquire(copy).is_err());
        assert!(reader(path).is_ok());
    }
}
