// SPDX-License-Identifier: GPL-3.0-or-later
//! One disposable status channel per visible view, never part of session discovery.
use super::{Client, Target, bad_reply, bridge::Bridge, worker};
use reconsole_protocol::{
    hello::Version,
    status::{self, HostStatus},
};
use std::{
    io,
    sync::{Arc, Mutex},
};
use tokio::sync::oneshot;

type Update = io::Result<(Version, HostStatus)>;

pub(crate) struct Subscription {
    pending: Arc<Mutex<Option<Update>>>,
    _cancel: oneshot::Sender<()>,
}

impl Subscription {
    pub(crate) fn open(target: &Target, client: &Client) -> io::Result<Self> {
        target.validate()?;
        let mut target = target.clone();
        target.service.make_ascii_lowercase();
        let client = client.clone();
        let pending = Arc::new(Mutex::new(None));
        let inbox = pending.clone();
        let cancel = worker(async move {
            // Events are complete snapshots. If rendering falls behind, keep only
            // the latest one, including an eventual error, rather than growing a backlog.
            let publish = |update| {
                if inbox.lock().unwrap().replace(update).is_none() {
                    client.wake.wake();
                }
            };
            let result: io::Result<()> = async {
                let (mut stream, peer) =
                    Bridge::stream(&client, &target, status::request()).await?;
                loop {
                    let sample = stream.status_event().await?;
                    if !sample
                        .manager
                        .namespace
                        .eq_ignore_ascii_case(&target.service)
                    {
                        return Err(bad_reply());
                    }
                    publish(Ok((peer.protocol, sample)));
                }
            }
            .await;
            if let Err(error) = result {
                publish(Err(error));
            }
        })?;
        Ok(Self {
            pending,
            _cancel: cancel,
        })
    }

    pub(crate) fn take(&self) -> Option<Update> {
        self.pending.lock().unwrap().take()
    }
}
