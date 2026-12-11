//! The response shape both servers speak. Kept free of I/O so the browser
//! client can build one without a socket.

pub struct Response {
    pub status: u16,
    pub content_type: &'static str,
    pub filename: Option<String>,
    pub body: Vec<u8>,
}

impl Response {
    pub fn ok(content_type: &'static str, body: Vec<u8>) -> Self {
        Self {
            status: 200,
            content_type,
            filename: None,
            body,
        }
    }

    pub fn text(status: u16, body: impl Into<String>) -> Self {
        Self {
            status,
            content_type: "text/plain; charset=utf-8",
            filename: None,
            body: body.into().into_bytes(),
        }
    }

    pub fn json(value: serde_json::Value) -> Self {
        Self::ok("application/json", value.to_string().into_bytes())
    }

    /// A file the browser saves instead of rendering.
    pub fn attachment(
        content_type: &'static str,
        filename: impl Into<String>,
        body: Vec<u8>,
    ) -> Self {
        Self {
            status: 200,
            content_type,
            filename: Some(filename.into().replace('"', "_")),
            body,
        }
    }
}
