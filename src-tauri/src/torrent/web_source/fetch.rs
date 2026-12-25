use super::*;
use bytes::BytesMut;
use reqwest::header;

const TRIES: u32 = 4;
const MOST_PIECES: u64 = 16 * 1024 * 1024;
const SMALL: u64 = 256 * 1024;
const CUT_SHORT: &str = "the server closed the connection too early";
const MOST_THROWN_AWAY: u64 = 512 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub(in crate::torrent) enum Failure {
    NoRanges,
    Useless,
    Refused(String),
    Missing(usize),
    Closed,
    Busy(Duration),
    Broken(String),
}

#[derive(Debug, PartialEq)]
pub(in crate::torrent) struct SourceFile {
    pub(super) start: u64,
    pub(super) length: u64,
    pub(super) url: Option<String>,
    pub(super) pad: bool,
}

impl SourceFile {
    pub(super) fn there(&self) -> bool {
        self.pad || self.url.is_some()
    }
}

#[derive(Debug, PartialEq)]
pub(in crate::torrent) struct Layout {
    pub(super) piece_length: u64,
    pub(super) total: u64,
    pub(super) files: Vec<SourceFile>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Span {
    pub(super) file: usize,
    pub(super) from: u64,
    pub(super) length: u64,
}

impl Layout {
    pub(in crate::torrent) fn read(torrent: &[u8], seed: &str) -> Option<Self> {
        let meta = trackers::web_seed_layout(torrent, seed)?;
        let mut start = 0u64;
        let mut files = Vec::with_capacity(meta.files.len());
        for file in meta.files {
            files.push(SourceFile {
                start,
                length: file.length,
                url: file.url,
                pad: file.pad,
            });
            start = start.checked_add(file.length)?;
        }
        let usable = meta.piece_length > 0
            && start.div_ceil(meta.piece_length) <= MOST_PIECES
            && files.iter().any(|f| f.url.is_some() && f.length > 0);
        usable.then_some(Self {
            piece_length: meta.piece_length,
            total: start,
            files,
        })
    }

    pub(super) fn pieces(&self) -> u32 {
        self.total.div_ceil(self.piece_length) as u32
    }

    pub(super) fn piece_size(&self, piece: u32) -> u64 {
        let from = u64::from(piece) * self.piece_length;
        self.total.saturating_sub(from).min(self.piece_length)
    }

    pub(super) fn spans(&self, from: u64, length: u64) -> Vec<Span> {
        let end = (from + length).min(self.total);
        let first = self.files.partition_point(|f| f.start + f.length <= from);
        self.files[first.min(self.files.len())..]
            .iter()
            .enumerate()
            .take_while(|(_, f)| f.start < end)
            .filter(|(_, f)| f.length > 0)
            .map(|(i, f)| {
                let at = from.max(f.start);
                Span {
                    file: first + i,
                    from: at - f.start,
                    length: end.min(f.start + f.length) - at,
                }
            })
            .collect()
    }

    fn pieces_of(&self, file: usize) -> Option<(u64, u64)> {
        let f = &self.files[file];
        (f.length > 0).then(|| {
            (
                f.start / self.piece_length,
                (f.start + f.length - 1) / self.piece_length,
            )
        })
    }

    pub(super) fn not_needed(&self, needed: impl Fn(usize) -> bool) -> BTreeSet<usize> {
        let mut spare = BTreeSet::new();
        for back in [false, true] {
            let mut last: Option<(u64, u64)> = None;
            for step in 0..self.files.len() {
                let i = if back {
                    self.files.len() - 1 - step
                } else {
                    step
                };
                let Some(own) = self.pieces_of(i) else {
                    continue;
                };
                if needed(i) {
                    last = Some(own);
                }
                let touches = last.is_some_and(|l| own.0 <= l.1 && l.0 <= own.1);
                if !back && !touches {
                    spare.insert(i);
                } else if back && touches {
                    spare.remove(&i);
                }
            }
        }
        spare
    }

