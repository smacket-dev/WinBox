use super::{Job, PIECE, WIDE_JOB, copy_jobs, find_pieces, wide};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

#[cfg(target_arch = "x86_64")]
#[test]
fn streaming_snapshot_preserves_unaligned_edges_and_surrounding_bytes() {
    if !std::is_x86_feature_detected!("avx") {
        return;
    }
    let len = (64 << 10) + 37;
    let src: Vec<u8> = (0..len + 64).map(|i| (i % 251) as u8).collect();
    for offset in [0, 1, 31, 32, 63] {
        let mut dst = vec![0xee; len + 128];
        // SAFETY: AVX is available, and the disjoint slices are valid for len bytes.
        unsafe { super::stream_snapshot(src[3..].as_ptr(), dst[offset..].as_mut_ptr(), len) };
        assert_eq!(&dst[offset..offset + len], &src[3..3 + len]);
        assert!(dst[..offset].iter().chain(&dst[offset + len..]).all(|&b| b == 0xee));
    }
}

#[cfg(target_arch = "x86_64")]
#[test]
#[ignore = "benchmark"]
fn bench_ryzen_snapshot_jobs() {
    if !std::is_x86_feature_detected!("avx") {
        return;
    }
    const SEGMENT: usize = 1 << 20;
    let src = vec![0x5a_u8; 144 * SEGMENT];
    let mut dst = vec![0xa5_u8; src.len()];
    let from = src.as_ptr() as usize;
    let to = dst.as_mut_ptr() as usize;
    let ranges: Vec<_> = (0..src.len()).step_by(SEGMENT).map(|i| (from + i, to + i, SEGMENT)).collect();
    let mut samples = [Vec::new(), Vec::new()];
    for round in 0..12 {
        for mode in [round % 2, 1 - round % 2] {
            let copies = ranges.clone();
            let start = std::time::Instant::now();
            wide(copy_jobs(copies, mode == 1));
            if round > 0 {
                samples[mode].push(start.elapsed());
            }
            std::hint::black_box(&dst);
        }
    }
    assert_eq!(src, dst);
    for (label, mut times) in ["ordinary", "streaming"].into_iter().zip(samples) {
        times.sort_unstable();
        eprintln!("{label}: {:?} per 144 MiB batch (median)", times[times.len() / 2]);
    }
}

/// Waits awake `us` microseconds.
fn busy(us: u64) {
    let began = std::time::Instant::now();
    while (began.elapsed().as_micros() as u64) < us {
        std::hint::spin_loop();
    }
}

