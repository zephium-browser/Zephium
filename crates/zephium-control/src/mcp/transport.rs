use crate::wire::{Error, REQUEST_BYTES};
use futures_util::future::BoxFuture;
use rmcp::{
    model::{
        ClientJsonRpcMessage, ClientNotification, GetExtensions, JsonRpcMessage, RequestId,
        ServerJsonRpcMessage,
    },
    transport::{async_rw::AsyncRwTransport, Transport},
    RoleServer,
};
use std::{
    collections::HashMap,
    future::Future,
    io,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    sync::{OwnedSemaphorePermit, Semaphore},
    time::timeout,
};

struct Writer<W> {
    inner: W,
    deadline: Option<Pin<Box<tokio::time::Sleep>>>,
}
impl<W: AsyncWrite + Unpin> Writer<W> {
    fn bounded<T>(
        &mut self,
        cx: &mut Context<'_>,
        poll: impl FnOnce(Pin<&mut W>, &mut Context<'_>) -> Poll<io::Result<T>>,
    ) -> Poll<io::Result<T>> {
        let result = poll(Pin::new(&mut self.inner), cx);
        if result.is_pending()
            && self
                .deadline
                .get_or_insert_with(|| Box::pin(tokio::time::sleep(WRITE_TIMEOUT)))
                .as_mut()
                .poll(cx)
                .is_ready()
        {
            return Poll::Ready(Err(io::ErrorKind::TimedOut.into()));
        }
        result
    }
}
impl<W: AsyncWrite + Unpin> AsyncWrite for Writer<W> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        self.bounded(cx, |w, cx| w.poll_write(cx, buf))
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let result = self.bounded(cx, |w, cx| w.poll_flush(cx));
        if result.is_ready() {
            self.deadline = None;
        }
        result
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.bounded(cx, |w, cx| w.poll_shutdown(cx))
    }
}

const WRITE_TIMEOUT: Duration = Duration::from_secs(5);

pub(super) struct Stdio<R: AsyncRead, W: AsyncWrite + Unpin> {
    inner: AsyncRwTransport<RoleServer, R, Writer<W>>,
    slots: Arc<Semaphore>,
    admitted: HashMap<RequestId, Arc<OwnedSemaphorePermit>>,
    refusal: Option<BoxFuture<'static, io::Result<()>>>,
}
impl<R, W> Stdio<R, W>
where
    R: AsyncRead + Send + Unpin,
    W: AsyncWrite + Send + Unpin + 'static,
{
    pub(super) fn new(reader: R, writer: W) -> Self {
        Self {
            inner: AsyncRwTransport::new(
                reader,
                Writer {
                    inner: writer,
                    deadline: None,
                },
            )
            .with_max_line_length(REQUEST_BYTES),
            slots: Arc::new(Semaphore::new(8)),
            admitted: HashMap::new(),
            refusal: None,
        }
    }
}
impl<R, W> Transport<RoleServer> for Stdio<R, W>
where
    R: AsyncRead + Send + Unpin,
    W: AsyncWrite + Send + Unpin + 'static,
{
    type Error = io::Error;
    fn send(
        &mut self,
        msg: ServerJsonRpcMessage,
    ) -> impl Future<Output = io::Result<()>> + Send + 'static {
        let id = match &msg {
            JsonRpcMessage::Response(r) => Some(&r.id),
            JsonRpcMessage::Error(r) => r.id.as_ref(),
            _ => None,
        };
        let hold = id.and_then(|id| self.admitted.remove(id));
        let slots = self.slots.clone();
        let send = self.inner.send(msg);
        async move {
            let _permit = hold;
            let result = timeout(WRITE_TIMEOUT, send)
                .await
                .unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()));
            if result.is_err() {
                slots.close();
            }
            result
        }
    }
    async fn receive(&mut self) -> Option<ClientJsonRpcMessage> {
        loop {
            if self.slots.is_closed() {
                return None;
            }
            if let Some(refusal) = &mut self.refusal {
                let sent = refusal.await;
                self.refusal = None;
                if sent.is_err() {
                    return None;
                }
            }
            let mut msg = self.inner.receive().await?;
            match &mut msg {
                JsonRpcMessage::Request(r) => {
                    if self.admitted.contains_key(&r.id) {
                        return None;
                    }
                    let Ok(permit) = self.slots.clone().try_acquire_owned() else {
                        let busy = rmcp::ErrorData::internal_error(Error::Busy.message(), None);
                        let reply = ServerJsonRpcMessage::error(busy, Some(r.id.clone()));
                        self.refusal = Some(Box::pin(self.send(reply)));
                        continue;
                    };
                    let permit = Arc::new(permit);
                    r.request.extensions_mut().insert(permit.clone());
                    self.admitted.insert(r.id.clone(), permit);
                }
                JsonRpcMessage::Notification(n) => {
                    if let ClientNotification::CancelledNotification(c) = &n.notification
                        && let Some(id) = &c.params.request_id
                    {
                        self.admitted.remove(id);
                    }
                }
                _ => {}
            }
            return Some(msg);
        }
    }
    async fn close(&mut self) -> io::Result<()> {
        self.slots.close();
        self.refusal = None;
        self.inner.close().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::FutureExt;
    use rmcp::ErrorData;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    #[tokio::test(start_paused = true)]
    async fn unread_stdout_holds_all_eight_slots_until_writer_timeout() {
        let (mut peer, input) = tokio::io::duplex(4096);
        let (output, _unread) = tokio::io::duplex(1);
        let mut io = Stdio::new(input, output);
        for id in 0..9 {
            peer.write_all(
                format!("{{\"jsonrpc\":\"2.0\",\"id\":{id},\"method\":\"ping\"}}\n").as_bytes(),
            )
            .await
            .unwrap();
        }
        let mut writers = Vec::new();
        for _ in 0..8 {
            let Some(JsonRpcMessage::Request(r)) = io.receive().await else {
                panic!("expected ping");
            };
            writers.push(tokio::spawn(io.send(ServerJsonRpcMessage::error(
                ErrorData::invalid_request("invalid", None),
                Some(r.id),
            ))));
        }
        assert!(io.receive().now_or_never().is_none());
        assert_eq!(io.slots.available_permits(), 0);
        tokio::task::yield_now().await;
        tokio::time::advance(WRITE_TIMEOUT).await;
        for writer in writers {
            assert!(writer.await.unwrap().is_err());
        }
        assert!(io.receive().await.is_none());
    }

    #[tokio::test]
    async fn an_oversized_line_is_refused_and_never_delivered() {
        let (mut peer, input) = tokio::io::duplex(4096);
        let (output, answers) = tokio::io::duplex(4096);
        let mut io = Stdio::new(input, output);
        let writing = tokio::spawn(async move {
            peer.write_all(br#"{"jsonrpc":"2.0","id":1,"method":"ping","params":{"x":""#)
                .await
                .unwrap();
            peer.write_all(&vec![b'x'; REQUEST_BYTES]).await.unwrap();
            peer.write_all(b"\"}}\n{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}\n")
                .await
                .unwrap();
            peer
        });
        let Some(JsonRpcMessage::Request(next)) = io.receive().await else {
            panic!("expected the request after the oversized one");
        };
        assert_eq!(next.id, RequestId::Number(2));
        let mut refusal = String::new();
        BufReader::new(answers)
            .read_line(&mut refusal)
            .await
            .unwrap();
        assert!(refusal.contains(r#""id":1"#) && refusal.contains("-32600"));
        writing.await.unwrap();
    }
}
