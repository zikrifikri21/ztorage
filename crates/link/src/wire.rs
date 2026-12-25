//! Hand-rolled little-endian frames: `[tag u8][body_len u32][body]`. Lengths are checked before allocating,
//! so a peer that has not been accepted yet can only make us read a bounded header.
use crate::error::{LinkError, Result};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub const VERSION: u8 = 2;
pub const CHUNK: u64 = 4 * 1024 * 1024;
pub const MAX_HEADER: usize = 1024;
pub const MAX_OFFER: usize = 4 * 1024 * 1024;
pub const MAX_FILES: usize = 100_000;
pub const MAX_NAME: usize = 255;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileSpec {
    /// '/'-separated relative path; a trailing '/' marks an (empty) directory.
    pub rel_path: String,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResumeInfo {
    pub file: u32,
    pub done_ranges: Vec<(u64, u64)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Frame {
    Hello {
        version: u8,
        name: String,
    },
    /// `session` is chosen by the sender; data connections quote it in `Join`.
    Offer {
        session: u64,
        files: Vec<FileSpec>,
    },
    Accept {
        resume: Vec<ResumeInfo>,
    },
    Deny {
        reason: String,
    },
    /// Followed on the wire by `len` payload bytes (not part of the frame body).
    Chunk {
        file: u32,
        offset: u64,
        len: u32,
        hash: [u8; 32],
    },
    FileDone {
        file: u32,
        hash: [u8; 32],
    },
    Done,
    Cancel,
    Join {
        session: u64,
    },
    Pair {
        name: String,
        port: u16,
        proof: [u8; 32],
    },
    PairOk {
        name: String,
    },
    /// Receiver -> sender on the control connection: bytes that are safely on the receiver's disk. The sender shows this,
    /// not what it has pushed into socket buffers (which ran 30-50% ahead).
    Progress {
        done: u64,
    },
}

fn put_str(b: &mut Vec<u8>, s: &str) {
    let s = &s.as_bytes()[..s.len().min(MAX_NAME)];
    b.extend_from_slice(&(s.len() as u16).to_le_bytes());
    b.extend_from_slice(s);
}

struct Rd<'a>(&'a [u8]);
impl Rd<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8]> {
        if self.0.len() < n {
            return Err(LinkError::Protocol("truncated frame".into()));
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    fn hash(&mut self) -> Result<[u8; 32]> {
        Ok(self.take(32)?.try_into().unwrap())
    }
    fn str(&mut self) -> Result<String> {
        let n = self.u16()? as usize;
        if n > MAX_NAME * 4 {
            return Err(LinkError::Protocol("string too long".into()));
        }
        String::from_utf8(self.take(n)?.to_vec()).map_err(|_| LinkError::Protocol("bad utf-8".into()))
    }
}

impl Frame {
    fn tag(&self) -> u8 {
        match self {
            Frame::Hello { .. } => 1,
            Frame::Offer { .. } => 2,
            Frame::Accept { .. } => 3,
            Frame::Deny { .. } => 4,
            Frame::Chunk { .. } => 5,
            Frame::FileDone { .. } => 6,
            Frame::Done => 7,
            Frame::Cancel => 8,
            Frame::Join { .. } => 9,
            Frame::Pair { .. } => 10,
            Frame::PairOk { .. } => 11,
            Frame::Progress { .. } => 12,
        }
    }

    pub fn encode(&self) -> Result<Vec<u8>> {
        let mut b = vec![self.tag(), 0, 0, 0, 0];
        match self {
            Frame::Hello { version, name } => {
                b.push(*version);
                put_str(&mut b, name);
            }
            Frame::Offer { session, files } => {
                if files.len() > MAX_FILES {
                    return Err(LinkError::Protocol("too many files".into()));
                }
                b.extend_from_slice(&session.to_le_bytes());
                b.extend_from_slice(&(files.len() as u32).to_le_bytes());
                for f in files {
                    if f.rel_path.len() > u16::MAX as usize {
                        return Err(LinkError::Protocol("path too long".into()));
                    }
                    b.extend_from_slice(&(f.rel_path.len() as u16).to_le_bytes());
                    b.extend_from_slice(f.rel_path.as_bytes());
                    b.extend_from_slice(&f.size.to_le_bytes());
                }
            }
            Frame::Accept { resume } => {
                b.extend_from_slice(&(resume.len() as u32).to_le_bytes());
                for r in resume {
                    b.extend_from_slice(&r.file.to_le_bytes());
                    b.extend_from_slice(&(r.done_ranges.len() as u32).to_le_bytes());
                    for (s, e) in &r.done_ranges {
                        b.extend_from_slice(&s.to_le_bytes());
                        b.extend_from_slice(&e.to_le_bytes());
                    }
                }
            }
            Frame::Deny { reason } => put_str(&mut b, reason),
            Frame::Chunk { file, offset, len, hash } => {
                b.extend_from_slice(&file.to_le_bytes());
                b.extend_from_slice(&offset.to_le_bytes());
                b.extend_from_slice(&len.to_le_bytes());
                b.extend_from_slice(hash);
            }
            Frame::FileDone { file, hash } => {
                b.extend_from_slice(&file.to_le_bytes());
                b.extend_from_slice(hash);
            }
            Frame::Done | Frame::Cancel => {}
            Frame::Join { session } => b.extend_from_slice(&session.to_le_bytes()),
            Frame::Pair { name, port, proof } => {
                put_str(&mut b, name);
                b.extend_from_slice(&port.to_le_bytes());
                b.extend_from_slice(proof);
            }
            Frame::PairOk { name } => put_str(&mut b, name),
            Frame::Progress { done } => b.extend_from_slice(&done.to_le_bytes()),
        }
        let body = b.len() - 5;
        if body > limit(self.tag()) {
            return Err(LinkError::Protocol("frame too large".into()));
        }
        b[1..5].copy_from_slice(&(body as u32).to_le_bytes());
        Ok(b)
    }