/// Serializes `wide_tests` that inspect or saturate global `WORKERS` scoped
/// slot capacity so parallel test threads do not interfere with assertions.
static SCOPED_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn assert_all_scoped_slots_clean() {
    let workers = super::workers();
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(200);
    loop {
        let q = workers.queue.lock().unwrap_or_else(|e| e.into_inner());
        let clean = q.scoped.iter().all(Option::is_none)
            && workers.scoped_ready.load(Ordering::Acquire) == 0
            && workers
                .scoped
                .iter()
                .all(|s| s.running.load(Ordering::Acquire) == 0 && s.children.load(Ordering::Acquire) == 0);
        if clean {
            return;
        }
        if std::time::Instant::now() >= deadline {
            assert!(q.scoped.iter().all(Option::is_none), "a scoped slot was leaked");
            assert_eq!(workers.scoped_ready.load(Ordering::Acquire), 0, "scoped_ready bit leaked");
            for (i, slot) in workers.scoped.iter().enumerate() {
                assert_eq!(slot.running.load(Ordering::Acquire), 0, "slot {i} running count leaked");
                assert_eq!(slot.children.load(Ordering::Acquire), 0, "slot {i} children mask leaked");
            }
        }
        drop(q);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

#[test]
fn wide_each_scoped_visits_every_index_once_and_handles_nesting() {
    let _guard = SCOPED_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for &(len, grain) in &[(0, 1), (1, 1), (7, 8), (64, 1), (1000, 8), (1003, 13)] {
        let hits: Vec<AtomicUsize> = (0..len).map(|_| AtomicUsize::new(0)).collect();
        super::wide_each_scoped(len, grain, &|lo, hi| {
            for slot in &hits[lo..hi] {
                slot.fetch_add(1, Ordering::Relaxed);
            }
        });
        for (i, slot) in hits.iter().enumerate() {
            assert_eq!(slot.load(Ordering::Relaxed), 1, "len={len} grain={grain} index={i}");
        }
    }
    // Nested call inside an active scoped batch must complete every index without deadlocking.
    let total = AtomicUsize::new(0);
    super::wide_each_scoped(32, 4, &|lo, hi| {
        super::wide_each_scoped(hi - lo, 2, &|a, b| {
            total.fetch_add(b - a, Ordering::Relaxed);
        });
    });
    assert_eq!(total.load(Ordering::Relaxed), 32);
    assert_all_scoped_slots_clean();
}

/// Proves that a nested `wide_each_scoped` (the `Batch::refresh_front_spans`
/// -> `Shadow::take_all` path) fans out across multiple threads via a
/// deterministic rendezvous rather than serializing inline.
#[test]
fn nested_wide_each_scoped_fans_out_in_parallel() {
    let _guard = SCOPED_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let gate = (std::sync::Mutex::new(0usize), std::sync::Condvar::new());
    let saw_parallel = std::sync::atomic::AtomicBool::new(false);
    let outer_hits: Vec<AtomicUsize> = (0..8).map(|_| AtomicUsize::new(0)).collect();
    let inner_hits: Vec<AtomicUsize> = (0..16).map(|_| AtomicUsize::new(0)).collect();
    super::wide_each_scoped(8, 1, &|lo, hi| {
        for i in lo..hi {
            outer_hits[i].fetch_add(1, Ordering::Relaxed);
            if i == 0 {
                super::wide_each_scoped(16, 1, &|a, b| {
                    for j in a..b {
                        inner_hits[j].fetch_add(1, Ordering::Relaxed);
                        let mut n = gate.0.lock().unwrap_or_else(|e| e.into_inner());
                        *n += 1;
                        if *n >= 2 {
                            saw_parallel.store(true, Ordering::Release);
                            gate.1.notify_all();
                        } else {
                            let (n, _) = gate
                                .1
                                .wait_timeout_while(n, std::time::Duration::from_secs(5), |c| *c < 2)
                                .unwrap_or_else(|e| e.into_inner());
                            if *n >= 2 {
                                saw_parallel.store(true, Ordering::Release);
                            }
                        }
                    }
                });
            }
        }
    });
    assert!(outer_hits.iter().all(|h| h.load(Ordering::Relaxed) == 1));
    assert!(inner_hits.iter().all(|h| h.load(Ordering::Relaxed) == 1));
    assert!(
        saw_parallel.load(Ordering::Acquire),
        "nested wide_each_scoped serialized instead of fanning out across helpers"
    );
    assert_all_scoped_slots_clean();
}

/// Waiting outer owners help their own nested descendants, but never steal
/// nested work belonging to an unrelated concurrent top-level caller.
#[test]
fn waiting_owner_steals_own_descendant_and_not_foreign_caller() {
    let _guard = SCOPED_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let owner_tid = std::thread::current().id();
    let helper_started = (std::sync::Mutex::new(false), std::sync::Condvar::new());
    let owner_helped = (std::sync::Mutex::new(false), std::sync::Condvar::new());
    let inner_chunks = super::wide_threads() + 4;
    let inner_hits = AtomicUsize::new(0);

    super::wide_each_scoped(2, 1, &|lo, hi| {
        for _ in lo..hi {
            if std::thread::current().id() == owner_tid {
                // Hold chunk 0 only until a helper enters chunk 1, then return
                // so `owner_tid` enters `SlotGuard` wait while the helper runs
                // the nested pass.
                let s = helper_started.0.lock().unwrap_or_else(|e| e.into_inner());
                let (s, _) = helper_started
                    .1
                    .wait_timeout_while(s, std::time::Duration::from_secs(5), |v| !*v)
                    .unwrap_or_else(|e| e.into_inner());
                assert!(*s, "timed out waiting for helper to claim second outer chunk");
            } else {
                *helper_started.0.lock().unwrap_or_else(|e| e.into_inner()) = true;
                helper_started.1.notify_all();
                super::wide_each_scoped(inner_chunks, 1, &|a, b| {
                    inner_hits.fetch_add(b - a, Ordering::Relaxed);
                    if std::thread::current().id() == owner_tid {
                        *owner_helped.0.lock().unwrap_or_else(|e| e.into_inner()) = true;
                        owner_helped.1.notify_all();
                    } else {
                        let h = owner_helped.0.lock().unwrap_or_else(|e| e.into_inner());
                        let _ = owner_helped
                            .1
                            .wait_timeout_while(h, std::time::Duration::from_secs(5), |v| !*v)
                            .unwrap_or_else(|e| e.into_inner());
                    }
                });
            }
        }
    });
    assert_eq!(inner_hits.load(Ordering::Relaxed), inner_chunks);
    assert!(
        *owner_helped.0.lock().unwrap_or_else(|e| e.into_inner()),
        "waiting outer owner did not steal its own nested descendant"
    );

    // Foreign isolation: a waiting top-level owner `t1` must never steal
    // nested work spawned by an unrelated concurrent caller `t2`.
    let t1_waiting = Arc::new((std::sync::Mutex::new(false), std::sync::Condvar::new()));
    let t2_done = Arc::new((std::sync::Mutex::new(false), std::sync::Condvar::new()));
    let t1_tid_box = Arc::new(std::sync::OnceLock::new());
    let t1_waiting_c = t1_waiting.clone();
    let t2_done_c = t2_done.clone();
    let t1_tid_c = t1_tid_box.clone();
    let t1 = std::thread::spawn(move || {
        let my_tid = std::thread::current().id();
        let _ = t1_tid_c.set(my_tid);
        super::wide_each_scoped(2, 1, &|lo, hi| {
            for _ in lo..hi {
                if std::thread::current().id() == my_tid {
                    let w = t1_waiting_c.0.lock().unwrap_or_else(|e| e.into_inner());
                    let _ = t1_waiting_c
                        .1
                        .wait_timeout_while(w, std::time::Duration::from_secs(5), |v| !*v)
                        .unwrap_or_else(|e| e.into_inner());
                } else {
                    *t1_waiting_c.0.lock().unwrap_or_else(|e| e.into_inner()) = true;
                    t1_waiting_c.1.notify_all();
                    let d = t2_done_c.0.lock().unwrap_or_else(|e| e.into_inner());
                    let _ = t2_done_c
                        .1
                        .wait_timeout_while(d, std::time::Duration::from_secs(5), |v| !*v)
                        .unwrap_or_else(|e| e.into_inner());
                }
            }
        });
    });
    {
        let w = t1_waiting.0.lock().unwrap_or_else(|e| e.into_inner());
        let (w, _) = t1_waiting
            .1
            .wait_timeout_while(w, std::time::Duration::from_secs(5), |v| !*v)
            .unwrap_or_else(|e| e.into_inner());
        assert!(*w, "t1 helper never entered");
    }
    let t1_tid = *t1_tid_box.get().expect("t1 set its thread id");
    let stolen_by_t1 = std::sync::atomic::AtomicBool::new(false);
    for _ in 0..8 {
        super::wide_each_scoped(4, 1, &|lo, hi| {
            for i in lo..hi {
                if i == 0 {
                    super::wide_each_scoped(16, 1, &|_, _| {
                        if std::thread::current().id() == t1_tid {
                            stolen_by_t1.store(true, Ordering::Release);
                        }
                        busy(50);
                    });
                }
            }
        });
    }
    *t2_done.0.lock().unwrap_or_else(|e| e.into_inner()) = true;
    t2_done.1.notify_all();
    t1.join().expect("t1 panicked");
    assert!(
        !stolen_by_t1.load(Ordering::Acquire),
        "waiting outer owner stole nested work from an unrelated top-level caller"
    );
    assert_all_scoped_slots_clean();
}

/// Deep nesting past `MAX_SCOPED`, concurrent top-level callers, and both
/// helper and owner panics must never deadlock, leak slots, or skip joining.
#[test]
fn nested_wide_each_scoped_handles_overflow_concurrency_and_panics() {
    let _guard = SCOPED_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());

    // 1. Nest linearly past `MAX_SCOPED` and verify overflow fallback runs.
    let saw_full = std::sync::atomic::AtomicBool::new(false);
    fn deep_chain(depth: usize, leaves: &AtomicUsize, saw_full: &std::sync::atomic::AtomicBool) {
        if depth == 0 {
            let q = super::workers().queue.lock().unwrap_or_else(|e| e.into_inner());
            if q.scoped.iter().all(Option::is_some) {
                saw_full.store(true, Ordering::Release);
            }
            leaves.fetch_add(1, Ordering::Relaxed);
            return;
        }
        super::wide_each_scoped(2, 1, &|lo, hi| {
            for i in lo..hi {
                if i == 0 {
                    deep_chain(depth - 1, leaves, saw_full);
                } else {
                    leaves.fetch_add(1, Ordering::Relaxed);
                }
            }
        });
    }
    let leaves = AtomicUsize::new(0);
    deep_chain(super::MAX_SCOPED + 4, &leaves, &saw_full);
    assert_eq!(leaves.load(Ordering::Relaxed), super::MAX_SCOPED + 5);
    assert!(saw_full.load(Ordering::Acquire), "deep_chain never saturated MAX_SCOPED slots");

    // 2-way branching to depth 6 (64 leaves) under slot contention.
    fn recurse(depth: usize, leaves: &AtomicUsize) {
        if depth == 0 {
            leaves.fetch_add(1, Ordering::Relaxed);
            return;
        }
        super::wide_each_scoped(2, 1, &|lo, hi| {
            for _ in lo..hi {
                recurse(depth - 1, leaves);
            }
        });
    }
    leaves.store(0, Ordering::Relaxed);
    recurse(6, &leaves);
    assert_eq!(leaves.load(Ordering::Relaxed), 1 << 6);

    // 2. Concurrent top-level callers with nested batches must not deadlock.
    let count = Arc::new(AtomicUsize::new(0));
    let mut threads = Vec::new();
    for _ in 0..4 {
        let count = count.clone();
        threads.push(std::thread::spawn(move || {
            for _ in 0..8 {
                super::wide_each_scoped(16, 2, &|lo, hi| {
                    super::wide_each_scoped(hi - lo, 1, &|a, b| {
                        count.fetch_add(b - a, Ordering::Relaxed);
                    });
                });
            }
        }));
    }
    for t in threads {
        t.join().expect("concurrent caller panicked");
    }
    assert_eq!(count.load(Ordering::Relaxed), 4 * 8 * 16);

    // 3a. Deterministic helper panic: owner returns cleanly and must observe
    // the helper's panic via `atomics.panicked` without leaking the slot.
    let owner_tid = std::thread::current().id();
    let helper_panicked = (std::sync::Mutex::new(false), std::sync::Condvar::new());
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        super::wide_each_scoped(2, 1, &|lo, hi| {
            for _ in lo..hi {
                if std::thread::current().id() == owner_tid {
                    let p = helper_panicked.0.lock().unwrap_or_else(|e| e.into_inner());
                    let (p, _) = helper_panicked
                        .1
                        .wait_timeout_while(p, std::time::Duration::from_secs(5), |v| !*v)
                        .unwrap_or_else(|e| e.into_inner());
                    assert!(*p, "helper never claimed second chunk");
                } else {
                    *helper_panicked.0.lock().unwrap_or_else(|e| e.into_inner()) = true;
                    helper_panicked.1.notify_all();
                    panic!("boom on helper thread");
                }
            }
        });
    }));
    assert!(res.is_err(), "helper panic was not propagated to owner");
    assert_all_scoped_slots_clean();

    // 3b. Deterministic owner panic with an active helper: `SlotGuard::drop`
    // must join the helper before unwinding and leave all slots clean.
    let helper_entered = (std::sync::Mutex::new(false), std::sync::Condvar::new());
    let helper_done = std::sync::atomic::AtomicBool::new(false);
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        super::wide_each_scoped(2, 1, &|lo, hi| {
            for _ in lo..hi {
                if std::thread::current().id() == owner_tid {
                    let e = helper_entered.0.lock().unwrap_or_else(|e| e.into_inner());
                    let (e, _) = helper_entered
                        .1
                        .wait_timeout_while(e, std::time::Duration::from_secs(5), |v| !*v)
                        .unwrap_or_else(|e| e.into_inner());
                    assert!(*e, "helper never claimed second chunk");
                    panic!("boom on owner thread");
                } else {
                    *helper_entered.0.lock().unwrap_or_else(|e| e.into_inner()) = true;
                    helper_entered.1.notify_all();
                    busy(500);
                    helper_done.store(true, Ordering::Release);
                }
            }
        });
    }));
    assert!(res.is_err(), "owner panic did not unwind");
    assert!(
        helper_done.load(Ordering::Acquire),
        "owner unwound before joining active helper"
    );
    assert_all_scoped_slots_clean();

    // 3c. Panic inside a nested batch unwinds cleanly without leaking slots.
    let res = std::panic::catch_unwind(|| {
        super::wide_each_scoped(8, 1, &|lo, hi| {
            for i in lo..hi {
                if i == 0 {
                    super::wide_each_scoped(8, 1, &|a, b| {
                        for j in a..b {
                            if j == 5 {
                                panic!("boom in nested scoped task");
                            }
                            busy(50);
                        }
                    });
                }
            }
        });
    });
    assert!(res.is_err());
    assert_all_scoped_slots_clean();
}

