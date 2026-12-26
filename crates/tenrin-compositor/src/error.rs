use std::{fmt, io};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug)]
pub enum Error {
    /// Neither Hyprland nor Niri is running here.
    NotRunning,
    /// This compositor can't do that.
    Unsupported(&'static str),
    /// That window or workspace isn't there any more.
    Gone,
    /// The compositor said no, in its own words.
    Refused(String),
    /// The compositor answered with something this version can't read.
    Reply(String),
    Io(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotRunning => write!(f, "neither Hyprland nor Niri is running here"),
            Error::Unsupported(what) => write!(f, "{what}"),
            Error::Gone => write!(f, "that window or workspace isn't there any more"),
            Error::Refused(why) => write!(f, "the compositor said no: {why}"),
            Error::Reply(why) => write!(f, "couldn't read the compositor's answer: {why}"),
            Error::Io(e) => write!(f, "couldn't reach the compositor: {e}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Io(e)
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error::Reply(e.to_string())
    }
}
