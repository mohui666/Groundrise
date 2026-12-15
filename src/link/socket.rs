use super::vault::Secret;
use crate::core::{
    protocol::{self, ENDPOINT, MODEL},
    transport::{Kind, Packet},
};
use anyhow::{Context, Result, bail, ensure};
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use std::{sync::Arc, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    sync::mpsc,
    time::timeout,
};
use tokio_tungstenite::{
    Connector, MaybeTlsStream, WebSocketStream, client_async_tls_with_config,
    tungstenite::{
        Error as SocketError,
        client::IntoClientRequest,
        http::HeaderValue,
        protocol::{Message, WebSocketConfig},
    },
};
use zeroize::Zeroizing;

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;
const TIMEOUT: Duration = Duration::from_secs(16);
fn url(channel: &str) -> Result<String> {
    match channel {
        "screen" => Ok(format!("{ENDPOINT}?model={MODEL}")),
        "speech" => Ok(format!("{ENDPOINT}?intent=transcription")),
        _ => bail!("未知的实时通道。"),
    }
}
async fn transport() -> Result<TcpStream> {
    let proxy = std::env::var("HTTPS_PROXY")
        .or_else(|_| std::env::var("https_proxy"))
        .unwrap_or_default();
    let bypass = std::env::var("NO_PROXY")
        .or_else(|_| std::env::var("no_proxy"))
        .unwrap_or_default()
        .split(',')
        .any(|host| {
            matches!(
                host.trim(),
                "*" | "api.openai.com" | "openai.com" | ".openai.com"
            )
        });
    if proxy.is_empty() || bypass {
        return Ok(TcpStream::connect(("api.openai.com", 443)).await?);
    }
    let authority = proxy
        .strip_prefix("http://")
        .context("仅支持 HTTP CONNECT 代理。")?
        .trim_end_matches('/');
    ensure!(!authority.contains(['@', '/', '?', '#']), "代理地址无效。");
    let mut stream = TcpStream::connect(authority).await?;
    stream
        .write_all(b"CONNECT api.openai.com:443 HTTP/1.1\r\nHost: api.openai.com:443\r\n\r\n")
        .await?;
    let mut headers = Vec::new();
    while !headers.ends_with(b"\r\n\r\n") {
        ensure!(headers.len() < 16_384, "代理响应过长。");
        headers.push(stream.read_u8().await?);
    }
    ensure!(
        headers.starts_with(b"HTTP/1.1 200 ") || headers.starts_with(b"HTTP/1.0 200 "),
        "代理拒绝了连接。"
    );
    Ok(stream)
}
// Share one native trust store and session cache across both Realtime
// sockets. Load roots off the socket loop, in parallel with TCP setup.
async fn tls_config() -> Result<Arc<rustls::ClientConfig>> {
    static CONFIG: tokio::sync::OnceCell<Arc<rustls::ClientConfig>> =
        tokio::sync::OnceCell::const_new();
    let config = CONFIG
        .get_or_try_init(|| async {
            tokio::task::spawn_blocking(|| -> Result<_> {
                let mut roots = rustls::RootCertStore::empty();
                let (added, _) =
                    roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
                ensure!(added > 0, "没有可用的系统根证书。");
                Ok(Arc::new(
                    rustls::ClientConfig::builder_with_provider(Arc::new(
                        rustls::crypto::aws_lc_rs::default_provider(),
                    ))
                    .with_safe_default_protocol_versions()
                    .context("无法初始化安全连接。")?
                    .with_root_certificates(roots)
                    .with_no_client_auth(),
                ))
            })
            .await
            .context("无法载入系统根证书。")?
        })
        .await?;
    Ok(Arc::clone(config))
}