    pub async fn write<W: AsyncWrite + Unpin>(&self, w: &mut W) -> Result<()> {
        w.write_all(&self.encode()?).await?;
        w.flush().await?;
        Ok(())
    }

    pub async fn read<R: AsyncRead + Unpin>(r: &mut R) -> Result<Frame> {
        let mut h = [0u8; 5];
        r.read_exact(&mut h).await?;
        let (tag, n) = (h[0], u32::from_le_bytes(h[1..5].try_into().unwrap()) as usize);
        if n > limit(tag) {
            return Err(LinkError::Protocol(format!("frame of {n} bytes exceeds limit")));
        }
        let mut body = vec![0u8; n];
        r.read_exact(&mut body).await?;
        Self::decode(tag, &body)
    }

    fn decode(tag: u8, body: &[u8]) -> Result<Frame> {
        let mut r = Rd(body);
        let f = match tag {
            1 => Frame::Hello { version: r.u8()?, name: r.str()? },
            2 => {
                let session = r.u64()?;
                let n = r.u32()? as usize;
                if n > MAX_FILES {
                    return Err(LinkError::Protocol("too many files".into()));
                }
                let mut files = Vec::with_capacity(n.min(4096));
                for _ in 0..n {
                    let l = r.u16()? as usize;
                    let rel_path = String::from_utf8(r.take(l)?.to_vec()).map_err(|_| LinkError::Protocol("bad utf-8".into()))?;
                    files.push(FileSpec { rel_path, size: r.u64()? });
                }
                Frame::Offer { session, files }
            }
            3 => {
                let n = r.u32()? as usize;
                let mut resume = Vec::with_capacity(n.min(4096));
                for _ in 0..n {
                    let file = r.u32()?;
                    let k = r.u32()? as usize;
                    let mut done_ranges = Vec::with_capacity(k.min(4096));
                    for _ in 0..k {
                        done_ranges.push((r.u64()?, r.u64()?));
                    }
                    resume.push(ResumeInfo { file, done_ranges });
                }
                Frame::Accept { resume }
            }
            4 => Frame::Deny { reason: r.str()? },
            5 => Frame::Chunk { file: r.u32()?, offset: r.u64()?, len: r.u32()?, hash: r.hash()? },
            6 => Frame::FileDone { file: r.u32()?, hash: r.hash()? },
            7 => Frame::Done,
            8 => Frame::Cancel,
            9 => Frame::Join { session: r.u64()? },
            10 => Frame::Pair { name: r.str()?, port: r.u16()?, proof: r.hash()? },
            11 => Frame::PairOk { name: r.str()? },
            12 => Frame::Progress { done: r.u64()? },
            t => return Err(LinkError::Protocol(format!("unknown frame {t}"))),
        };
        Ok(f)
    }
}

fn limit(tag: u8) -> usize {
    if tag == 2 || tag == 3 { MAX_OFFER } else { MAX_HEADER }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn rt(f: Frame) {
        let mut buf = vec![];
        f.write(&mut buf).await.unwrap();
        assert_eq!(Frame::read(&mut &buf[..]).await.unwrap(), f);
    }

    #[tokio::test]
    async fn frame_roundtrip_all_variants() {
        rt(Frame::Hello { version: 1, name: "Pixel".into() }).await;
        rt(Frame::Offer {
            session: 7,
            files: vec![FileSpec { rel_path: "a/b.txt".into(), size: 5 }, FileSpec { rel_path: "d/".into(), size: 0 }],
        })
        .await;
        rt(Frame::Accept { resume: vec![ResumeInfo { file: 1, done_ranges: vec![(0, 4), (8, 9)] }] }).await;
        rt(Frame::Deny { reason: "no".into() }).await;
        rt(Frame::Chunk { file: 3, offset: 4096, len: 10, hash: [9; 32] }).await;
        rt(Frame::FileDone { file: 3, hash: [1; 32] }).await;
        rt(Frame::Done).await;
        rt(Frame::Cancel).await;
        rt(Frame::Join { session: 99 }).await;
        rt(Frame::Pair { name: "x".into(), port: 53420, proof: [5; 32] }).await;
        rt(Frame::PairOk { name: "y".into() }).await;
        rt(Frame::Progress { done: 1 << 40 }).await;
    }

    #[tokio::test]
    async fn oversized_offer_is_rejected() {
        let many = Frame::Offer { session: 1, files: vec![FileSpec { rel_path: "a".into(), size: 1 }; MAX_FILES + 1] };
        assert!(many.encode().is_err());
        let big = Frame::Offer { session: 1, files: vec![FileSpec { rel_path: "x".repeat(60_000), size: 1 }; 80] };
        assert!(big.encode().is_err());
        // a hostile header claiming a huge body is refused before allocation
        let mut h = vec![2u8];
        h.extend_from_slice(&(MAX_OFFER as u32 + 1).to_le_bytes());
        assert!(Frame::read(&mut &h[..]).await.is_err());
        let mut h = vec![1u8];
        h.extend_from_slice(&2000u32.to_le_bytes());
        assert!(Frame::read(&mut &h[..]).await.is_err());
    }

    #[tokio::test]
    async fn truncated_frame_errors() {
        let mut buf = vec![];
        Frame::Hello { version: 1, name: "abc".into() }.write(&mut buf).await.unwrap();
        buf.truncate(buf.len() - 2);
        assert!(Frame::read(&mut &buf[..]).await.is_err());
    }
}