    pub(super) fn bitfield(&self, missing: &BTreeSet<usize>) -> Vec<u8> {
        let pieces = self.pieces();
        let mut bits = vec![0u8; (pieces as usize).div_ceil(8)];
        for piece in 0..pieces {
            bits[piece as usize / 8] |= 0x80 >> (piece % 8);
        }
        for (i, f) in self.files.iter().enumerate() {
            if f.length == 0 || (f.there() && !missing.contains(&i)) {
                continue;
            }
            let Some((first, last)) = self.pieces_of(i) else {
                continue;
            };
            for piece in first..=last {
                bits[piece as usize / 8] &= !(0x80 >> (piece % 8));
            }
        }
        bits
    }
}

pub(in crate::torrent) struct Site {
    pub(super) client: reqwest::Client,
    pub(super) guard: Option<Arc<crate::home_guard::HomeGuard>>,
    pub(super) layout: Arc<Layout>,
    pub(super) missing: Mutex<BTreeSet<usize>>,
    pub(in crate::torrent) proven: AtomicBool,
}

fn total_of(range: &str) -> Option<(u64, Option<u64>)> {
    let (span, total) = range.trim().strip_prefix("bytes")?.trim().split_once('/')?;
    let (from, _) = span.split_once('-')?;
    Some((from.trim().parse().ok()?, total.trim().parse().ok()))
}

fn plainly(e: reqwest::Error) -> String {
    format!("{:#}", anyhow::Error::from(e.without_url()))
}

fn wait_told(answer: &reqwest::Response) -> Duration {
    answer
        .headers()
        .get(header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse().ok())
        .map(Duration::from_secs)
        .unwrap_or_default()
}

impl Site {
    pub(super) fn has_nothing(&self) -> bool {
        self.layout
            .bitfield(&self.missing.lock())
            .iter()
            .all(|b| *b == 0)
    }

    async fn ask(&self, span: Span) -> std::result::Result<reqwest::Response, Failure> {
        let file = &self.layout.files[span.file];
        let Some(url) = file.url.as_deref() else {
            return Err(Failure::Missing(span.file));
        };
        if let (Some(guard), Ok(to)) = (&self.guard, url::Url::parse(url)) {
            let outside = url::Url::parse("https://torrent.invalid/").expect("a fixed address");
            if to.query().is_some() && !guard.allows(&outside, &to) {
                return Err(Failure::Useless);
            }
        }
        let whole = span.from == 0 && span.length == file.length;
        let mut request = self
            .client
            .get(url)
            .header(header::ACCEPT_ENCODING, "identity");
        if !whole {
            let last = span.from + span.length - 1;
            request = request.header(header::RANGE, format!("bytes={}-{last}", span.from));
        }
        let answer = request.send().await.map_err(|e| {
            if e.is_redirect() {
                Failure::Refused(plainly(e))
            } else {
                Failure::Broken(plainly(e))
            }
        })?;
        let status = answer.status().as_u16();
        match status {
            206 => {
                let told = answer
                    .headers()
                    .get(header::CONTENT_RANGE)
                    .and_then(|v| v.to_str().ok())
                    .and_then(total_of);
                match told {
                    Some((from, total)) => {
                        if total.is_some_and(|t| t != file.length) {
                            return Err(Failure::Missing(span.file));
                        }
                        if from != span.from {
                            return Err(Failure::NoRanges);
                        }
                    }
                    None if whole => {}
                    None => return Err(Failure::NoRanges),
                }
                self.proven.store(true, Ordering::Relaxed);
                Ok(answer)
            }
            200 => {
                if answer.content_length().is_some_and(|l| l != file.length) {
                    return Err(Failure::Missing(span.file));
                }
                if !whole {
                    return Err(Failure::NoRanges);
                }
                Ok(answer)
            }
            429 | 503 => Err(Failure::Busy(wait_told(&answer))),
            500..=599 | 408 => Err(Failure::Broken(format!("HTTP {status}"))),
            _ => Err(Failure::Missing(span.file)),
        }
    }
}

type Part = (Bytes, Option<Failure>);

struct Loading(tokio::task::JoinHandle<Part>);

impl Drop for Loading {
    fn drop(&mut self) {
        self.0.abort();
    }
}

async fn load(site: Arc<Site>, span: Span) -> Part {
    let mut answer = match site.ask(span).await {
        Ok(answer) => answer,
        Err(why) => return (Bytes::new(), Some(why)),
    };
    let mut data = BytesMut::with_capacity(span.length as usize);
    let mut why = None;
    while why.is_none() && (data.len() as u64) < span.length {
        match answer.chunk().await {
            Ok(Some(chunk)) => data.extend_from_slice(&chunk),
            Ok(None) => why = Some(Failure::Broken(CUT_SHORT.into())),
            Err(e) => why = Some(Failure::Broken(plainly(e))),
        }
    }
    data.truncate(span.length as usize);
    (data.freeze(), why)
}

pub(super) struct Reader {
    site: Arc<Site>,
    ahead: VecDeque<(Span, Option<Loading>)>,
    at: Option<(Span, reqwest::Response)>,
    held: BytesMut,
    tries: u32,
    parallel: usize,
}

impl Reader {
    pub(super) fn new(site: Arc<Site>, from: u64, length: u64, parallel: usize) -> Self {
        let spans = site.layout.spans(from, length);
        Self {
            site,
            ahead: spans.into_iter().map(|s| (s, None)).collect(),
            at: None,
            held: BytesMut::new(),
            tries: 0,
            parallel,
        }
    }