/// What a pass costs beyond its work (`WINBOX_PASSES_HOT`): passes of
/// as many pieces as there are threads, each 20 us of work, with 300 us
/// of the submitting thread's own work between them (as between a
/// submission's passes), as before (the helpers asleep between passes)
/// and with the helpers kept awake. Run with `cargo test --release -p
/// winbox-gpu -- --ignored --nocapture pass_overhead`.
#[test]
#[ignore = "benchmark"]
fn pass_overhead() {
    const WORK: u64 = 20;
    const PASSES: usize = 400;
    let pieces = super::wide_threads() + 1;
    // `WINBOX_BENCH_LOAD=n`: n threads busy beside, as the title's are.
    let load: usize = std::env::var("WINBOX_BENCH_LOAD").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let busy_threads: Vec<_> = (0..load)
        .map(|_| {
            let stop = stop.clone();
            std::thread::spawn(move || {
                let mut x = 0u64;
                while !stop.load(Ordering::Relaxed) {
                    for i in 0..10_000u64 {
                        x = std::hint::black_box(x.wrapping_mul(31).wrapping_add(i));
                    }
                }
            })
        })
        .collect();
    for (name, hot) in [("as before", 0), ("helpers hot", 2000)] {
        super::set_passes_hot(Some(hot));
        let _hot = super::hot();
        let mut took: Vec<f64> = Vec::with_capacity(PASSES);
        for _ in 0..PASSES {
            busy(300);
            let began = std::time::Instant::now();
            super::wide_each(pieces, |_| busy(WORK));
            took.push(began.elapsed().as_secs_f64() * 1e6 - WORK as f64);
        }
        took.sort_by(f64::total_cmp);
        let mean = took.iter().sum::<f64>() / PASSES as f64;
        println!(
            "{name} ({load} threads busy beside): {pieces} pieces of {WORK} us on {} threads and this one: beyond the work \
             {mean:.1} us a pass in the mean, median {:.1}, p90 {:.1}; for 24 passes {:.2} ms",
            super::wide_threads(),
            took[PASSES / 2],
            took[PASSES * 9 / 10],
            mean * 24.0 / 1000.0
        );
    }
    super::set_passes_hot(None);
    stop.store(true, Ordering::Relaxed);
    busy_threads.into_iter().for_each(|t| t.join().unwrap());
}

