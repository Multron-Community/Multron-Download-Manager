use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

use buffers::ByteBuf;
use librqbit_core::lengths::{ChunkInfo, ValidPieceIndex};
use peer_binary_protocol::Piece;

use crate::{
    chunk_tracker::{ChunkMarkingResult, ChunkTracker},
    file_info::FileInfo,
    type_aliases::{FileInfos, FilePriorities, PeerHandle},
};

#[derive(Debug, Clone)]
pub struct InflightPiece {
    pub peer: PeerHandle,
    pub started: Instant,
}

#[derive(Debug)]
pub enum AcquireResult {
    Reserved(ValidPieceIndex),
    Stolen {
        piece: ValidPieceIndex,
        from_peer: PeerHandle,
    },
    NoneAvailable,
}

pub struct AcquireRequest<'a, I, P, S>
where
    I: Iterator<Item = ValidPieceIndex>,
    P: Fn(ValidPieceIndex) -> bool,
    S: Fn(ValidPieceIndex) -> bool,
{
    pub peer: PeerHandle,
    pub peer_avg_time: Option<Duration>,
    pub priority_pieces: I,
    pub file_priorities: &'a FilePriorities,
    pub file_infos: &'a FileInfos,
    pub peer_has_piece: P,
    pub can_steal: S,
    pub sequential: bool,
    pub piece_ranks: &'a [u8],
}

pub struct PieceTracker {
    chunks: ChunkTracker,
    inflight: HashMap<ValidPieceIndex, InflightPiece>,
    copies: Option<Vec<u8>>,
}

pub const PLENTY_OF_COPIES: u8 = 8;

impl PieceTracker {
    pub fn new(chunks: ChunkTracker) -> Self {
        Self {
            chunks,
            inflight: HashMap::new(),
            copies: None,
        }
    }

    pub fn chunks(&self) -> &ChunkTracker {
        &self.chunks
    }

    pub fn into_chunks(mut self) -> ChunkTracker {
        for piece in self.inflight.into_keys() {
            self.chunks.queue_piece_again(piece);
        }
        self.chunks.queue_unfinished_pieces();
        self.chunks
    }

    pub fn set_copies(&mut self, copies: Option<Vec<u8>>) {
        self.copies = copies;
    }

    pub fn acquire_piece<I, P, S>(&mut self, mut req: AcquireRequest<I, P, S>) -> AcquireResult
    where
        I: Iterator<Item = ValidPieceIndex>,
        P: Fn(ValidPieceIndex) -> bool,
        S: Fn(ValidPieceIndex) -> bool,
    {
        if let Some(result) = self.try_steal(&req, 10.0) {
            return result;
        }

        for piece in &mut req.priority_pieces {
            if !self.chunks.is_piece_have(piece)
                && !self.inflight.contains_key(&piece)
                && (req.peer_has_piece)(piece)
            {
                return self.reserve_piece(piece, req.peer);
            }
        }

        let started = self
            .chunks
            .iter_started_pieces()
            .filter(|(p, _)| !self.inflight.contains_key(p) && (req.peer_has_piece)(*p))
            .max_by_key(|(p, bytes)| (*bytes, std::cmp::Reverse(p.get())))
            .map(|(p, _)| p);
        if let Some(piece) = started {
            return self.reserve_piece(piece, req.peer);
        }

        let next = {
            let mut offered = self
                .chunks
                .iter_queued_pieces(req.file_priorities, req.file_infos)
                .filter(|p| (req.peer_has_piece)(*p));
            let ranks = req.piece_ranks;
            let rank = |p: ValidPieceIndex| {
                std::cmp::Reverse(ranks.get(p.get_usize()).copied().unwrap_or(1))
            };
            match &self.copies {
                _ if req.sequential => offered.min_by_key(|p| (rank(*p), p.get())),
                Some(copies) => offered.min_by_key(|p| {
                    (
                        rank(*p),
                        copies
                            .get(p.get_usize())
                            .copied()
                            .unwrap_or(PLENTY_OF_COPIES),
                    )
                }),
                None if ranks.is_empty() => offered.next(),
                None => offered.min_by_key(|p| rank(*p)),
            }
        };
        if let Some(piece) = next {
            return self.reserve_piece(piece, req.peer);
        }

        if let Some(result) = self.try_steal(&req, 3.0) {
            return result;
        }

        AcquireResult::NoneAvailable
    }

