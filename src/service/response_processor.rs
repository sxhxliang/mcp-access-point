use bytes::Bytes;
use tokio::sync::broadcast;

use crate::{
    jsonrpc::{create_json_rpc_response, RequestId},
    proxy::ProxyContext,
    service::encoding::ContentEncoding,
    sse_event::SseEvent,
};

/// JSON-RPC response processor
pub struct ResponseProcessor<'a> {
    event_sender: &'a broadcast::Sender<SseEvent>,
}

impl<'a> ResponseProcessor<'a> {
    /// Creates a new ResponseProcessor
    pub fn new(event_sender: &'a broadcast::Sender<SseEvent>) -> Self {
        Self { event_sender }
    }

    /// Handles JSON-RPC response processing
    ///
    /// # Arguments
    /// * `ctx` - Proxy context containing encoding information
    /// * `request_id` - JSON-RPC request ID
    /// * `body` - Response body to process
    /// * `end_of_stream` - Whether this is the final chunk
    /// * `session_id` - Optional SSE session ID
    pub fn process_json_rpc_response(
        &self,
        ctx: &ProxyContext,
        request_id: &RequestId,
        body: &mut Option<Bytes>,
        end_of_stream: bool,
        session_id: Option<String>,
    ) {
        // Decode the body if it is encoded
        if let Some(encoding) = ContentEncoding::decode(ctx, body) {
            *body = Some(encoding);
        }

        let res = create_json_rpc_response(request_id.clone(), body);
        match serde_json::to_string(&res) {
            Ok(json_res) => {
                self.send_response(json_res, body, end_of_stream, session_id);
            }
            Err(e) => log::error!("Failed to serialize JSON response: {e}"),
        }
    }

    /// Sends response via SSE or HTTP depending on session_id
    fn send_response(
        &self,
        json_res: String,
        body: &mut Option<Bytes>,
        end_of_stream: bool,
        session_id: Option<String>,
    ) {
        match session_id {
            Some(session_id) => {
                self.send_sse_response(session_id, json_res);
            }
            None => {
                self.send_http_response(json_res, body, end_of_stream);
            }
        }
    }

    /// Sends response via SSE
    fn send_sse_response(&self, session_id: String, json_res: String) {
        log::debug!("[SSE] Sending response, session_id: {session_id:?}");
        let event = SseEvent::new_event(session_id.as_str(), "message", &json_res);
        if let Err(e) = self.event_sender.send(event) {
            log::error!("[SSE] Failed to send event, session_id: {session_id:?}, error: {e}");
        }
    }

    /// Sends response via HTTP
    fn send_http_response(&self, json_res: String, body: &mut Option<Bytes>, end_of_stream: bool) {
        log::debug!("[StreamableHTTP] Sending response");
        if end_of_stream {
            *body = Some(Bytes::copy_from_slice(json_res.as_bytes()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn process_http_response_wraps_upstream_body_for_string_id() {
        let (tx, _rx) = broadcast::channel(4);
        let processor = ResponseProcessor::new(&tx);
        let ctx = ProxyContext::default();
        let mut body = Some(Bytes::from_static(br#"{"ok":true}"#));
        let request_id = RequestId::String("req-xyz".to_string());

        processor.process_json_rpc_response(&ctx, &request_id, &mut body, true, None);

        let wrapped: Value = serde_json::from_slice(body.as_ref().unwrap()).unwrap();
        assert_eq!(wrapped["jsonrpc"], "2.0");
        assert_eq!(wrapped["id"], serde_json::json!("req-xyz"));
        assert_eq!(wrapped["result"]["isError"], false);
        assert_eq!(wrapped["result"]["content"][0]["text"], r#"{"ok":true}"#);
    }

    #[test]
    fn process_http_response_distinguishes_numeric_string_and_integer_id() {
        let (tx, _rx) = broadcast::channel(4);
        let processor = ResponseProcessor::new(&tx);
        let ctx = ProxyContext::default();

        let mut str_body = Some(Bytes::from_static(b"ok"));
        processor.process_json_rpc_response(
            &ctx,
            &RequestId::String("42".to_string()),
            &mut str_body,
            true,
            None,
        );
        let str_json: Value = serde_json::from_slice(str_body.as_ref().unwrap()).unwrap();
        assert_eq!(str_json["id"], Value::String("42".to_string()));

        let mut int_body = Some(Bytes::from_static(b"ok"));
        processor.process_json_rpc_response(
            &ctx,
            &RequestId::Integer(42),
            &mut int_body,
            true,
            None,
        );
        let int_json: Value = serde_json::from_slice(int_body.as_ref().unwrap()).unwrap();
        assert_eq!(int_json["id"], serde_json::json!(42));
    }

    #[test]
    fn process_sse_response_emits_event_for_string_id() {
        let (tx, mut rx) = broadcast::channel(4);
        let processor = ResponseProcessor::new(&tx);
        let ctx = ProxyContext::default();
        let mut body = Some(Bytes::from_static(br#"{"pets":[]}"#));
        let request_id = RequestId::String("550e8400-e29b-41d4-a716-446655440000".to_string());

        processor.process_json_rpc_response(
            &ctx,
            &request_id,
            &mut body,
            true,
            Some("sess-1".to_string()),
        );

        let event = rx.try_recv().expect("expected SSE event");
        assert_eq!(event.session_id, "sess-1");
        let rendered = event.to_string();
        let data_line = rendered
            .lines()
            .find_map(|line| line.strip_prefix("data: "))
            .expect("missing data line");
        let payload: Value = serde_json::from_str(data_line).unwrap();
        assert_eq!(payload["jsonrpc"], "2.0");
        assert_eq!(
            payload["id"],
            serde_json::json!("550e8400-e29b-41d4-a716-446655440000")
        );
        assert_eq!(payload["result"]["content"][0]["text"], r#"{"pets":[]}"#);
    }
}
