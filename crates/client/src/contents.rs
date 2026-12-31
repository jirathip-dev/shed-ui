use std::fs::File;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::time::Duration;

use futures_util::stream;
use reqwest::header::CONTENT_LENGTH;
use reqwest::{Body, Url};
use shed_ui_core::Reply;

use crate::{Error, Shared, answer};

const PIECE: u64 = 256 << 10;

/// What a file to send holds: its bytes, or the place on this device where they are.
#[derive(Debug, Clone)]
pub enum Contents {
    Bytes(Vec<u8>),
    At(PathBuf),
}

impl From<Vec<u8>> for Contents {
    fn from(bytes: Vec<u8>) -> Self {
        Self::Bytes(bytes)
    }
}

impl Contents {
    pub(crate) fn save(&self, to: &Path) -> io::Result<()> {
        match self {
            Self::Bytes(bytes) => std::fs::write(to, bytes),
            Self::At(place) => std::fs::copy(place, to).map(drop),
        }
    }

    fn body(self) -> io::Result<(Body, u64)> {
        match self {
            Self::Bytes(bytes) => {
                let length = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
                Ok((bytes.into(), length))
            }
            Self::At(place) => {
                let file = File::open(place)?;
                let length = file.metadata()?.len();
                Ok((Body::wrap_stream(stream::iter(pieces(file))), length))
            }
        }
    }
}

impl Shared {
    pub(crate) async fn upload(&self, name: &str, contents: Contents) -> Result<String, Error> {
        let unread = |e| Error::Refused(format!("Not sent, since {name} cannot be read: {e}"));
        let (body, length) = contents.body().map_err(unread)?;
        let mut url = Url::parse(&self.at("upload")).map_err(|_| Error::Offline(String::new()))?;
        if let Ok(mut parts) = url.path_segments_mut() {
            parts.push(name);
        }
        let request = self.http.post(url).bearer_auth(&self.token);
        let request = request.header(CONTENT_LENGTH, length).body(body);
        match answer(request.timeout(patience(length))).await? {
            Reply::Text { text } => Ok(text),
            _ => Err(Error::Refused("The upload went nowhere".into())),
        }
    }
}

fn pieces(mut file: File) -> impl Iterator<Item = io::Result<Vec<u8>>> {
    std::iter::from_fn(move || {
        let mut piece = Vec::new();
        let read = file.by_ref().take(PIECE).read_to_end(&mut piece);
        match read {
            Ok(0) => None,
            Ok(_) => Some(Ok(piece)),
            Err(e) => Some(Err(e)),
        }
    })
}

const fn patience(length: u64) -> Duration {
    Duration::from_secs(300 + (length >> 16))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_read_in_pieces_and_whole() {
        let place = std::env::temp_dir().join(format!("shed-ui-pieces-{}", std::process::id()));
        let bytes: Vec<u8> = (0..600_000_u32).map(|n| n.to_le_bytes()[0]).collect();
        std::fs::write(&place, &bytes).unwrap();
        let read: Vec<Vec<u8>> = pieces(File::open(&place).unwrap()).map(Result::unwrap).collect();
        std::fs::remove_file(&place).unwrap();
        assert_eq!((read.len(), read.concat() == bytes), (3, true));
        assert!(Contents::At(place).body().is_err());
    }

    #[test]
    fn a_large_file_gets_more_time() {
        assert_eq!(patience(1_000), Duration::from_mins(5));
        assert_eq!(patience(50 << 20), Duration::from_secs(1_100));
    }
}
