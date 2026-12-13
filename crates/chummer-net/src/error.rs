/// Errors from the networking layer.
#[derive(Debug, thiserror::Error)]
pub enum NetError {
    #[error("could not connect to {0}")]
    Connect(String),
    #[error("connection lost: {0}")]
    Connection(String),
    #[error("the server refused: {0}")]
    Denied(crate::wire::DenyReason),
    #[error("the server reported an error: {0}")]
    Remote(String),
    #[error("protocol error: {0}")]
    Protocol(String),
}

impl NetError {
    pub(crate) fn connection(e: impl std::fmt::Display) -> Self {
        NetError::Connection(e.to_string())
    }

    /// The server refused for a reason trying again does not change.
    pub fn denial(&self) -> Option<&crate::wire::DenyReason> {
        match self {
            NetError::Denied(d) => Some(d),
            _ => None,
        }
    }
}