/// With the helpers kept awake ([`super::hot`]), every job still runs
/// once, and `wide` returns only when all have.
#[test]
fn hot_helpers_run_every_job() {
    super::set_passes_hot(Some(2000));
    let hot = super::hot();
    for n in [2usize, 3, 7, 40, 1000] {
        let done = Arc::new(AtomicUsize::new(0));
        let seen = done.clone();
        super::wide_each(n, move |_| {
            seen.fetch_add(1, Ordering::Relaxed);
        });
        assert_eq!(done.load(Ordering::Relaxed), n);
    }
    drop(hot);
    super::set_passes_hot(None);
}

/// Every job runs once, however many there are, and `wide` returns
/// only when all have.
#[test]
fn all_jobs_run_before_wide_returns() {
    for n in [0usize, 1, 2, 7, 300] {
        let ran = Arc::new(AtomicUsize::new(0));
        let jobs: Vec<Job> = (0..n)
            .map(|i| {
                let ran = ran.clone();
                Box::new(move || {
                    ran.fetch_add(i + 1, Ordering::Relaxed);
                }) as Job
            })
            .collect();
        wide(jobs);
        assert_eq!(ran.load(Ordering::Relaxed), n * (n + 1) / 2, "{n} jobs");
    }
}

/// Copies cut into jobs copy every byte once: long ones, short ones
/// and empty ones.
#[test]
fn copies_cut_into_jobs_copy_the_same_bytes() {
    let len = 3 * WIDE_JOB + 12345;
    let src: Vec<u8> = (0..len).map(|i| (i * 31 + i / 977) as u8).collect();
    let mut dst = vec![0u8; len];
    let (s, d) = (src.as_ptr() as usize, dst.as_mut_ptr() as usize);
    // Ranges of the buffer, each to the same offsets of the other.
    let cuts = [0, 1, 1, 4096, 70_000, WIDE_JOB + 3, 2 * WIDE_JOB + 3, 2 * WIDE_JOB + 9, len];
    let copies: Vec<(usize, usize, usize)> = cuts.windows(2).map(|w| (s + w[0], d + w[0], w[1] - w[0])).collect();
    let jobs = copy_jobs(copies, false);
    assert!(jobs.len() >= 3);
    wide(jobs);
    assert!(src == dst);
}

