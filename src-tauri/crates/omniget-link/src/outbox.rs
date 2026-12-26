use serde::Serialize;
use tokio::sync::mpsc;

use crate::error::{LinkError, Result};
use crate::proto::{BLOB, JSON};
use crate::wire::FrameWriter;

pub enum Packet {
    Json(Vec<u8>),
    JsonWithBlob(Vec<u8>, Vec<u8>),
    Media {
        lane: u8,
        head: Vec<u8>,
        body: Vec<u8>,
    },
}

#[derive(Clone)]
pub struct Outbox {
    control: mpsc::Sender<Packet>,
    media: mpsc::Sender<Packet>,
}

pub struct Mailman {
    control: mpsc::Receiver<Packet>,
    media: mpsc::Receiver<Packet>,
}

pub fn outbox() -> (Outbox, Mailman) {
    let (control, control_rx) = mpsc::channel(256);
    let (media, media_rx) = mpsc::channel(12);
    (
        Outbox { control, media },
        Mailman {
            control: control_rx,
            media: media_rx,
        },
    )
}

impl Outbox {
    pub async fn json<T: Serialize>(&self, value: &T) -> Result<()> {
        self.control
            .send(Packet::Json(serde_json::to_vec(value)?))
            .await
            .map_err(|_| LinkError::Closed)
    }

    pub fn json_now<T: Serialize>(&self, value: &T) -> Result<()> {
        self.control
            .try_send(Packet::Json(serde_json::to_vec(value)?))
            .map_err(|_| LinkError::Closed)
    }

    pub async fn json_with_blob<T: Serialize>(&self, value: &T, blob: Vec<u8>) -> Result<()> {
        self.control
            .send(Packet::JsonWithBlob(serde_json::to_vec(value)?, blob))
            .await
            .map_err(|_| LinkError::Closed)
    }

    pub fn media_now(&self, lane: u8, head: Vec<u8>, body: Vec<u8>) -> Result<bool> {
        match self.media.try_send(Packet::Media { lane, head, body }) {
            Ok(()) => Ok(true),
            Err(mpsc::error::TrySendError::Full(_)) => Ok(false),
            Err(mpsc::error::TrySendError::Closed(_)) => Err(LinkError::Closed),
        }
    }

    pub fn is_closed(&self) -> bool {
        self.control.is_closed()
    }
}

impl Mailman {
    pub async fn deliver(mut self, writer: &mut FrameWriter) -> Result<()> {
        loop {
            let packet = tokio::select! {
                biased;
                packet = self.control.recv() => packet,
                packet = self.media.recv() => packet,
            };
            match packet {
                None => return Ok(()),
                Some(Packet::Json(json)) => writer.frame(JSON, &[&json]).await?,
                Some(Packet::JsonWithBlob(json, blob)) => {
                    writer.frame(JSON, &[&json]).await?;
                    writer.frame(BLOB, &[&blob]).await?;
                }
                Some(Packet::Media { lane, head, body }) => {
                    writer.frame(lane, &[&head, &body]).await?;
                }
            }
        }
    }
}