    async fn failed(&mut self, why: Failure) -> std::result::Result<(), Failure> {
        let Failure::Broken(_) = why else {
            return Err(why);
        };
        self.tries += 1;
        if self.tries >= TRIES {
            return Err(why);
        }
        if self.tries > 1 {
            tokio::time::sleep(Duration::from_millis(250 << self.tries)).await;
        }
        Ok(())
    }

    fn load_small_ones(&mut self) {
        if self.ahead.len() < 2 {
            return;
        }
        for (span, loading) in self.ahead.iter_mut().take(self.parallel) {
            let small = span.length <= SMALL && !self.site.layout.files[span.file].pad;
            if small && loading.is_none() {
                *loading = Some(Loading(tokio::spawn(load(self.site.clone(), *span))));
            }
        }
    }

    async fn next_part(&mut self) -> std::result::Result<(), Failure> {
        self.load_small_ones();
        let Some((span, mut loading)) = self.ahead.pop_front() else {
            return Err(Failure::Useless);
        };
        if self.site.layout.files[span.file].pad {
            let now = span.length.min(SMALL);
            self.held.resize(self.held.len() + now as usize, 0);
            if now < span.length {
                let rest = Span {
                    from: span.from + now,
                    length: span.length - now,
                    ..span
                };
                self.ahead.push_front((rest, None));
            }
            return Ok(());
        }
        let Some(loading) = loading.as_mut() else {
            return match self.site.ask(span).await {
                Ok(answer) => {
                    self.at = Some((span, answer));
                    Ok(())
                }
                Err(why) => {
                    self.ahead.push_front((span, None));
                    self.failed(why).await
                }
            };
        };
        let (data, why) = match (&mut loading.0).await {
            Ok(part) => part,
            Err(_) => (Bytes::new(), Some(Failure::Broken("stopped".into()))),
        };
        self.held.extend_from_slice(&data);
        if !data.is_empty() {
            self.tries = 0;
        }
        let Some(why) = why else {
            return Ok(());
        };
        let rest = Span {
            from: span.from + data.len() as u64,
            length: span.length - data.len() as u64,
            ..span
        };
        self.ahead.push_front((rest, None));
        self.failed(why).await
    }

    async fn more(&mut self) -> std::result::Result<(), Failure> {
        let Some((mut span, mut answer)) = self.at.take() else {
            return self.next_part().await;
        };
        match answer.chunk().await {
            Ok(Some(chunk)) => {
                self.tries = 0;
                let take = (chunk.len() as u64).min(span.length) as usize;
                self.held.extend_from_slice(&chunk[..take]);
                span.from += take as u64;
                span.length -= take as u64;
                if span.length > 0 {
                    self.at = Some((span, answer));
                }
                Ok(())
            }
            broken => {
                self.ahead.push_front((span, None));
                let why = match broken {
                    Err(e) => plainly(e),
                    _ => CUT_SHORT.to_string(),
                };
                self.failed(Failure::Broken(why)).await
            }
        }
    }

    pub(super) fn file(&self) -> Option<usize> {
        let open = self.at.as_ref().map(|(span, _)| span.file);
        open.or_else(|| self.ahead.front().map(|(span, _)| span.file))
    }

