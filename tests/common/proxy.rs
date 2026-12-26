use std::{net::SocketAddr, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::Mutex,
    task::{JoinHandle, JoinSet},
};

/// Local forwarding proxy: records only target hosts, never request credentials.
pub struct ProxyServer {
    pub port: u16,
    pub hosts: Arc<Mutex<Vec<String>>>,
    task: JoinHandle<()>,
}

impl ProxyServer {
    pub async fn start(target: SocketAddr, kind: &'static str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let hosts = Arc::new(Mutex::new(Vec::new()));
        let seen = hosts.clone();
        let task = tokio::spawn(async move {
            let mut connections = JoinSet::new();
            loop {
                tokio::select! {
                    accepted = listener.accept() => {
                        let (mut inbound, _) = accepted.unwrap();
                        let seen = seen.clone();
                        connections.spawn(async move {
                            let result = tokio::time::timeout(Duration::from_secs(15), async {
                                let mut prefix = Vec::new();
                                let host = if kind == "http" {
                                    while !prefix.ends_with(b"\r\n\r\n") {
                                        if prefix.len() == 32768 {
                                            return Err(std::io::Error::other("oversize proxy headers"));
                                        }
                                        prefix.push(inbound.read_u8().await?);
                                    }
                                    let line = std::str::from_utf8(&prefix).unwrap().lines().next().unwrap();
                                    let url = url::Url::parse(line.split_whitespace().nth(1).unwrap()).unwrap();
                                    url.host_str().unwrap().to_owned()
                                } else {
                                    let mut greeting = [0; 2];
                                    inbound.read_exact(&mut greeting).await?;
                                    assert_eq!(greeting[0], 5);
                                    let mut methods = vec![0; greeting[1] as usize];
                                    inbound.read_exact(&mut methods).await?;
                                    assert!(methods.contains(&0));
                                    inbound.write_all(&[5, 0]).await?;
                                    let mut connect = [0; 4];
                                    inbound.read_exact(&mut connect).await?;
                                    // SOCKS5h must send the unresolved domain to the proxy.
                                    assert_eq!(connect, [5, 1, 0, 3]);
                                    let mut domain = vec![0; inbound.read_u8().await? as usize];
                                    inbound.read_exact(&mut domain).await?;
                                    let _port = inbound.read_u16().await?;
                                    String::from_utf8(domain).unwrap()
                                };
                                seen.lock().await.push(host);
                                let mut upstream = TcpStream::connect(target).await?;
                                if kind == "http" {
                                    upstream.write_all(&prefix).await?;
                                } else {
                                    inbound.write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 0]).await?;
                                }
                                tokio::io::copy_bidirectional(&mut inbound, &mut upstream).await?;
                                Ok::<_, std::io::Error>(())
                            }).await;
                            // Clients may close idle keep-alive connections after reading the response.
                            if let Ok(Err(error)) = result {
                                assert!(matches!(error.kind(), std::io::ErrorKind::UnexpectedEof | std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::BrokenPipe), "{error}");
                            }
                        });
                    }
                    completed = connections.join_next(), if !connections.is_empty() => {
                        completed.unwrap().unwrap();
                    }
                }
            }
        });
        Self { port, hosts, task }
    }
}

impl Drop for ProxyServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}
