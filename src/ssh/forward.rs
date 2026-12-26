// SPDX-License-Identifier: GPL-3.0-or-later
use super::{
    Direction, Forward,
    client::{Handler, Result},
};
use crate::i18n::tr;
use russh::{Channel, client};
use std::sync::{Arc, Mutex};
use tokio::{
    io::copy_bidirectional,
    net::{TcpListener, TcpStream},
    sync::watch,
    task::{JoinHandle, JoinSet},
};

type Handle = Arc<client::Handle<Handler>>;

// Only accept a server-initiated channel for an exact listener we requested.
// Closing a rule cancels existing copies as well as its listener.
#[derive(Clone, Default)]
pub(super) struct Routes(Arc<Mutex<Vec<(Forward, watch::Sender<()>)>>>);
impl Routes {
    pub(super) async fn accept(
        &self,
        channel: Channel<client::Msg>,
        address: &str,
        port: u32,
        reply: client::ChannelOpenHandle,
    ) {
        let route = self
            .0
            .lock()
            .unwrap()
            .iter()
            .find(|(r, _)| r.listen_host == address && u32::from(r.listen_port) == port)
            .map(|(r, stop)| (r.target_host.clone(), r.target_port, stop.subscribe()));
        let Some((host, port, mut stop)) = route else {
            return;
        };
        tokio::spawn(async move {
            tokio::select! {
                _ = stop.changed() => {},
                _ = async {
                    if let Ok(mut stream) = TcpStream::connect((host.as_str(),port)).await {
                        reply.accept().await;
                        let _ = copy_bidirectional(&mut stream, &mut channel.into_stream()).await;
                    }
                } => {}
            }
        });
    }
}

pub(super) struct Forwards {
    routes: Routes,
    active: Vec<(Forward, Option<JoinHandle<()>>)>,
}

impl Forwards {
    pub fn new(routes: Routes) -> Self {
        Self {
            routes,
            active: Vec::new(),
        }
    }
    pub fn list(&self) -> Vec<Forward> {
        self.active.iter().map(|(f, _)| f.clone()).collect()
    }

    pub async fn add(&mut self, handle: &Handle, rule: Forward) -> Result<()> {
        rule.validate()?;
        if self.active.iter().any(|(r, _)| r.conflicts(&rule)) {
            return Err(tr("This listening port is already assigned.").into());
        }
        let task = match rule.kind {
            Direction::Local => {
                let listener =
                    TcpListener::bind((rule.listen_host.as_str(), rule.listen_port)).await?;
                let target = rule.target_host.clone();
                let port = rule.target_port;
                let handle = handle.clone();
                Some(tokio::spawn(async move {
                    let mut clients = JoinSet::new();
                    loop {
                        tokio::select! {
                            _ = clients.join_next(), if !clients.is_empty() => {},
                            accepted = listener.accept() => {
                                let Ok((mut stream,peer)) = accepted else {break};
                                let handle=handle.clone();
                                let host=target.clone();
                                clients.spawn(async move {
                                    if let Ok(channel)=handle.channel_open_direct_tcpip(host,u32::from(port),peer.ip().to_string(),u32::from(peer.port())).await {
                                        let _ = copy_bidirectional(&mut stream,&mut channel.into_stream()).await;
                                    }
                                });
                            }
                        }
                    }
                }))
            }
            Direction::Remote => {
                handle
                    .tcpip_forward(rule.listen_host.clone(), rule.listen_port.into())
                    .await?;
                self.routes
                    .0
                    .lock()
                    .unwrap()
                    .push((rule.clone(), watch::channel(()).0));
                None
            }
        };
        self.active.push((rule, task));
        Ok(())
    }

    pub async fn remove(&mut self, handle: &Handle, rule: &Forward) -> Result<()> {
        let i = self
            .active
            .iter()
            .position(|(r, _)| r == rule)
            .ok_or_else(|| tr("Forward is no longer active."))?;
        if rule.kind == Direction::Remote {
            handle
                .cancel_tcpip_forward(rule.listen_host.clone(), rule.listen_port.into())
                .await?;
            self.routes.0.lock().unwrap().retain(|(r, _)| r != rule);
        }
        if let (_, Some(task)) = self.active.remove(i) {
            task.abort();
            let _ = task.await;
        }
        Ok(())
    }
}

impl Drop for Forwards {
    fn drop(&mut self) {
        self.routes.0.lock().unwrap().clear();
        for (_, task) in &self.active {
            if let Some(task) = task {
                task.abort();
            }
        }
    }
}