    fn reserve_piece(&mut self, piece: ValidPieceIndex, peer: PeerHandle) -> AcquireResult {
        self.chunks.reserve_needed_piece(piece);
        self.inflight.insert(
            piece,
            InflightPiece {
                peer,
                started: Instant::now(),
            },
        );
        AcquireResult::Reserved(piece)
    }

    fn try_steal<I, P, S>(
        &mut self,
        req: &AcquireRequest<I, P, S>,
        threshold: f64,
    ) -> Option<AcquireResult>
    where
        I: Iterator<Item = ValidPieceIndex>,
        P: Fn(ValidPieceIndex) -> bool,
        S: Fn(ValidPieceIndex) -> bool,
    {
        let my_avg = req.peer_avg_time?;
        let min_elapsed = Duration::from_secs_f64(my_avg.as_secs_f64() * threshold);

        let (piece, old_peer, _) = self
            .inflight
            .iter()
            .filter(|(_, info)| info.peer != req.peer)
            .filter(|(p, _)| (req.peer_has_piece)(**p))
            .map(|(p, info)| (*p, info.peer, info.started.elapsed()))
            .filter(|(_, _, elapsed)| *elapsed >= min_elapsed)
            .max_by_key(|(_, _, elapsed)| *elapsed)?;

        if !(req.can_steal)(piece) {
            return None;
        }

        let info = self.inflight.get_mut(&piece)?;
        info.peer = req.peer;
        info.started = Instant::now();

        Some(AcquireResult::Stolen {
            piece,
            from_peer: old_peer,
        })
    }

    pub fn take_inflight(&mut self, piece: ValidPieceIndex) -> Option<Duration> {
        let inflight = self.inflight.remove(&piece)?;
        Some(inflight.started.elapsed())
    }

    pub fn mark_piece_hash_ok(&mut self, piece: ValidPieceIndex) {
        self.chunks.mark_piece_downloaded(piece);
    }

    pub fn mark_piece_hash_failed(&mut self, piece: ValidPieceIndex) {
        self.chunks.mark_piece_broken_if_not_have(piece);
    }

    fn pieces_owned_by(&self, peer: PeerHandle) -> Vec<ValidPieceIndex> {
        self.inflight
            .iter()
            .filter(|(_, info)| info.peer == peer)
            .map(|(p, _)| *p)
            .collect()
    }

    pub fn forget_pieces_owned_by(&mut self, peer: PeerHandle) {
        for piece in self.pieces_owned_by(peer) {
            self.inflight.remove(&piece);
            self.chunks.mark_piece_broken_if_not_have(piece);
        }
    }

    pub fn release_pieces_owned_by(&mut self, peer: PeerHandle) -> usize {
        let pieces_to_release = self.pieces_owned_by(peer);
        let count = pieces_to_release.len();
        for piece in pieces_to_release {
            self.inflight.remove(&piece);
            self.chunks.queue_piece_again(piece);
        }
        count
    }

    pub fn get_inflight(&self, piece: ValidPieceIndex) -> Option<&InflightPiece> {
        self.inflight.get(&piece)
    }

    #[allow(dead_code)]
    pub fn is_inflight(&self, piece: ValidPieceIndex) -> bool {
        self.inflight.contains_key(&piece)
    }

    #[allow(dead_code)]
    pub fn inflight_count(&self) -> usize {
        self.inflight.len()
    }

    pub fn mark_chunk_downloaded(
        &mut self,
        piece: &Piece<ByteBuf<'_>>,
    ) -> Option<ChunkMarkingResult> {
        self.chunks.mark_chunk_downloaded(piece)
    }

    pub fn still_wants(&self, peer: PeerHandle, chunk: &ChunkInfo) -> Option<bool> {
        let inflight = self.inflight.get(&chunk.piece_index)?;
        (inflight.peer == peer).then(|| !self.chunks.has_chunk(chunk))
    }

    pub fn update_only_files(
        &mut self,
        file_infos: &FileInfos,
        new_only_files: &HashSet<usize>,
    ) -> anyhow::Result<crate::chunk_tracker::HaveNeededSelected> {
        self.chunks.update_only_files(file_infos, new_only_files)
    }

