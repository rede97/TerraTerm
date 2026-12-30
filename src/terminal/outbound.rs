// SPDX-License-Identifier: GPL-3.0-or-later
//! User input is accepted atomically or rejected immediately. Terminal replies
//! and the latest grid cannot be discarded when an SSH command queue fills.
use super::Transport;
use std::{collections::VecDeque, io};

// Each update already bounds its output reads. Limit the number of those
// batches that can generate replies while the peer is not reading input.
const MAX_BATCHES: usize = 4;

#[derive(Default)]
pub(super) struct Outbound {
    pending: VecDeque<Control>,
}

enum Control {
    Reply { data: Vec<u8>, sent: usize },
    Resize(u16, u16),
}

impl Transport {
    fn input(&self, bytes: &[u8]) -> io::Result<()> {
        match self {
            Self::Hosted(host) => host.stream.input(bytes),
            Self::Ssh(client) => client.input(bytes),
            Self::Shared(client) => client.input(bytes),
        }
    }

    fn control(&self, command: &mut Control) -> io::Result<()> {
        match command {
            Control::Resize(cols, rows) => match self {
                Self::Hosted(host) => host.stream.resize(*cols, *rows),
                Self::Ssh(client) => client.resize(*cols, *rows),
                Self::Shared(client) => client.resize(*cols, *rows),
            },
            Control::Reply { data, sent } => {
                if let Self::Hosted(host) = self {
                    return host
                        .stream
                        .input(data)
                        .inspect_err(|e| host.log.end("reply", Some(e)));
                }
                // Unlike a paste, a batch of VT responses may span more than
                // the entire queue. Each attempt needs only one free slot.
                for part in data[*sent..].chunks(crate::remote::INPUT_CHUNK) {
                    self.input(part)?;
                    *sent += part.len();
                }
                Ok(())
            }
        }
    }

    fn try_control(&self, command: &mut Control) -> io::Result<bool> {
        match self.control(command) {
            Ok(()) => Ok(true),
            // Only the SSH queues guarantee that a refused write sent nothing.
            Err(e) if !matches!(self, Self::Hosted(_)) && e.kind() == io::ErrorKind::WouldBlock => {
                Ok(false)
            }
            Err(e) => Err(e),
        }
    }
}

impl Outbound {
    pub(super) fn input(&self, to: &Transport, bytes: &[u8]) -> io::Result<()> {
        if !self.pending.is_empty() {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        to.input(bytes)
    }

    fn submit(&mut self, to: &Transport, mut command: Control) -> io::Result<()> {
        if !self.pending.is_empty() || !to.try_control(&mut command)? {
            self.pending.push_back(command);
        }
        Ok(())
    }

    pub(super) fn resize(&mut self, to: &Transport, cols: u16, rows: u16) -> io::Result<()> {
        // Keep replies in order, even when a new grid supersedes a blocked one.
        self.pending.retain(|c| !matches!(c, Control::Resize(..)));
        self.submit(to, Control::Resize(cols, rows))
    }

    pub(super) fn reply(&mut self, to: &Transport, data: Vec<u8>) -> io::Result<()> {
        self.submit(to, Control::Reply { data, sent: 0 })
    }

    /// A worker wakes the app when it frees a slot in a full queue, including
    /// while minimized. Keep draining ordinary output until the backlog limit.
    pub(super) fn flush(&mut self, to: &Transport) -> io::Result<bool> {
        while let Some(command) = self.pending.front_mut() {
            if !to.try_control(command)? {
                break;
            }
            self.pending.pop_front();
        }
        Ok(self.pending.len() < MAX_BATCHES)
    }
}
