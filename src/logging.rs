//! ログ（tracing）。`%LOCALAPPDATA%\ShutdownLens\logs\shutdown-lens.log` に 1MB × 3 世代。
//!
//! ログが書けなくても本体の動作は止めない。ファイルへの書き込みは専用のスレッドが行い、
//! ログを出す側（シャットダウンの問い合わせに答える UI スレッドなど）はディスクを待たない。
//! 書き込みが追いつかないときは、そのログを捨てる。

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{SyncSender, TrySendError, sync_channel};
use std::thread;

pub const FILE_NAME: &str = "shutdown-lens.log";
pub const MAX_BYTES: u64 = 1024 * 1024;
pub const GENERATIONS: usize = 3;
/// 書き込み待ちにためておけるログの件数。超えた分は捨てる。
const QUEUE_LEN: usize = 1024;

/// 大きさで世代交代するファイル。`name`、`name.1`、`name.2` … の順に古くなる。
pub struct RotatingFile {
    dir: PathBuf,
    name: String,
    max_bytes: u64,
    generations: usize,
    file: Option<File>,
    size: u64,
}

impl RotatingFile {
    pub fn open(dir: &Path, name: &str, max_bytes: u64, generations: usize) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let mut me = Self {
            dir: dir.to_path_buf(),
            name: name.to_string(),
            max_bytes,
            generations: generations.max(1),
            file: None,
            size: 0,
        };
        me.reopen()?;
        Ok(me)
    }

    fn path(&self, generation: usize) -> PathBuf {
        if generation == 0 {
            self.dir.join(&self.name)
        } else {
            self.dir.join(format!("{}.{generation}", self.name))
        }
    }

    fn reopen(&mut self) -> io::Result<()> {
        let f = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.path(0))?;
        self.size = f.metadata().map(|m| m.len()).unwrap_or(0);
        self.file = Some(f);
        Ok(())
    }

    fn rotate(&mut self) -> io::Result<()> {
        self.file = None;
        let _ = fs::remove_file(self.path(self.generations - 1));
        for g in (0..self.generations - 1).rev() {
            let _ = fs::rename(self.path(g), self.path(g + 1));
        }
        self.reopen()
    }
}

impl Write for RotatingFile {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.size > 0 && self.size + buf.len() as u64 > self.max_bytes {
            self.rotate()?;
        }
        let f = self
            .file
            .as_mut()
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotConnected))?;
        let n = f.write(buf)?;
        self.size += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        match self.file.as_mut() {
            Some(f) => f.flush(),
            None => Ok(()),
        }
    }
}

/// ログを書き込みスレッドに渡すだけの書き手。待たずに戻り、満杯なら捨てる。
#[derive(Clone)]
pub struct NonBlocking(SyncSender<Vec<u8>>);

impl Write for NonBlocking {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self.0.try_send(buf.to_vec()) {
            Ok(()) | Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => {
                Ok(buf.len())
            }
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// `sink` に書き込むスレッドを立て、そこへ渡す書き手を返す。
pub fn spawn_writer<W: Write + Send + 'static>(
    mut sink: W,
    queue_len: usize,
) -> io::Result<NonBlocking> {
    let (tx, rx) = sync_channel::<Vec<u8>>(queue_len);
    thread::Builder::new()
        .name("log-writer".into())
        .spawn(move || {
            for buf in rx {
                let _ = sink.write_all(&buf);
                let _ = sink.flush();
            }
        })?;
    Ok(NonBlocking(tx))
}

/// ログを始める。`dir` が `None` か開けなければ、ログなしで続ける。
pub fn init(dir: Option<&Path>) {
    let Some(dir) = dir else { return };
    let Ok(file) = RotatingFile::open(dir, FILE_NAME, MAX_BYTES, GENERATIONS) else {
        return;
    };
    let Ok(writer) = spawn_writer(file, QUEUE_LEN) else {
        return;
    };
    let _ = tracing_subscriber::fmt()
        .with_writer(move || writer.clone())
        .with_ansi(false)
        .with_target(false)
        .with_max_level(tracing::Level::INFO)
        .try_init();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 書き込みが止まっていても、書き手は待たずに戻る
    #[test]
    fn non_blocking_never_waits() {
        struct Stuck(std::sync::mpsc::Receiver<()>);
        impl Write for Stuck {
            fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
                // 送り手が落ちるまで止まる
                let _ = self.0.recv();
                Ok(buf.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let (release, wait) = std::sync::mpsc::channel::<()>();
        let mut w = spawn_writer(Stuck(wait), 2).unwrap();
        let start = std::time::Instant::now();
        for _ in 0..100 {
            assert_eq!(w.write(b"line\n").unwrap(), 5);
        }
        assert!(start.elapsed() < std::time::Duration::from_millis(500));
        drop(release);
    }

    #[test]
    fn rotates_by_size_and_keeps_generations() {
        let dir =
            std::env::temp_dir().join(format!("shutdown-lens-log-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mut f = RotatingFile::open(&dir, "t.log", 10, 3).unwrap();
        for line in ["aaaaaaaa\n", "bbbbbbbb\n", "cccccccc\n", "dddddddd\n"] {
            f.write_all(line.as_bytes()).unwrap();
        }
        f.flush().unwrap();
        drop(f);
        let read = |n: &str| fs::read_to_string(dir.join(n)).unwrap();
        assert_eq!(read("t.log"), "dddddddd\n");
        assert_eq!(read("t.log.1"), "cccccccc\n");
        assert_eq!(read("t.log.2"), "bbbbbbbb\n");
        assert!(!dir.join("t.log.3").exists());

        // 開き直しても大きさを引き継ぐ
        let mut f = RotatingFile::open(&dir, "t.log", 10, 3).unwrap();
        f.write_all(b"eeeeeeee\n").unwrap();
        drop(f);
        assert_eq!(read("t.log"), "eeeeeeee\n");
        assert_eq!(read("t.log.1"), "dddddddd\n");
        fs::remove_dir_all(&dir).unwrap();
    }
}