    pub fn update_file_have_on_piece_completed(
        &mut self,
        piece_id: ValidPieceIndex,
        file_id: usize,
        file_info: &FileInfo,
    ) -> u64 {
        self.chunks
            .update_file_have_on_piece_completed(piece_id, file_id, file_info)
    }

    pub fn flush_have_pieces(&mut self, flush_async: bool) -> anyhow::Result<()> {
        self.chunks.get_have_pieces_mut().flush(flush_async)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{bitv::BitV as BitVTrait, type_aliases::BF};
    use librqbit_core::lengths::Lengths;
    use std::net::{IpAddr, Ipv4Addr, SocketAddr};

    fn peer(id: u8) -> PeerHandle {
        SocketAddr::new(IpAddr::V4(Ipv4Addr::new(127, 0, 0, id)), 6881)
    }

    fn make_test_chunk_tracker(num_pieces: u32) -> ChunkTracker {
        let piece_length = 16384u32; // 16KB pieces
        let total_length = piece_length as u64 * num_pieces as u64;

        let lengths = Lengths::new(total_length, piece_length).unwrap();

        let bf_len = lengths.piece_bitfield_bytes();

        let have = BF::from_boxed_slice(vec![0u8; bf_len].into_boxed_slice());

        let mut selected = BF::from_boxed_slice(vec![0u8; bf_len].into_boxed_slice());
        for i in 0..num_pieces as usize {
            selected.set(i, true);
        }

        let file_infos = vec![crate::file_info::FileInfo {
            relative_filename: "test.dat".into(),
            offset_in_torrent: 0,
            len: total_length,
            piece_range: 0..num_pieces,
            attrs: Default::default(),
        }];

        ChunkTracker::new(have.into_dyn(), selected, lengths, &file_infos).unwrap()
    }

    fn make_test_file_infos(num_pieces: u32) -> FileInfos {
        let piece_length = 16384u64;
        vec![crate::file_info::FileInfo {
            relative_filename: "test.dat".into(),
            offset_in_torrent: 0,
            len: piece_length * num_pieces as u64,
            piece_range: 0..num_pieces,
            attrs: Default::default(),
        }]
    }

    fn make_default_file_priorities(file_infos: &FileInfos) -> FilePriorities {
        (0..file_infos.len()).collect()
    }

    #[test]
    fn rare_pieces_come_first_and_common_ones_in_order() {
        let plain = tracker_order(None);
        let mut expected = vec![2, 4];
        expected.extend(plain.into_iter().filter(|p| *p != 2 && *p != 4));
        assert_eq!(tracker_order(Some(vec![8, 8, 1, 8, 2, 8])), expected);
    }

    #[test]
    fn a_piece_being_checked_is_queued_again_when_the_torrent_is_paused() {
        let mut tracker = PieceTracker::new(make_test_chunk_tracker(3));
        let file_infos = make_test_file_infos(3);
        let file_priorities = make_default_file_priorities(&file_infos);
        let mut next = |tracker: &mut PieceTracker| match tracker.acquire_piece(AcquireRequest {
            peer: peer(1),
            peer_avg_time: None,
            priority_pieces: std::iter::empty(),
            file_priorities: &file_priorities,
            file_infos: &file_infos,
            peer_has_piece: |_| true,
            can_steal: |_| true,
            sequential: false,
            piece_ranks: &[],
        }) {
            AcquireResult::Reserved(piece) => Some(piece.get()),
            _ => None,
        };
        let done = next(&mut tracker).unwrap();
        let done = tracker
            .chunks
            .get_lengths()
            .validate_piece_index(done)
            .unwrap();
        tracker.take_inflight(done);
        tracker.mark_piece_hash_ok(done);
        let checking = next(&mut tracker).unwrap();
        let checking = tracker
            .chunks
            .get_lengths()
            .validate_piece_index(checking)
            .unwrap();
        tracker.take_inflight(checking);

        let mut resumed = PieceTracker::new(tracker.into_chunks());
        let mut left = Vec::new();
        while let Some(piece) = next(&mut resumed) {
            left.push(piece);
        }
        left.sort_unstable();
        assert_eq!(left, [1, 2]);
    }

    fn next_for(
        tracker: &mut PieceTracker,
        who: PeerHandle,
        infos: &FileInfos,
    ) -> Option<ValidPieceIndex> {
        let file_priorities = make_default_file_priorities(infos);
        match tracker.acquire_piece(AcquireRequest {
            peer: who,
            peer_avg_time: None,
            priority_pieces: std::iter::empty(),
            file_priorities: &file_priorities,
            file_infos: infos,
            peer_has_piece: |_| true,
            can_steal: |_| true,
            sequential: false,
            piece_ranks: &[],
        }) {
            AcquireResult::Reserved(piece) => Some(piece),
            _ => None,
        }
    }

    fn big_piece_tracker() -> (PieceTracker, FileInfos) {
        let chunk = librqbit_core::constants::CHUNK_SIZE;
        let lengths = Lengths::new(chunk as u64 * 12, chunk * 4).unwrap();
        let bytes = lengths.piece_bitfield_bytes();
        let have = BF::from_boxed_slice(vec![0u8; bytes].into_boxed_slice());
        let mut selected = BF::from_boxed_slice(vec![0u8; bytes].into_boxed_slice());
        selected.get_mut(0..3).unwrap().fill(true);
        let mut infos = make_test_file_infos(3);
        infos[0].piece_range = 0..3;
        infos[0].len = chunk as u64 * 12;
        infos.truncate(1);
        let chunks = ChunkTracker::new(have.into_dyn(), selected, lengths, &infos).unwrap();
        (PieceTracker::new(chunks), infos)
    }

    fn give(tracker: &mut PieceTracker, piece: ValidPieceIndex, chunk: u32) -> ChunkMarkingResult {
        let size = librqbit_core::constants::CHUNK_SIZE;
        let data = vec![1u8; size as usize];
        tracker
            .mark_chunk_downloaded(&Piece::from_data(piece.get(), chunk * size, &data))
            .unwrap()
    }

    fn missing(tracker: &PieceTracker, who: PeerHandle, piece: ValidPieceIndex) -> Vec<u32> {
        tracker
            .chunks
            .get_lengths()
            .iter_chunk_infos(piece)
            .filter(|c| tracker.still_wants(who, c) == Some(true))
            .map(|c| c.chunk_index)
            .collect()
    }

    #[test]
    fn an_unfinished_piece_keeps_its_chunks_when_the_peer_leaves() {
        let size = librqbit_core::constants::CHUNK_SIZE as u64;
        let (mut tracker, infos) = big_piece_tracker();
        let first = next_for(&mut tracker, peer(1), &infos).unwrap();
        let second = next_for(&mut tracker, peer(2), &infos).unwrap();
        give(&mut tracker, second, 0);
        give(&mut tracker, second, 2);
        assert_eq!(tracker.chunks().partial_bytes(), 2 * size);

        tracker.release_pieces_owned_by(peer(1));
        tracker.release_pieces_owned_by(peer(2));
        assert_eq!(tracker.chunks().partial_bytes(), 2 * size);

        let again = next_for(&mut tracker, peer(3), &infos).unwrap();
        assert_eq!(again, second, "a started piece goes on first");
        assert_ne!(again, first);
        assert_eq!(missing(&tracker, peer(3), again), [1, 3]);
        assert!(missing(&tracker, peer(2), again).is_empty());
        assert!(matches!(
            give(&mut tracker, again, 1),
            ChunkMarkingResult::NotCompleted
        ));
        assert!(matches!(
            give(&mut tracker, again, 3),
            ChunkMarkingResult::Completed
        ));
        tracker.take_inflight(again);
        tracker.mark_piece_hash_ok(again);
        assert_eq!(tracker.chunks().partial_bytes(), 0);
    }

    #[test]
    fn pausing_keeps_unfinished_pieces_but_not_unchecked_ones() {
        let size = librqbit_core::constants::CHUNK_SIZE as u64;
        let (mut tracker, infos) = big_piece_tracker();
        let half = next_for(&mut tracker, peer(1), &infos).unwrap();
        give(&mut tracker, half, 1);
        let unchecked = next_for(&mut tracker, peer(2), &infos).unwrap();
        for c in 0..4 {
            give(&mut tracker, unchecked, c);
        }
        tracker.take_inflight(unchecked);

        let mut resumed = PieceTracker::new(tracker.into_chunks());
        assert_eq!(resumed.chunks().partial_bytes(), size);
        assert_eq!(next_for(&mut resumed, peer(3), &infos), Some(half));
        assert_eq!(missing(&resumed, peer(3), half), [0, 2, 3]);
        assert_eq!(next_for(&mut resumed, peer(3), &infos), Some(unchecked));
        assert_eq!(missing(&resumed, peer(3), unchecked), [0, 1, 2, 3]);
    }

    #[test]
    fn a_piece_with_a_wrong_hash_starts_over() {
        let (mut tracker, infos) = big_piece_tracker();
        let piece = next_for(&mut tracker, peer(1), &infos).unwrap();
        for c in 0..4 {
            give(&mut tracker, piece, c);
        }
        tracker.take_inflight(piece);
        tracker.mark_piece_hash_failed(piece);
        assert_eq!(tracker.chunks().partial_bytes(), 0);
        assert_eq!(next_for(&mut tracker, peer(2), &infos), Some(piece));
        assert_eq!(missing(&tracker, peer(2), piece), [0, 1, 2, 3]);
    }

    fn tracker_order(copies: Option<Vec<u8>>) -> Vec<u32> {
        tracker_order_with(copies, false)
    }

    #[test]
    fn sequential_order_ignores_how_rare_a_piece_is() {
        assert_eq!(
            tracker_order_with(Some(vec![8, 8, 1, 8, 2, 8]), true),
            vec![0, 1, 2, 3, 4, 5]
        );
        assert_eq!(
            tracker_order_with(Some(vec![1, 1, 1, 1, 1, 8]), true),
            vec![0, 1, 2, 3, 4, 5]
        );
    }

    #[test]
    fn higher_ranked_pieces_come_first_in_every_order() {
        let ranks = [1, 1, 3, 1, 2, 1];
        assert_eq!(
            tracker_order_ranked(Some(vec![1, 1, 8, 1, 8, 1]), false, &ranks)[..2],
            [2, 4]
        );
        assert_eq!(
            tracker_order_ranked(Some(vec![1, 1, 8, 1, 8, 1]), true, &ranks),
            vec![2, 4, 0, 1, 3, 5]
        );
        assert_eq!(tracker_order_ranked(None, false, &ranks)[..2], [2, 4]);
        assert_eq!(tracker_order_ranked(None, false, &[]), tracker_order(None));
        assert_eq!(
            tracker_order_ranked(None, false, &[1; 6]),
            tracker_order(None)
        );
        let files: FileInfos = (0..6u32)
            .map(|i| crate::file_info::FileInfo {
                relative_filename: format!("f{i}").into(),
                offset_in_torrent: i as u64 * 16384,
                len: if i == 3 { 0 } else { 16384 },
                piece_range: i..i + 1,
                attrs: Default::default(),
            })
            .collect();
        assert_eq!(
            crate::torrent_state::piece_ranks_of(&files, &[1, 1, 1]),
            Vec::<u8>::new()
        );
        assert_eq!(
            crate::torrent_state::piece_ranks_of(&files, &[1, 1, 3, 3, 2]),
            vec![1, 1, 3, 0, 2, 1]
        );
    }

    fn tracker_order_with(copies: Option<Vec<u8>>, sequential: bool) -> Vec<u32> {
        tracker_order_ranked(copies, sequential, &[])
    }

    fn tracker_order_ranked(copies: Option<Vec<u8>>, sequential: bool, ranks: &[u8]) -> Vec<u32> {
        let mut tracker = PieceTracker::new(make_test_chunk_tracker(6));
        let file_infos = make_test_file_infos(6);
        let file_priorities = make_default_file_priorities(&file_infos);
        tracker.set_copies(copies);
        let mut order = Vec::new();
        while let AcquireResult::Reserved(piece) = tracker.acquire_piece(AcquireRequest {
            peer: peer(1),
            peer_avg_time: None,
            priority_pieces: std::iter::empty(),
            file_priorities: &file_priorities,
            file_infos: &file_infos,
            peer_has_piece: |_| true,
            can_steal: |_| true,
            sequential,
            piece_ranks: ranks,
        }) {
            order.push(piece.get());
        }
        order
    }

    #[test]
    fn test_new_piece_tracker() {
        let chunks = make_test_chunk_tracker(10);
        let tracker = PieceTracker::new(chunks);
        assert_eq!(tracker.inflight_count(), 0);
    }

    #[test]
    fn test_reserve_piece_from_queue() {
        let chunks = make_test_chunk_tracker(5);
        let mut tracker = PieceTracker::new(chunks);

        let file_infos = make_test_file_infos(5);
        let file_priorities = make_default_file_priorities(&file_infos);

        let result = tracker.acquire_piece(AcquireRequest {
            peer: peer(1),
            peer_avg_time: None,
            priority_pieces: std::iter::empty(),
            file_priorities: &file_priorities,
            file_infos: &file_infos,
            peer_has_piece: |_| true, // Peer has all pieces
            can_steal: |_| true,
            sequential: false,
            piece_ranks: &[],
        });

        match result {
            AcquireResult::Reserved(piece) => {
                assert_eq!(piece.get(), 0);
                assert!(tracker.is_inflight(piece));
                assert_eq!(tracker.inflight_count(), 1);
            }
            _ => panic!("Expected Reserved, got {:?}", result),
        }
    }

    #[test]
    fn test_reserve_filters_by_peer_has_piece() {
        let chunks = make_test_chunk_tracker(5);
        let mut tracker = PieceTracker::new(chunks);

        let file_infos = make_test_file_infos(5);
        let file_priorities = make_default_file_priorities(&file_infos);

        let result = tracker.acquire_piece(AcquireRequest {
            peer: peer(1),
            peer_avg_time: None,
            priority_pieces: std::iter::empty(),
            file_priorities: &file_priorities,
            file_infos: &file_infos,
            peer_has_piece: |p| p.get() >= 2,
            can_steal: |_| true,
            sequential: false,
            piece_ranks: &[],
        });

        match result {
            AcquireResult::Reserved(piece) => {
                assert!(piece.get() >= 2, "Should have gotten a piece >= 2");
            }
            _ => panic!("Expected Reserved, got {:?}", result),
        }
    }

    #[test]
    fn test_complete_piece() {
        let chunks = make_test_chunk_tracker(5);
        let mut tracker = PieceTracker::new(chunks);

        let file_infos = make_test_file_infos(5);
        let file_priorities = make_default_file_priorities(&file_infos);

        let result = tracker.acquire_piece(AcquireRequest {
            peer: peer(1),
            peer_avg_time: None,
            priority_pieces: std::iter::empty(),
            file_priorities: &file_priorities,
            file_infos: &file_infos,
            peer_has_piece: |_| true,
            can_steal: |_| true,
            sequential: false,
            piece_ranks: &[],
        });

        let piece = match result {
            AcquireResult::Reserved(p) => p,
            _ => panic!("Expected Reserved"),
        };

        let duration = tracker.take_inflight(piece);
        assert!(duration.is_some());
        assert!(!tracker.is_inflight(piece));
        tracker.mark_piece_hash_ok(piece);
        assert!(tracker.chunks().is_piece_have(piece));
    }

    #[test]
    fn test_fail_piece_requeues() {
        let chunks = make_test_chunk_tracker(5);
        let mut tracker = PieceTracker::new(chunks);

        let file_infos = make_test_file_infos(5);
        let file_priorities = make_default_file_priorities(&file_infos);

        let result = tracker.acquire_piece(AcquireRequest {
            peer: peer(1),
            peer_avg_time: None,
            priority_pieces: std::iter::empty(),
            file_priorities: &file_priorities,
            file_infos: &file_infos,
            peer_has_piece: |_| true,
            can_steal: |_| true,
            sequential: false,
            piece_ranks: &[],
        });

        let piece = match result {
            AcquireResult::Reserved(p) => p,
            _ => panic!("Expected Reserved"),
        };

        assert!(tracker.is_inflight(piece));

        let duration = tracker.take_inflight(piece);
        assert!(duration.is_some());
        tracker.mark_piece_hash_failed(piece);

        assert!(!tracker.is_inflight(piece));
        assert!(!tracker.chunks().is_piece_have(piece));
        let result2 = tracker.acquire_piece(AcquireRequest {
            peer: peer(2),
            peer_avg_time: None,
            priority_pieces: std::iter::empty(),
            file_priorities: &file_priorities,
            file_infos: &file_infos,
            peer_has_piece: |p| p == piece, // Only has the failed piece
            can_steal: |_| true,
            sequential: false,
            piece_ranks: &[],
        });

        match result2 {
            AcquireResult::Reserved(p) => assert_eq!(p, piece),
            _ => panic!("Expected piece to be re-reservable after fail"),
        }
    }

    #[test]
    fn test_release_pieces_owned_by_peer() {
        let chunks = make_test_chunk_tracker(5);
        let mut tracker = PieceTracker::new(chunks);

        let file_infos = make_test_file_infos(5);
        let file_priorities = make_default_file_priorities(&file_infos);

        let peer_a = peer(1);
        let peer_b = peer(2);

        let piece_a1 = match tracker.acquire_piece(AcquireRequest {
            peer: peer_a,
            peer_avg_time: None,
            priority_pieces: std::iter::empty(),
            file_priorities: &file_priorities,
            file_infos: &file_infos,
            peer_has_piece: |_| true,
            can_steal: |_| true,
            sequential: false,
            piece_ranks: &[],
        }) {
            AcquireResult::Reserved(p) => p,
            _ => panic!("Expected Reserved"),
        };
        let piece_a2 = match tracker.acquire_piece(AcquireRequest {
            peer: peer_a,
            peer_avg_time: None,
            priority_pieces: std::iter::empty(),
            file_priorities: &file_priorities,
            file_infos: &file_infos,
            peer_has_piece: |_| true,
            can_steal: |_| true,
            sequential: false,
            piece_ranks: &[],
        }) {
            AcquireResult::Reserved(p) => p,
            _ => panic!("Expected Reserved"),
        };

        let piece_b = match tracker.acquire_piece(AcquireRequest {
            peer: peer_b,
            peer_avg_time: None,
            priority_pieces: std::iter::empty(),
            file_priorities: &file_priorities,
            file_infos: &file_infos,
            peer_has_piece: |_| true,
            can_steal: |_| true,
            sequential: false,
            piece_ranks: &[],
        }) {
            AcquireResult::Reserved(p) => p,
            _ => panic!("Expected Reserved"),
        };

        assert_eq!(tracker.inflight_count(), 3);
        assert!(tracker.is_inflight(piece_a1));
        assert!(tracker.is_inflight(piece_a2));
        assert!(tracker.is_inflight(piece_b));

        let released = tracker.release_pieces_owned_by(peer_a);
        assert_eq!(released, 2);
        assert_eq!(tracker.inflight_count(), 1); // Only peer B's piece remains

        assert!(tracker.is_inflight(piece_b));
        assert!(!tracker.is_inflight(piece_a1));
        assert!(!tracker.is_inflight(piece_a2));
    }

    #[test]
    fn test_into_chunks_requeues_inflight() {
        let chunks = make_test_chunk_tracker(5);
        let mut tracker = PieceTracker::new(chunks);

        let file_infos = make_test_file_infos(5);
        let file_priorities = make_default_file_priorities(&file_infos);

        tracker.acquire_piece(AcquireRequest {
            peer: peer(1),
            peer_avg_time: None,
            priority_pieces: std::iter::empty(),
            file_priorities: &file_priorities,
            file_infos: &file_infos,
            peer_has_piece: |_| true,
            can_steal: |_| true,
            sequential: false,
            piece_ranks: &[],
        });
        tracker.acquire_piece(AcquireRequest {
            peer: peer(1),
            peer_avg_time: None,
            priority_pieces: std::iter::empty(),
            file_priorities: &file_priorities,
            file_infos: &file_infos,
            peer_has_piece: |_| true,
            can_steal: |_| true,
            sequential: false,
            piece_ranks: &[],
        });

        assert_eq!(tracker.inflight_count(), 2);

        let chunks = tracker.into_chunks();

        let mut new_tracker = PieceTracker::new(chunks);
        let result = new_tracker.acquire_piece(AcquireRequest {
            peer: peer(2),
            peer_avg_time: None,
            priority_pieces: std::iter::empty(),
            file_priorities: &file_priorities,
            file_infos: &file_infos,
            peer_has_piece: |_| true,
            can_steal: |_| true,
            sequential: false,
            piece_ranks: &[],
        });

        match result {
            AcquireResult::Reserved(p) => assert_eq!(p.get(), 0),
            _ => panic!("Expected to reserve piece 0 after into_chunks"),
        }
    }

    #[test]
    fn test_priority_pieces_checked_first() {
        let chunks = make_test_chunk_tracker(5);
        let mut tracker = PieceTracker::new(chunks);

        let file_infos = make_test_file_infos(5);
        let file_priorities = make_default_file_priorities(&file_infos);

        let piece3 = tracker
            .chunks()
            .get_lengths()
            .validate_piece_index(3)
            .unwrap();
        let piece2 = tracker
            .chunks()
            .get_lengths()
            .validate_piece_index(2)
            .unwrap();
        let priority = vec![piece3, piece2];

        let result = tracker.acquire_piece(AcquireRequest {
            peer: peer(1),
            peer_avg_time: None,
            priority_pieces: priority.into_iter(),
            file_priorities: &file_priorities,
            file_infos: &file_infos,
            peer_has_piece: |_| true,
            can_steal: |_| true,
            sequential: false,
            piece_ranks: &[],
        });

        match result {
            AcquireResult::Reserved(p) => assert_eq!(p.get(), 3),
            _ => panic!("Expected Reserved(3), got {:?}", result),
        }
    }

    #[test]
    fn test_none_available_when_no_pieces() {
        let chunks = make_test_chunk_tracker(5);
        let mut tracker = PieceTracker::new(chunks);

        let file_infos = make_test_file_infos(5);
        let file_priorities = make_default_file_priorities(&file_infos);

        let result = tracker.acquire_piece(AcquireRequest {
            peer: peer(1),
            peer_avg_time: None,
            priority_pieces: std::iter::empty(),
            file_priorities: &file_priorities,
            file_infos: &file_infos,
            peer_has_piece: |_| false, // Peer has nothing
            can_steal: |_| true,
            sequential: false,
            piece_ranks: &[],
        });

        match result {
            AcquireResult::NoneAvailable => {}
            _ => panic!("Expected NoneAvailable, got {:?}", result),
        }
    }

    #[test]
    fn test_take_inflight_nonexistent_piece_returns_none() {
        let chunks = make_test_chunk_tracker(5);
        let mut tracker = PieceTracker::new(chunks);
        let piece = tracker
            .chunks()
            .get_lengths()
            .validate_piece_index(0)
            .unwrap();

        let result = tracker.take_inflight(piece);
        assert!(result.is_none());
    }

    #[test]
    fn test_steal_only_pieces_peer_has() {
        let chunks = make_test_chunk_tracker(5);
        let mut tracker = PieceTracker::new(chunks);

        let file_infos = make_test_file_infos(5);
        let file_priorities = make_default_file_priorities(&file_infos);

        let peer_a = peer(1);
        let peer_b = peer(2);

        let piece_0 = match tracker.acquire_piece(AcquireRequest {
            peer: peer_a,
            peer_avg_time: None,
            priority_pieces: std::iter::empty(),
            file_priorities: &file_priorities,
            file_infos: &file_infos,
            peer_has_piece: |_| true,
            can_steal: |_| true,
            sequential: false,
            piece_ranks: &[],
        }) {
            AcquireResult::Reserved(p) => {
                assert_eq!(p.get(), 0);
                p
            }
            _ => panic!("Expected Reserved"),
        };

        let piece_4 = match tracker.acquire_piece(AcquireRequest {
            peer: peer_a,
            peer_avg_time: None,
            priority_pieces: std::iter::empty(),
            file_priorities: &file_priorities,
            file_infos: &file_infos,
            peer_has_piece: |_| true,
            can_steal: |_| true,
            sequential: false,
            piece_ranks: &[],
        }) {
            AcquireResult::Reserved(p) => {
                assert_eq!(p.get(), 4);
                p
            }
            _ => panic!("Expected Reserved"),
        };

        std::thread::sleep(Duration::from_millis(5));

        let result = tracker.acquire_piece(AcquireRequest {
            peer: peer_b,
            peer_avg_time: Some(Duration::from_millis(1)),
            priority_pieces: std::iter::empty(),
            file_priorities: &file_priorities,
            file_infos: &file_infos,
            peer_has_piece: |p| p.get() == 4, // Peer B only has piece 4
            can_steal: |_| true,
            sequential: false,
            piece_ranks: &[],
        });

        match result {
            AcquireResult::Stolen { piece, from_peer } => {
                assert_eq!(piece, piece_4, "Should steal piece 4 (the one peer B has)");
                assert_eq!(from_peer, peer_a);
                assert_eq!(tracker.get_inflight(piece_0).unwrap().peer, peer_a);
            }
            _ => panic!("Expected Stolen, got {:?}", result),
        }
    }
}
