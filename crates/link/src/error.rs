use std::fmt;
use std::io::ErrorKind as K;

#[derive(Debug)]
pub enum LinkError {
    Io(std::io::Error),
    Tls(String),
    Protocol(String),
    Path(String),
    Denied(String),
    /// The peer presented a certificate that is not the one we paired with.
    IdentityChanged,
    Cancelled,
    /// The link dropped or the peer cannot be reached: worth retrying, partial data is kept.
    Lost(String),
    Other(String),
}
pub type Result<T> = std::result::Result<T, LinkError>;

impl fmt::Display for LinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            // a dropped link surfaces as an io error with no text ("I/O error: ."): say what happened instead
            LinkError::Io(e)
                if matches!(
                    e.kind(),
                    K::UnexpectedEof | K::ConnectionReset | K::ConnectionAborted | K::BrokenPipe | K::TimedOut | K::NotConnected
                ) =>
            {
                f.write_str("Connection lost. Check the other device is still reachable, then try again to resume.")
            }
            LinkError::Io(e) => write!(f, "I/O error: {e}"),
            LinkError::Tls(m) => write!(f, "TLS error: {m}"),
            LinkError::Protocol(m) => write!(f, "protocol error: {m}"),
            LinkError::Path(m) => write!(f, "unsafe path: {m}"),
            LinkError::Denied(m) => write!(f, "denied: {m}"),
            LinkError::IdentityChanged => f.write_str("device identity changed"),
            LinkError::Cancelled => f.write_str("cancelled"),
            LinkError::Lost(m) | LinkError::Other(m) => f.write_str(m),
        }
    }
}
impl LinkError {
    /// Wi-Fi blips and unreachable peers are retried; refusals, cancels and bad data are not.
    pub fn transient(&self) -> bool {
        match self {
            LinkError::Io(e) => matches!(
                e.kind(),
                K::UnexpectedEof
                    | K::ConnectionReset
                    | K::ConnectionAborted
                    | K::BrokenPipe
                    | K::TimedOut
                    | K::NotConnected
                    | K::ConnectionRefused
            ),
            LinkError::Lost(_) => true,
            _ => false,
        }
    }
}
impl std::error::Error for LinkError {}
impl From<std::io::Error> for LinkError {
    fn from(e: std::io::Error) -> Self {
        // rustls verifier errors surface as io::Error wrapping the message
        if e.to_string().contains("device identity changed") {
            return LinkError::IdentityChanged;
        }
        LinkError::Io(e)
    }
}
impl From<rustls::Error> for LinkError {
    fn from(e: rustls::Error) -> Self {
        LinkError::Tls(e.to_string())
    }
}
impl From<String> for LinkError {
    fn from(m: String) -> Self {
        LinkError::Other(m)
    }
}
