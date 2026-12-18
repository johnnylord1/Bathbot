use std::{fs, time::Duration};

use eyre::{Report, Result, WrapErr};
use futures::{SinkExt, StreamExt};
use rosu_v2::prelude::Score;
use tokio::{net::TcpStream, sync::oneshot};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, tungstenite::Message};

use crate::{core::BotConfig, tracking::OsuTracking};

type WebSocket = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// <https://github.com/MaxOhn/scores-ws>
pub struct ScoresWebSocket;

impl ScoresWebSocket {
    const RESUME_ID_PATH: &str = "./resume_score_id.txt";

    pub async fn connect() -> Result<ScoresWebSocketDisconnect> {
        let score_id = match fs::read_to_string(Self::RESUME_ID_PATH) {
            Ok(content) => match content.trim().parse::<u64>() {
                Ok(score_id) => Some(score_id),
                Err(_) => {
                    error!(content, "Expected integer in `{}`", Self::RESUME_ID_PATH);

                    None
                }
            },
            Err(err) => {
                error!(?err, "Failed to read `{}`", Self::RESUME_ID_PATH);

                None
            }
        };

        // Keep retrying in the background if the feed is not up yet
        let stream = match Self::open(score_id).await {
            Ok(stream) => Some(stream),
            Err(err) => {
                warn!(?err, "Failed to connect scores websocket; retrying in the background");

                None
            }
        };

        let (output, keep) = ScoresWebSocketDisconnect::new();

        tokio::spawn(Self::run(stream, keep, score_id));

        Ok(output)
    }

    /// `SCORES_WS_URL` points to the score feed, e.g. the game server's
    /// internal websocket; defaults to a local `scores-ws` instance.
    fn url() -> String {
        match std::env::var("SCORES_WS_URL") {
            Ok(url) if !url.trim().is_empty() => url.trim().to_owned(),
            _ => format!("ws://127.0.0.1:{}", BotConfig::get().scores_ws_port),
        }
    }

    async fn open(score_id: Option<u64>) -> Result<WebSocket> {
        let timeout = Duration::from_secs(5);
        let connect_fut = tokio_tungstenite::connect_async(Self::url());

        let mut stream = match tokio::time::timeout(timeout, connect_fut).await {
            Ok(Ok((stream, _))) => stream,
            Ok(Err(err)) => return Err(Report::new(err).wrap_err("Failed to connect")),
            Err(_) => bail!("Timed out while connecting"),
        };

        let init = if let Some(score_id) = score_id {
            Message::text(score_id.to_string())
        } else {
            Message::text("connect")
        };

        stream
            .send(init)
            .await
            .wrap_err("Failed to send initial message")?;

        Ok(stream)
    }

    async fn run(
        mut stream: Option<WebSocket>,
        disconnect: ScoresWebSocketDisconnect,
        mut last_id: Option<u64>,
    ) {
        let ScoresWebSocketDisconnect { mut tx, mut rx } = disconnect;

        let Some((disconnect_tx, mut disconnect_rx)) = tx.take().zip(rx.take()) else {
            return;
        };

        let mut boot_delay = true;

        loop {
            if let Some(mut ws) = stream.take() {
                tokio::select! {
                    _ = Self::read(&mut ws, &mut last_id, boot_delay) => {
                        warn!("Scores websocket stream ended; reconnecting...")
                    }
                    _ = &mut disconnect_rx => {
                        Self::disconnect(ws).await;
                        let _: Result<_, _> = disconnect_tx.send(());

                        return;
                    },
                }

                boot_delay = false;
            }

            let mut backoff = 1;

            stream = loop {
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(backoff)) => {}
                    _ = &mut disconnect_rx => {
                        if let Some(score_id) = last_id {
                            Self::store_resume_id(score_id);
                        }

                        let _: Result<_, _> = disconnect_tx.send(());

                        return;
                    }
                }

                match Self::open(last_id).await {
                    Ok(stream) => {
                        info!("Reconnected scores websocket");

                        break Some(stream);
                    }
                    Err(err) => {
                        warn!(?err, "Failed to reconnect scores websocket");
                        backoff = (backoff * 2).min(60);
                    }
                }
            };
        }
    }

    async fn read(stream: &mut WebSocket, last_id: &mut Option<u64>, boot_delay: bool) {
        const STORE_AT_INDEX: usize = 1050;

        let mut index = 0;

        // Give the bot some time to boot-up before processing scores
        if boot_delay {
            let delay = Duration::from_secs(30);
            tokio::time::sleep(delay).await;
        }

        while let Some(res) = stream.next().await {
            let bytes = match res {
                Ok(Message::Binary(bytes)) => bytes,
                // Keep-alive frames; tungstenite answers pings on its own
                Ok(Message::Ping(_) | Message::Pong(_)) => continue,
                Ok(msg) => {
                    warn!(?msg, "Expected binary message");

                    continue;
                }
                Err(err) => {
                    error!(?err, "Websocket error");

                    break;
                }
            };

            let score: Score = match serde_json::from_slice(&bytes) {
                Ok(score) => score,
                Err(err) => {
                    warn!(?err, ?bytes, "Failed to deserialize websocket message");

                    continue;
                }
            };

            index += 1;
            *last_id = Some(score.id);

            // Let's make things more robust by storing a resume id
            // continuously so that unexpected crashes which prevent the
            // disconnect routine don't ruin the next boot-up.
            if index == STORE_AT_INDEX {
                index = 0;
                Self::store_resume_id(score.id);
            }

            OsuTracking::process_score(score);
        }
    }

    async fn disconnect(mut stream: WebSocket) {
        info!("Initiating scores websocket disconnect...");

        if let Err(err) = stream.send(Message::text("disconnect")).await {
            return warn!(?err, "Failed to send disconnect message");
        }

        let timeout = Duration::from_secs(10);

        let data = match tokio::time::timeout(timeout, stream.next()).await {
            Ok(Some(Ok(msg))) => msg.into_data(),
            Ok(Some(Err(err))) => return warn!(?err, "Error in disconnect response"),
            Ok(None) => return warn!("Did not receive disconnect response"),
            Err(_) => return warn!("Timed out while awaiting disconnect response"),
        };

        let opt = std::str::from_utf8(&data)
            .ok()
            .and_then(|content| content.parse::<u64>().ok());

        let Some(score_id) = opt else {
            return warn!(?data, "Expected score id as disconnect response");
        };

        Self::store_resume_id(score_id);
    }

    fn store_resume_id(score_id: u64) {
        if let Err(err) = fs::write(Self::RESUME_ID_PATH, score_id.to_string().as_bytes()) {
            error!(?err, "Failed to store score id");
        }
    }
}

pub struct ScoresWebSocketDisconnect {
    /// Sender to notify when a disconnect should be initiated
    pub tx: Option<oneshot::Sender<()>>,
    /// Receiver for when the disconnect as been finished
    pub rx: Option<oneshot::Receiver<()>>,
}

impl ScoresWebSocketDisconnect {
    fn new() -> (Self, Self) {
        let (start_tx, start_rx) = oneshot::channel();
        let (end_tx, end_rx) = oneshot::channel();

        (
            Self {
                tx: Some(start_tx),
                rx: Some(end_rx),
            },
            Self {
                tx: Some(end_tx),
                rx: Some(start_rx),
            },
        )
    }
}
