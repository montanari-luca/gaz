use std::io;
use std::net::{SocketAddr, ToSocketAddrs as _};
use std::sync::LazyLock;
use std::time::Duration;

use reqwest::{Client, redirect::Policy};
use tokio::runtime::{Builder, Runtime};

pub(crate) static HTTP: LazyLock<Option<(Runtime, Client)>> = LazyLock::new(|| {
    let runtime = Builder::new_current_thread().enable_all().build().ok()?;
    let client = Client::builder()
        .redirect_policy(Policy::none())
        .connect_timeout(Duration::from_secs(5));
    #[cfg(test)]
    let client = client.dns_resolver(std::sync::Arc::new(in_tests::NoNames));
    Some((runtime, client.build().ok()?))
});

pub(crate) fn addresses(host: &str, port: u16) -> io::Result<Vec<SocketAddr>> {
    #[cfg(test)]
    in_tests::only_numbers(host)?;
    Ok((host, port).to_socket_addrs()?.collect())
}

#[cfg(test)]
mod in_tests {
    use std::io;
    use std::net::IpAddr;

    use reqwest::dns::{Name, Resolve, Resolving};

    pub(super) struct NoNames;

    impl Resolve for NoNames {
        fn resolve(&self, name: Name) -> Resolving {
            let refused = only_numbers(name.as_str());
            Box::pin(async move {
                refused?;
                Err("only names are looked up".into())
            })
        }
    }

    pub(super) fn only_numbers(host: &str) -> io::Result<()> {
        host.parse::<IpAddr>()
            .map(drop)
            .map_err(|_| io::Error::other(format!("tests stay on this computer, not {host}")))
    }

    #[test]
    fn tests_never_look_up_a_name() {
        let (runtime, client) = super::HTTP.as_ref().unwrap();
        let asked = runtime.block_on(client.get("https://relay.example.com/").send());
        assert!(asked.unwrap_err().is_connect());
        assert!(super::addresses("relay.example.com", 443).is_err());
        assert_eq!(super::addresses("127.0.0.1", 1).unwrap().len(), 1);
    }
}
