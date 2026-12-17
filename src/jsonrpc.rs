use bytes::Bytes;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::borrow::Cow;

use crate::{
    config::ERROR_MESSAGE,
    types::{CallToolResult, CallToolResultContentItem, TextContent},
};

// Re-export RequestId for convenience
pub use crate::types::RequestId;
pub const LATEST_PROTOCOL_VERSION: &str = "2024-11-05";
pub const JSONRPC_VERSION: &str = "2.0";

pub const PARSE_ERROR: i32 = -32700;
pub const INVALID_REQUEST: i32 = -32600;
pub const METHOD_NOT_FOUND: i32 = -32601;
pub const INVALID_PARAMS: i32 = -32602;
pub const INTERNAL_ERROR: i32 = -32603;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ErrorCode {
    // Standard JSON-RPC error codes
    ParseError = -32700,
    InvalidRequest = -32600,
    MethodNotFound = -32601,
    InvalidParams = -32602,
    InternalError = -32603,
    // SDKs and applications can define their own error codes above -32000.
    OwnErrorCode = -32000,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ProgressToken {
    String(String),
    Number(i64),
}

// JSON-RPC
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "jsonrpc", content = "content")]
pub enum JSONRPCMessage {
    // #[serde(rename = "2.0")]
    Request(JSONRPCRequest),
    // #[serde(rename = "2.0")]
    Notification(JSONRPCNotification),
    // #[serde(rename = "2.0")]
    Response(JSONRPCResponse),
    // #[serde(rename = "2.0")]
    Error(JSONRPCError),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JSONRPCRequest {
    pub jsonrpc: String,
    pub id: Option<RequestId>,
    pub method: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JSONRPCNotification {
    pub jsonrpc: String,
    pub method: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
}

/// JSON-RPC 2.0
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JSONRPCResponse {
    #[serde(default = "default_jsonrpc_version")]
    pub jsonrpc: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<RequestId>,

    pub result: Value,
}

/// jsonrpc default "2.0"
fn default_jsonrpc_version() -> String {
    JSONRPC_VERSION.to_string()
}

impl Default for JSONRPCResponse {
    fn default() -> Self {
        Self {
            jsonrpc: default_jsonrpc_version(),
            id: Some(RequestId::Integer(0)), // default null ID
            result: Value::Null,
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CallToolRequestParam {
    pub name: Cow<'static, str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arguments: Option<Value>,
}

impl JSONRPCResponse {
    pub fn new(id: RequestId, result: Value) -> Self {
        Self {
            jsonrpc: default_jsonrpc_version(),
            id: Some(id.clone()),
            result,
        }
    }
    pub fn new_without_id(result: Value) -> Self {
        Self {
            jsonrpc: default_jsonrpc_version(),
            id: None,
            result,
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JSONRPCError {
    pub jsonrpc: String,
    pub id: RequestId,
    pub error: JSONRPCErrorDetails,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JSONRPCErrorDetails {
    pub code: ErrorCode,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

// Helper function to create JSON-RPC response
pub fn create_json_rpc_response(request_id: RequestId, body: &Option<Bytes>) -> JSONRPCResponse {
    let result = CallToolResult {
        meta: Map::new(),
        content: vec![CallToolResultContentItem::TextContent(TextContent {
            type_: "text".to_string(),
            text: body.as_ref().map_or_else(
                || ERROR_MESSAGE.to_string(),
                |b| String::from_utf8_lossy(b).to_string(),
            ),
            annotations: None,
        })],
        is_error: Some(false),
    };

    JSONRPCResponse::new(request_id, serde_json::to_value(result).unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_json_rpc_response_preserves_integer_id() {
        let body = Some(Bytes::from_static(br#"{"ok":true}"#));
        let res = create_json_rpc_response(RequestId::Integer(42), &body);
        let json: Value = serde_json::to_value(&res).unwrap();

        assert_eq!(json["jsonrpc"], "2.0");
        assert_eq!(json["id"], serde_json::json!(42));
        assert_eq!(json["result"]["isError"], false);
        assert_eq!(json["result"]["content"][0]["type"], "text");
        assert_eq!(json["result"]["content"][0]["text"], r#"{"ok":true}"#);
    }

    #[test]
    fn create_json_rpc_response_preserves_string_id() {
        let body = Some(Bytes::from_static(br#"{"ok":true}"#));
        let res = create_json_rpc_response(RequestId::String("req-xyz".to_string()), &body);
        let json: Value = serde_json::to_value(&res).unwrap();

        assert_eq!(json["jsonrpc"], "2.0");
        assert_eq!(json["id"], serde_json::json!("req-xyz"));
        assert_eq!(json["result"]["isError"], false);
        assert_eq!(json["result"]["content"][0]["text"], r#"{"ok":true}"#);
    }

    #[test]
    fn create_json_rpc_response_preserves_numeric_string_id_type() {
        let body = Some(Bytes::from_static(br#"hello"#));
        let res = create_json_rpc_response(RequestId::String("42".to_string()), &body);
        let json: Value = serde_json::to_value(&res).unwrap();

        assert_eq!(json["id"], Value::String("42".to_string()));
        assert_ne!(json["id"], serde_json::json!(42));
    }

    #[test]
    fn create_json_rpc_response_uses_fallback_when_body_is_none() {
        let res = create_json_rpc_response(RequestId::String("empty-id".to_string()), &None);
        let json: Value = serde_json::to_value(&res).unwrap();

        assert_eq!(json["id"], serde_json::json!("empty-id"));
        assert_eq!(json["result"]["content"][0]["text"], ERROR_MESSAGE);
    }
}