async fn connect(key: &str, channel: &str) -> Result<Socket> {
    let mut request = url(channel)?
        .into_client_request()
        .context("实时地址无效。")?;
    let token = Zeroizing::new(format!("Bearer {key}"));
    let mut value = HeaderValue::from_str(&token).context("API Key 格式无效。")?;
    value.set_sensitive(true);
    request.headers_mut().insert("authorization", value);
    let (stream, tls) = tokio::try_join!(
        async {
            transport()
                .await
                .context("无法连接 OpenAI，请检查网络或代理。")
        },
        tls_config()
    )?;
    stream.set_nodelay(true)?;
    let config = WebSocketConfig::default()
        .max_message_size(Some(8 * 1024 * 1024))
        .max_frame_size(Some(8 * 1024 * 1024));
    // A single TLS handshake on a fixed host. Never follow an HTTP redirect.
    match client_async_tls_with_config(request, stream, Some(config), Some(Connector::Rustls(tls)))
        .await
    {
        Ok((ws, _)) => Ok(ws),
        Err(SocketError::Http(r)) if r.status() == 401 => bail!("API Key 验证失败。"),
        Err(SocketError::Http(r)) if r.status().is_server_error() => Err(std::io::Error::new(
            std::io::ErrorKind::ConnectionRefused,
            "实时服务暂时不可用。",
        )
        .into()),
        Err(SocketError::Io(e)) => Err(e).context("实时连接未建立，请检查网络。"),
        Err(SocketError::Http(r)) => bail!("实时服务拒绝连接，HTTP {}。", r.status().as_u16()),
        Err(_) => bail!("实时连接未建立，请检查网络。"),
    }
}
fn text(message: Message) -> Result<Option<String>> {
    Ok(match message {
        Message::Text(s) => Some(s.to_string()),
        Message::Binary(bytes) => Some(std::str::from_utf8(&bytes)?.to_owned()),
        Message::Close(_) => bail!("实时连接已关闭。"),
        _ => None,
    })
}
async fn handshake(key: &str, channel: &str, config: Value) -> Result<()> {
    let mut socket = connect(key, channel).await?;
    socket
        .send(Message::Text(config.to_string().into()))
        .await
        .context("发送测试请求失败。")?;
    while let Some(m) = socket.next().await {
        let Some(data) = text(m.context("读取测试响应失败。")?)? else {
            continue;
        };
        let e: Value = serde_json::from_str(&data).context("测试结果无效。")?;
        match e["type"].as_str() {
            Some("session.updated" | "transcription_session.updated") => {
                socket.close(None).await.context("测试连接未正常关闭。")?;
                return Ok(());
            }
            Some("error") => bail!(
                "{}",
                protocol::service_error(&e).unwrap_or("未收到有效的测试响应。")
            ),
            _ => {}
        }
    }
    bail!("实时测试没有收到回执。")
}
pub async fn verify(key: &str) -> Result<()> {
    timeout(TIMEOUT, async {
        tokio::try_join!(
            handshake(
                key,
                "screen",
                protocol::config(protocol::Platform::current(), "", protocol::Pace::Standard)
            ),
            handshake(key, "speech", protocol::speech_config())
        )?;
        Ok(())
    })
    .await
    .context("连接测试超时。")?
}
/// A transient transport failure can be retried without retrying rejected
/// credentials, billing errors, or a TLS configuration error.
pub(super) fn error_kind(error: &anyhow::Error) -> Kind {
    if error.is::<tokio::time::error::Elapsed>()
        || error.is::<std::io::Error>()
        || matches!(
            error.downcast_ref::<SocketError>(),
            Some(SocketError::Io(_))
        )
    {
        Kind::Network
    } else {
        Kind::Error
    }
}

pub async fn run(
    key: Arc<Secret>,
    channel: String,
    name: String,
    mut input: mpsc::Receiver<String>,
    output: mpsc::Sender<Packet>,
) -> Result<()> {
    let mut ws = timeout(TIMEOUT, connect(&key, &name))
        .await
        .context("实时连接超时。")??;
    loop {
        tokio::select! {
            message=ws.next()=>{
                let value=message.context("实时连接已关闭。")?.context("读取实时响应失败。")?;
                if let Some(data)=text(value)?{
                    output.send(Packet::new(Kind::Event,&channel,data)).await.context("应用已关闭。")?;
                }
            }
            body=input.recv()=>{
                let Some(body)=body else{break};
                timeout(Duration::from_secs(10),ws.send(Message::Text(body.into()))).await
                    .context("发送实时数据超时。")?.context("发送实时数据失败。")?;
                output.send(Packet::new(Kind::Delivered,&channel,"")).await.context("应用已关闭。")?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn fixed_channels_only() {
        assert!(super::url("speech").is_ok());
        assert!(super::url("screen").is_ok());
        for name in ["", "https://example.org", "screen&x=1", "speech?redirect=1"] {
            assert!(super::url(name).is_err());
        }
    }
}