/// The pieces found on several threads are the ones a walk piece by
/// piece finds, for copies that start anywhere in a 64 KiB piece of
/// title memory and ranges that start and end anywhere.
#[test]
fn pieces_found_wide_are_those_found_one_by_one() {
    let len = 5 * WIDE_JOB / 2 + 777;
    let old: Vec<u8> = (0..len).map(|i| (i * 7 + i / 513) as u8).collect();
    let mut now = old.clone();
    // Changes: single bytes at piece edges, a run across two pieces,
    // the last byte, and nothing in between.
    for at in [0usize, 1, PIECE - 1, PIECE, 3 * PIECE + 5, WIDE_JOB - 1, WIDE_JOB, WIDE_JOB + PIECE / 2, 2 * WIDE_JOB + 9, len - 1] {
        now[at] ^= 0x5a;
    }
    for byte in &mut now[9 * PIECE - 40..9 * PIECE + 40] {
        *byte ^= 0x01;
    }
    let (data, before) = (now.as_ptr() as usize, old.as_ptr() as usize);
    let mut scans = Vec::new();
    let mut wanted = Vec::new();
    for start in [0usize, 4096, PIECE - 16, 0xd_b790_df00] {
        for (from, to) in [(0, len), (0, 1), (1, 2), (PIECE - 1, PIECE + 1), (3 * PIECE, 3 * PIECE), (12345, len - 1), (WIDE_JOB - 3, 2 * WIDE_JOB + 10)] {
            scans.push((data, before, start, from, to));
            let mut pieces = Vec::new();
            let mut at = from;
            while at < to {
                let n = (PIECE - (start + at) % PIECE).min(to - at);
                if now[at..at + n] != old[at..at + n] {
                    pieces.push((at, n));
                }
                at += n;
            }
            wanted.push(pieces);
        }
    }
    // A scan of nothing (a range whose snapshot is gone).
    scans.push((0, 0, 0, 0, 0));
    wanted.push(Vec::new());
    assert_eq!(find_pieces(scans), wanted);
}
