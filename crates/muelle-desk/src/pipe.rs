//! One connection to Session Desk's pipe: whole lines of text, each with a
//! time limit, and a way to stop waiting from another thread.
use crate::Error;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{
            ERROR_IO_PENDING, ERROR_PIPE_BUSY, GENERIC_READ, GENERIC_WRITE, HANDLE, WAIT_OBJECT_0,
            WAIT_TIMEOUT,
        },
        Storage::FileSystem::{
            CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_NONE, OPEN_EXISTING, ReadFile,
            SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT, WriteFile,
        },
        System::{
            IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
            Pipes::{GetNamedPipeServerProcessId, WaitNamedPipeW},
            Threading::{
                CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects, WaitForSingleObject,
            },
        },
    },
    core::{HSTRING, Owned},
};

/// Longer than any answer could sensibly be: something else is talking.
const LONGEST: usize = 32 << 20;
/// All of its places may be taken for a moment, right after another client.
const BUSY_MS: u32 = 200;

/// Ends the waiting of whoever holds it, from any thread.
pub(crate) struct Stop(Owned<HANDLE>);

// SAFETY: An event belongs to the process; any thread may set or wait for it.
unsafe impl Send for Stop {}
// SAFETY: As above.
unsafe impl Sync for Stop {}

impl Stop {
    pub fn new() -> Result<Arc<Self>, Error> {
        Ok(Arc::new(Self(event()?)))
    }

    pub fn now(&self) {
        // SAFETY: Our own live event.
        let _ = unsafe { SetEvent(*self.0) };
    }

    /// Waits for that long; whether it was told to stop.
    pub fn within(&self, wait: Duration) -> bool {
        // SAFETY: Our own live event.
        unsafe { WaitForSingleObject(*self.0, wait.as_millis() as u32) == WAIT_OBJECT_0 }
    }
}

fn event() -> Result<Owned<HANDLE>, Error> {
    // SAFETY: A new event, owned here and closed when dropped.
    unsafe { Ok(Owned::new(CreateEventW(None, true, false, None)?)) }
}

pub(crate) struct Line {
    pipe: Owned<HANDLE>,
    stop: Arc<Stop>,
    /// Came after the last whole line.
    rest: Vec<u8>,
}

impl Line {
    pub fn open(name: &str, stop: Arc<Stop>) -> Result<Self, Error> {
        let name = HSTRING::from(name);
        let open = || {
            // SAFETY: The name lives through the call. Whoever answers may
            // know who asks, and not act in their name.
            unsafe {
                CreateFileW(
                    &name,
                    GENERIC_READ.0 | GENERIC_WRITE.0,
                    FILE_SHARE_NONE,
                    None,
                    OPEN_EXISTING,
                    FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                    None,
                )
            }
        };
        let pipe = open().or_else(|error| {
            if error.code() != ERROR_PIPE_BUSY.to_hresult() {
                return Err(error);
            }
            // SAFETY: The name lives through the call.
            let _ = unsafe { WaitNamedPipeW(&name, BUSY_MS) };
            open()
        })?;
        Ok(Self {
            // SAFETY: The handle just opened, owned by nobody else.
            pipe: unsafe { Owned::new(pipe) },
            stop,
            rest: Vec::new(),
        })
    }

    /// The program at the other end.
    pub fn server(&self) -> Option<u32> {
        let mut id = 0;
        // SAFETY: Our own live handle.
        unsafe { GetNamedPipeServerProcessId(*self.pipe, &raw mut id).ok()? };
        Some(id)
    }

    pub fn say(&self, line: &str, within: Duration) -> Result<(), Error> {
        let mut line = format!("{line}\n").into_bytes();
        let until = Instant::now() + within;
        let mut sent = 0;
        while sent < line.len() {
            sent += self.transfer(&mut line[sent..], true, Some(until))?;
        }
        Ok(())
    }

    /// The next line, or an error once the time is over; without a time it
    /// waits until there is one.
    pub fn hear(&mut self, within: Option<Duration>) -> Result<String, Error> {
        let until = within.map(|within| Instant::now() + within);
        let mut searched = 0;
        loop {
            if let Some(end) = self.rest[searched..].iter().position(|byte| *byte == b'\n') {
                let after = self.rest.split_off(searched + end + 1);
                let mut line = std::mem::replace(&mut self.rest, after);
                line.pop();
                return String::from_utf8(line).map_err(|_| Error::Garbled);
            }
            searched = self.rest.len();
            if searched > LONGEST {
                return Err(Error::Garbled);
            }
            let mut piece = vec![0; 64 << 10];
            let count = self.transfer(&mut piece, false, until)?;
            self.rest.extend_from_slice(&piece[..count]);
        }
    }

    fn transfer(
        &self,
        bytes: &mut [u8],
        write: bool,
        until: Option<Instant>,
    ) -> Result<usize, Error> {
        let done = event()?;
        let mut operation = OVERLAPPED {
            hEvent: *done,
            ..Default::default()
        };
        // SAFETY: The bytes, the event and the operation live until Windows
        // is finished with them: completed, or cancelled and waited for.
        unsafe {
            let started = if write {
                WriteFile(*self.pipe, Some(bytes), None, Some(&raw mut operation))
            } else {
                ReadFile(*self.pipe, Some(bytes), None, Some(&raw mut operation))
            };
            if let Err(error) = started
                && error.code() != ERROR_IO_PENDING.to_hresult()
            {
                return Err(error.into());
            }
            let wait = until.map_or(INFINITE, |until| {
                until.saturating_duration_since(Instant::now()).as_millis() as u32
            });
            let woken = WaitForMultipleObjects(&[*done, *self.stop.0], false, wait);
            if woken != WAIT_OBJECT_0 {
                let _ = CancelIoEx(*self.pipe, Some(&raw const operation));
            }
            let mut count = 0;
            let result = GetOverlappedResult(*self.pipe, &raw const operation, &mut count, true);
            if woken == WAIT_TIMEOUT {
                return Err(Error::Slow);
            }
            if woken != WAIT_OBJECT_0 {
                return Err(Error::Stopped);
            }
            result?;
            Ok(count as usize)
        }
    }
}
