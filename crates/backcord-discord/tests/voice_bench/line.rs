//! Someone's internet line: a UDP proxy between them and the voice server
//! that loses, delays and reorders datagrams both ways, or is cut. Its dice
//! are seeded; which datagram gets which throw still depends on when each
//! comes, so tests count on what the line did, not on which it did it to.

use std::{
    net::SocketAddr,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use rand::{Rng, SeedableRng, rngs::StdRng};
use tokio::{net::UdpSocket, task::JoinSet, time::sleep};

use crate::lock;

/// How much later than the rest a reordered datagram goes: two of a voice's.
const HELD_BACK: Duration = Duration::from_millis(40);

/// What a line does to datagrams, each way: nothing by default.
#[derive(Clone, Copy, Default)]
pub struct Rough {
    /// The share lost, and the share held back behind later ones, 0 to 1.
    pub loss: f64,
    pub reordered: f64,
    /// How late each comes, and up to how much later still.
    pub delay: Duration,
    pub jitter: Duration,
}

#[derive(Clone)]
pub struct Line(Arc<Wire>);

struct Wire {
    rough: Rough,
    dice: Mutex<StdRng>,
    cut: AtomicBool,
    lost: AtomicU64,
    held_back: AtomicU64,
}

impl Line {
    pub fn new(seed: u64, rough: Rough) -> Self {
        Self(Arc::new(Wire {
            rough,
            dice: Mutex::new(StdRng::seed_from_u64(seed)),
            cut: AtomicBool::new(false),
            lost: AtomicU64::new(0),
            held_back: AtomicU64::new(0),
        }))
    }

    /// A line that loses nothing.
    pub fn good() -> Self {
        Self::new(0, Rough::default())
    }

    /// Cuts the line, or mends it: nothing passes meanwhile.
    pub fn cut(&self, cut: bool) {
        self.0.cut.store(cut, Ordering::Relaxed);
    }

    /// The datagrams lost by chance so far, and those held back.
    pub fn harm(&self) -> (u64, u64) {
        (
            self.0.lost.load(Ordering::Relaxed),
            self.0.held_back.load(Ordering::Relaxed),
        )
    }

    /// Carries one connection's datagrams to and from `server`, on `tasks`,
    /// and says the port its client sends to.
    pub async fn carry(&self, server: SocketAddr, tasks: &mut JoinSet<()>) -> u16 {
        let near = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
        let far = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
        far.connect(server).await.unwrap();
        let port = near.local_addr().unwrap().port();
        let client: Arc<OnceLock<SocketAddr>> = Arc::default();
        tasks.spawn({
            let (line, near, far, client) =
                (self.clone(), near.clone(), far.clone(), client.clone());
            async move {
                let mut buffer = vec![0u8; 2048];
                loop {
                    match near.recv_from(&mut buffer).await {
                        Ok((length, from)) => {
                            let _ = client.set(from);
                            line.pass(buffer[..length].to_vec(), far.clone(), None);
                        }
                        // Windows' word of an earlier send nobody took.
                        Err(_) => sleep(Duration::from_millis(1)).await,
                    }
                }
            }
        });
        let line = self.clone();
        tasks.spawn(async move {
            let mut buffer = vec![0u8; 2048];
            loop {
                match far.recv(&mut buffer).await {
                    Ok(length) => {
                        if let Some(&to) = client.get() {
                            line.pass(buffer[..length].to_vec(), near.clone(), Some(to));
                        }
                    }
                    Err(_) => sleep(Duration::from_millis(1)).await,
                }
            }
        });
        port
    }

    /// Sends `datagram` on through `socket`, as the line will have it.
    fn pass(&self, datagram: Vec<u8>, socket: Arc<UdpSocket>, to: Option<SocketAddr>) {
        let Some(wait) = self.fate() else { return };
        tokio::spawn(async move {
            if !wait.is_zero() {
                sleep(wait).await;
            }
            // One the socket can't take is one more lost.
            let _ = match to {
                Some(to) => socket.send_to(&datagram, to).await,
                None => socket.send(&datagram).await,
            };
        });
    }

    /// How long the next datagram takes, or none when it's lost.
    fn fate(&self) -> Option<Duration> {
        let wire = &self.0;
        if wire.cut.load(Ordering::Relaxed) {
            return None;
        }
        let mut dice = lock(&wire.dice);
        if dice.random_bool(wire.rough.loss) {
            wire.lost.fetch_add(1, Ordering::Relaxed);
            return None;
        }
        let mut wait = wire.rough.delay + wire.rough.jitter.mul_f64(dice.random::<f64>());
        if dice.random_bool(wire.rough.reordered) {
            wire.held_back.fetch_add(1, Ordering::Relaxed);
            wait += HELD_BACK;
        }
        Some(wait)
    }
}