    pub(super) async fn read(&mut self, length: usize) -> std::result::Result<Bytes, Failure> {
        while self.held.len() < length {
            self.more().await?;
        }
        Ok(self.held.split_to(length).freeze())
    }

    pub(super) async fn skip(&mut self, mut length: u64) -> std::result::Result<(), Failure> {
        while length > 0 {
            if self.held.is_empty() {
                self.more().await?;
            }
            let now = length.min(self.held.len() as u64);
            let _ = self.held.split_to(now as usize);
            length -= now;
        }
        Ok(())
    }
}

pub(super) fn worth_skipping(length: u64) -> bool {
    length <= MOST_THROWN_AWAY
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(piece_length: u64, files: &[(u64, bool)]) -> Layout {
        let mut start = 0;
        let files = files
            .iter()
            .map(|(length, there)| {
                let f = SourceFile {
                    start,
                    length: *length,
                    url: there.then(|| "http://a.example/x".to_string()),
                    pad: false,
                };
                start += length;
                f
            })
            .collect();
        Layout {
            piece_length,
            total: start,
            files,
        }
    }

    fn span(file: usize, from: u64, length: u64) -> Span {
        Span { file, from, length }
    }

    #[test]
    fn pieces_are_put_together_from_the_right_parts_of_the_files() {
        let l = layout(
            10,
            &[(4, true), (0, true), (3, true), (20, true), (1, true)],
        );
        assert_eq!((l.pieces(), l.piece_size(0), l.piece_size(2)), (3, 10, 8));
        assert_eq!(
            l.spans(0, 10),
            [span(0, 0, 4), span(2, 0, 3), span(3, 0, 3)]
        );
        assert_eq!(l.spans(10, 10), [span(3, 3, 10)]);
        assert_eq!(l.spans(20, 10), [span(3, 13, 7), span(4, 0, 1)]);
        assert_eq!(l.spans(27, 1), [span(4, 0, 1)]);
        assert_eq!(l.spans(28, 5), []);
        for from in 0..28 {
            for length in 1..28 - from {
                let sum: u64 = l.spans(from, length).iter().map(|s| s.length).sum();
                assert_eq!(sum, length, "{from}+{length}");
            }
        }
    }

    #[test]
    fn pieces_of_missing_files_are_not_offered() {
        let l = layout(10, &[(10, true), (15, true), (5, true), (70, true)]);
        assert_eq!(l.bitfield(&BTreeSet::new()), [0xff, 0xc0]);
        assert_eq!(l.bitfield(&BTreeSet::from([1])), [0b1001_1111, 0xc0]);
        assert_eq!(l.bitfield(&BTreeSet::from([0, 1, 2, 3])), [0, 0]);
        let l = layout(10, &[(10, false), (0, false), (10, true)]);
        assert_eq!(l.bitfield(&BTreeSet::new()), [0b0100_0000]);
    }

    #[test]
    fn neighbours_that_share_a_piece_are_read_too() {
        let l = layout(
            10,
            &[
                (10, true),
                (12, true),
                (3, true),
                (0, true),
                (9, true),
                (30, true),
            ],
        );
        let spare = |wanted: &[usize]| {
            let spare = l.not_needed(|i| wanted.contains(&i));
            spare.into_iter().collect::<Vec<_>>()
        };
        assert_eq!(spare(&[0]), [1, 2, 4, 5]);
        assert_eq!(spare(&[2]), [0, 5]);
        assert_eq!(spare(&[4]), [0]);
        assert_eq!(spare(&[5]), [0, 1, 2]);
        assert_eq!(spare(&[0, 5]), [1, 2]);
        assert!(spare(&[1, 5]).first() == Some(&0));
        assert_eq!(spare(&[]), [0, 1, 2, 4, 5]);
    }

    #[test]
    fn answers_name_their_range() {
        assert_eq!(total_of("bytes 5-9/100"), Some((5, Some(100))));
        assert_eq!(total_of("bytes 5-9/*"), Some((5, None)));
        for odd in ["", "bytes", "bytes */100", "5-9/100", "bytes x-9/100"] {
            assert_eq!(total_of(odd), None, "{odd}");
        }
    }
}
