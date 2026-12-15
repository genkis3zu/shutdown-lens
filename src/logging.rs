//! ログ（tracing）。`%LOCALAPPDATA%\ShutdownLens\logs\shutdown-lens.log` に 1MB × 3 世代。
//!
//! ログが書けなくても本体の動作は止めない。ファイルへの書き込みは専用のスレッドが行い、
//! ログを出す側（シャットダウンの問い合わせに答える UI スレッドなど）はディスクを待たない。
//! 書き込みが追いつかないときは、そのログを捨てる。

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::mpsc::{SyncSender, TrySendError, sync_channel};
use std::thread;
use std::time::Duration;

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

/// 書き込みスレッドへの知らせ。
enum Msg {
    Data(Vec<u8>),
    /// ここまでに渡したログを書き終えたら返事をする
    Flush(SyncSender<()>),
}

/// ログを書き込みスレッドに渡すだけの書き手。待たずに戻り、満杯なら捨てる。
#[derive(Clone)]
pub struct NonBlocking(SyncSender<Msg>);

impl NonBlocking {
    /// ここまでに渡したログが書き終わるのを、最大 `timeout` だけ待つ。書き終わったら true。
    /// 終了するときに使う（シャットダウンの問い合わせへの応答では呼ばない）。
    pub fn flush_wait(&self, timeout: Duration) -> bool {
        let deadline = std::time::Instant::now() + timeout;
        let (ack_tx, ack_rx) = sync_channel(1);
        let mut request = Msg::Flush(ack_tx);
        // 満杯なら空くまで少しずつ待つ（期限まで）
        loop {
            match self.0.try_send(request) {
                Ok(()) => break,
                Err(TrySendError::Full(back)) => {
                    if std::time::Instant::now() >= deadline {
                        return false;
                    }
                    request = back;
                    thread::sleep(Duration::from_millis(5));
                }
                Err(TrySendError::Disconnected(_)) => return false,
            }
        }
        ack_rx
            .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
            .is_ok()
    }
}

impl Write for NonBlocking {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self.0.try_send(Msg::Data(buf.to_vec())) {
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
    let (tx, rx) = sync_channel::<Msg>(queue_len);
    thread::Builder::new()
        .name("log-writer".into())
        .spawn(move || {
            for msg in rx {
                match msg {
                    Msg::Data(buf) => {
                        let _ = sink.write_all(&buf);
                        let _ = sink.flush();
                    }
                    Msg::Flush(ack) => {
                        let _ = ack.try_send(());
                    }
                }
            }
        })?;
    Ok(NonBlocking(tx))
}

/// `init` で作った書き手（終了時の `flush` 用）。
static WRITER: OnceLock<NonBlocking> = OnceLock::new();

/// 書き込み待ちのログを、最大 `timeout` だけ待って書き出す。ログを始めていなければ何もしない。
pub fn flush(timeout: Duration) {
    if let Some(w) = WRITER.get() {
        let _ = w.flush_wait(timeout);
    }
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
    let _ = WRITER.set(writer.clone());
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

    /// 終了時の flush で、渡したログが書き終わる
    #[test]
    fn flush_wait_drains_queue() {
        use std::sync::{Arc, Mutex};
        #[derive(Clone, Default)]
        struct Shared(Arc<Mutex<Vec<u8>>>);
        impl Write for Shared {
            fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(buf);
                Ok(buf.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let sink = Shared::default();
        let mut w = spawn_writer(sink.clone(), 16).unwrap();
        w.write_all(b"a\n").unwrap();
        w.write_all(b"b\n").unwrap();
        assert!(w.flush_wait(Duration::from_secs(5)));
        assert_eq!(sink.0.lock().unwrap().as_slice(), b"a\nb\n");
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
