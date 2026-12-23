//! The HTTP client of the account's requests, made anew once the network
//! changes or the computer wakes. The connections of before are dead then,
//! which HTTP/2's pings find out only ten to twenty seconds later: the
//! channel opened first after a sleep, or on another Wi-Fi, waited that long.
//! Requests on their way keep the client they went with, and nothing is made
//! until something is asked. See docs/discord/README.md.

use std::sync::{PoisonError, RwLock};

use anyhow::Result;
use reqwest::Client;

type Make = Box<dyn Fn() -> Result<Client> + Send + Sync>;

pub(crate) struct FreshHttp {
    make: Make,
    /// The network's change it was made at ([`crate::network::count`]), and
    /// the client.
    made: RwLock<(u64, Client)>,
}

impl FreshHttp {
    /// `make` makes the client, now and after each change of network.
    pub(crate) fn new(make: impl Fn() -> Result<Client> + Send + Sync + 'static) -> Result<Self> {
        let count = crate::network::count();
        let client = make()?;
        Ok(Self {
            make: Box::new(make),
            made: RwLock::new((count, client)),
        })
    }

    /// The client to ask with now.
    pub(crate) fn now(&self) -> Client {
        self.at(crate::network::count())
    }

    fn at(&self, count: u64) -> Client {
        {
            let made = self.made.read().unwrap_or_else(PoisonError::into_inner);
            if made.0 == count {
                return made.1.clone();
            }
        }
        let mut made = self.made.write().unwrap_or_else(PoisonError::into_inner);
        // Another request may have made it meanwhile.
        if made.0 != count {
            made.0 = count;
            match (self.make)() {
                Ok(client) => made.1 = client,
                Err(error) => {
                    tracing::warn!(%error, "could not make a new HTTP client; the last one goes on");
                }
            }
        }
        made.1.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    /// Requests share one client, and its connections, until the network
    /// changes; many changes with nothing asked between make one.
    #[test]
    fn a_new_client_is_made_once_after_the_network_changes() {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let made = Arc::new(AtomicUsize::new(0));
        let count = made.clone();
        let http = FreshHttp::new(move || {
            count.fetch_add(1, Ordering::Relaxed);
            Ok(Client::builder().build()?)
        })
        .unwrap();
        http.now();
        http.now();
        assert_eq!(
            made.load(Ordering::Relaxed),
            1,
            "one client for every request"
        );
        crate::network::nudge();
        crate::network::nudge();
        assert_eq!(
            made.load(Ordering::Relaxed),
            1,
            "none until something is asked"
        );
        http.now();
        http.now();
        assert_eq!(made.load(Ordering::Relaxed), 2);
    }

    /// One that can't be made leaves the last, and isn't tried at each
    /// request.
    #[test]
    fn a_client_that_cant_be_made_leaves_the_last() {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let tries = Arc::new(AtomicUsize::new(0));
        let count = tries.clone();
        let http = FreshHttp::new(move || {
            if count.fetch_add(1, Ordering::Relaxed) > 0 {
                anyhow::bail!("no certificates");
            }
            Ok(Client::builder().build()?)
        })
        .unwrap();
        http.at(u64::MAX);
        http.at(u64::MAX);
        assert_eq!(tries.load(Ordering::Relaxed), 2);
    }
}
