use super::*;

impl Host {
    /// Whether the host runs mesh shaders at shader model 6.6 (translated
    /// mesh shaders need both); logged once.
    pub(crate) fn mesh_shaders(&self) -> bool {
        static MESH: OnceLock<bool> = OnceLock::new();
        *MESH.get_or_init(|| {
            let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS7::default();
            let mut model = D3D12_FEATURE_DATA_SHADER_MODEL {
                HighestShaderModel: D3D_SHADER_MODEL_6_6,
            };
            // SAFETY: each query writes its own structure of the given size.
            let ok = unsafe {
                self.device
                    .CheckFeatureSupport(
                        D3D12_FEATURE_D3D12_OPTIONS7,
                        (&raw mut options).cast(),
                        size_of_val(&options) as u32,
                    )
                    .is_ok()
                    && self
                        .device
                        .CheckFeatureSupport(
                            D3D12_FEATURE_SHADER_MODEL,
                            (&raw mut model).cast(),
                            size_of_val(&model) as u32,
                        )
                        .is_ok()
            };
            let mesh = ok
                && options.MeshShaderTier != D3D12_MESH_SHADER_TIER_NOT_SUPPORTED
                && model.HighestShaderModel.0 >= D3D_SHADER_MODEL_6_6.0;
            tracing::info!(mesh, "host mesh shader support");
            mesh
        })
    }

    /// Whether the host GPU supports the depth bounds test; logged once.
    pub(crate) fn depth_bounds(&self) -> bool {
        static BOUNDS: OnceLock<bool> = OnceLock::new();
        *BOUNDS.get_or_init(|| {
            let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS2::default();
            // SAFETY: writes `options` of the given size.
            let ok = unsafe {
                self.device
                    .CheckFeatureSupport(
                        D3D12_FEATURE_D3D12_OPTIONS2,
                        (&raw mut options).cast(),
                        size_of_val(&options) as u32,
                    )
                    .is_ok()
            };
            let supported = ok && options.DepthBoundsTestSupported.as_bool();
            tracing::info!(supported, "host depth bounds support");
            supported
        })
    }

    /// A new list, open for recording.
    pub(crate) fn new_list(&self) -> windows::core::Result<HostList> {
        #[cfg(feature = "diagnostics")]
        let started = std::time::Instant::now();
        #[cfg(feature = "diagnostics")]
        let before = private_bytes();
        let list = self.make_list();
        LISTS[0].fetch_add(1, Ordering::Relaxed);
        // (May shrink while a list is made, on another thread's account:
        // added as it is, the sum is what counts.)
        #[cfg(feature = "diagnostics")]
        LISTS[2].fetch_add(private_bytes().wrapping_sub(before), Ordering::Relaxed);
        #[cfg(feature = "diagnostics")]
        {
            use crate::copystat::{C, add};
            add(C::HostLists, 1);
            add(C::HostListNs, started.elapsed().as_nanos() as u64);
        }
        list
    }

    /// An allocator and a closed list for a prelude.
    pub(super) fn make_prelude(&self) -> Option<Prelude> {
        // SAFETY: plain object creation.
        let made: windows::core::Result<Prelude> = unsafe {
            (|| {
                let allocator: ID3D12CommandAllocator =
                    self.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
                let list: ID3D12GraphicsCommandList =
                    self.device
                        .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)?;
                list.Close()?;
                Ok((allocator, list))
            })()
        };
        LISTS[1].fetch_add(1, Ordering::Relaxed);
        match made {
            Ok(prelude) => {
                PRELUDES_ALIVE.fetch_add(1, Ordering::Relaxed);
                Some(prelude)
            }
            Err(e) => {
                tracing::warn!(error = %e, "no host list for a prelude");
                None
            }
        }
    }

    pub(super) fn make_list(&self) -> windows::core::Result<HostList> {
        // SAFETY: plain object creation.
        unsafe {
            let allocator: ID3D12CommandAllocator = self
                .device
                .CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
            let list: ID3D12GraphicsCommandList = self.device.CreateCommandList(
                0,
                D3D12_COMMAND_LIST_TYPE_DIRECT,
                &allocator,
                None,
            )?;
            let prelude = Mutex::new(None);
            if !lazy_prelude() {
                *prelude.lock().unwrap_or_else(|e| e.into_inner()) = self.make_prelude().map(|p| (p, now_ms()));
            }
            #[cfg(feature = "diagnostics")]
            let notes = std::sync::Arc::<Mutex<Vec<Note>>>::default();
            let pipelines = std::sync::Arc::<Mutex<std::collections::BTreeSet<String>>>::default();
            #[cfg(feature = "diagnostics")]
            let indirects = indirects::Shared::default();
            #[cfg(feature = "diagnostics")]
            if dred_on() || dred_light() {
                static NUMBER: AtomicU32 = AtomicU32::new(0);
                let number = NUMBER.fetch_add(1, Ordering::Relaxed);
                name(&list, || format!("winbox host list {number}"));
                let mut all = LIST_NOTES.lock().unwrap_or_else(|e| e.into_inner());
                if number.is_multiple_of(256) {
                    all.retain(|_, l| l.0.strong_count() > 0);
                }
                all.insert(
                    number,
                    (
                        std::sync::Arc::downgrade(&notes),
                        std::sync::Arc::downgrade(&pipelines),
                        std::sync::Arc::downgrade(&indirects),
                    ),
                );
            }
            // The list is open and empty: its run is timed from here.
            let meter = crate::cardmeter::begin(&list, crate::cardmeter::Kind::Lists).raw();
            Ok(HostList {
                allocator: Mutex::new((allocator, now_ms())),
                list7: list.cast::<ID3D12GraphicsCommandList7>().ok(),
                list,
                deferred: Mutex::default(),
                scratch: Mutex::default(),
                shared_scratch: Mutex::new(Scratch::shared()),
                states: Mutex::default(),
                twins: Mutex::default(),
                alias_tracker: Mutex::new(
                    crate::alias_rt::ListAliasTracker::new(crate::alias_rt::strict())
                        .with_reads(crate::alias_rt::strict() || crate::alias_rt::check() != 0),
                ),
                activations: Mutex::default(),
                has_prelude_uploads: std::sync::atomic::AtomicBool::new(false),
                has_twins: std::sync::atomic::AtomicBool::new(false),
                prelude,
                pipelines,
                #[cfg(feature = "diagnostics")]
                indirects,
                budget: OnceLock::new(),
                card_budget: OnceLock::new(),
                queries: Mutex::default(),
                query_readback: OnceLock::new(),
                indirect_args: Mutex::default(),
                batch_args: Mutex::default(),
                coming: Mutex::default(),
                epoch: std::sync::atomic::AtomicU64::new(next_epoch()),
                title_calls: std::sync::atomic::AtomicU64::new(0),
                indirect_run: Mutex::default(),
                holding: std::sync::atomic::AtomicBool::new(false),
                has_placed: std::sync::atomic::AtomicBool::new(false),
                upscale: std::sync::atomic::AtomicU64::new(0),
                hudless: std::sync::atomic::AtomicU64::new(0),
                left_open: [const { std::sync::atomic::AtomicU64::new(0) }; 2],
                mesh_bound: std::sync::atomic::AtomicBool::new(false),
                rests: std::sync::atomic::AtomicU64::new(0),
                _alive: Counted::new(),
                meter: AtomicU32::new(meter),
                pipeline_meter: AtomicU32::new(u32::MAX),
                pipeline_cmds: AtomicU32::new(0),
                #[cfg(feature = "diagnostics")]
                notes,
                #[cfg(feature = "diagnostics")]
                stamps: OnceLock::new(),
            })
        }
    }

    /// The card's clock ([`CARD_CLOCK_US`]), made at the first send.
    pub(super) fn card_clock(&self) -> Option<&'static CardClock> {
        static CLOCK: OnceLock<Option<CardClock>> = OnceLock::new();
        static WATCH: std::sync::Once = std::sync::Once::new();
        let clock = CLOCK
            .get_or_init(|| {
                // SAFETY: a plain fence on our device.
                let fence = unsafe { self.device.CreateFence::<ID3D12Fence>(0, D3D12_FENCE_FLAG_NONE) }.ok()?;
                Some(CardClock {
                    fence,
                    state: Mutex::new((0, None)),
                    sent: std::sync::Condvar::new(),
                })
            })
            .as_ref()?;
        WATCH.call_once(|| {
            if let Err(e) = std::thread::Builder::new().name("winbox-card-clock".into()).spawn(move || card_clock_watch(clock)) {
                tracing::warn!(error = %e, "no thread for the card's clock: the frame line's idle times stay 0");
            }
        });
        Some(clock)
    }

    /// Lists of ours just went to the queue: the clock's signal goes
    /// behind them, and an idle stretch of the card, if one was under way,
    /// ends here ([`CARD_CLOCK_US`]).
    pub(super) fn card_sent(&self) {
        let Some(clock) = self.card_clock() else {
            return;
        };
        let mut state = clock.state.lock().unwrap_or_else(|e| e.into_inner());
        // Invalidate an older observation even if the new signal fails. The watcher can
        // only open the next gap after observing this value with no later send.
        state.0 += 1;
        let target = state.0;
        // SAFETY: our queue and the clock's fence.
        let _ = unsafe { self.queue.Signal(&clock.fence, target) };
        if let Some((since, worked_then)) = state.1.take() {
            if crate::bench::on() {
                IDLE_SINCE_US.store(0, Ordering::Relaxed);
            }
            gaps::change(gaps::Change::Empty(false));
            crate::timeline::point("queue empty interval ends", target);
            CARD_CLOCK_US[0].fetch_add(since.elapsed().as_micros() as u64, Ordering::Relaxed);
            CARD_CLOCK_US[1].fetch_add(worked().saturating_sub(worked_then), Ordering::Relaxed);
        }
        drop(state);
        clock.sent.notify_one();
    }

    /// Whether the host has what copies in the card's memory need (three
    /// lists and the compare); made aside ([`made_aside`]) at the first ask.
    /// A copy goes to the card's memory only if it has: a buffer made before
    /// then keeps its copy in the PC's memory.
    pub(crate) fn card_ready(&self) -> bool {
        static READY: OnceLock<Option<()>> = OnceLock::new();
        static ASKED: std::sync::Once = std::sync::Once::new();
        made_aside(&READY, &ASKED, "winbox-card-compare", || match host()?.make_card_work() {
            Ok((shared, work)) => {
                let _ = CARD_SHARED.set(shared);
                *CARD_WORK.lock().unwrap_or_else(|e| e.into_inner()) = Some(work);
                Some(())
            }
            Err(e) => {
                tracing::warn!(error = %e, "no host copies in the card's memory: the compare could not be made");
                None
            }
        })
        .is_some()
    }

    pub(super) fn make_card_work(&self) -> windows::core::Result<(CardShared, CardWork)> {
        // The system's compiler, then DXC (Wine's builtin refuses it).
        let code = crate::hlsl::compile_for("card compare", CARD_COMPARE, "main", "cs_5_1")?;
        let batch_code = crate::hlsl::compile_for("card compare batch", CARD_COMPARE_BATCH, "main", "cs_5_1")?;
        let list = || self.make_prelude().ok_or_else(windows::core::Error::empty);
        // A megabyte of results: 262,144 pieces, 16 GB of declared ranges
        // in one submission. Twice that for `[piece, out_at_bytes]` batch jobs.
        const RESULTS: u64 = 1 << 20;
        const JOBS: u64 = RESULTS * 2;
        let (differs, data) = self.shared_buffer(RESULTS).ok_or_else(windows::core::Error::empty)?;
        name(&differs, || "card compare results".into());
        let (jobs, jobs_data) = self.upload_buffer_own(JOBS).ok_or_else(windows::core::Error::empty)?;
        name(&jobs, || "card compare batch jobs".into());
        // (Bound for every single pass, as the root signature has it, with or
        // without the capture.)
        let slots_bytes = RESULTS + u64::from(CAPTURE_COUNTERS) * 4;
        let (slots, slots_data) = self.shared_buffer(slots_bytes).ok_or_else(windows::core::Error::empty)?;
        name(&slots, || "card compare capture slots".into());
        let capture = land_capture()
            .then(|| {
                let bytes = land_capture_bytes() / CAPTURE_SLOT * CAPTURE_SLOT;
                let made = self.shared_buffer(bytes);
                if made.is_none() {
                    tracing::warn!(bytes, "no memory for the compare's capture (WINBOX_LAND_CAPTURE): pieces are fetched as before");
                }
                made.map(|(buffer, data)| {
                    name(&buffer, || "card compare capture".into());
                    (buffer, data as usize, bytes)
                })
            })
            .flatten();
        // SAFETY: the blobs' own bytes; each root signature is inside its
        // shader.
        unsafe {
            let bytes = code.as_slice();
            let root: ID3D12RootSignature = self.device.CreateRootSignature(0, bytes)?;
            let pso: ID3D12PipelineState = self.device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                CS: D3D12_SHADER_BYTECODE {
                    pShaderBytecode: bytes.as_ptr().cast(),
                    BytecodeLength: bytes.len(),
                },
                ..Default::default()
            })?;
            let batch_bytes = batch_code.as_slice();
            let batch_root: ID3D12RootSignature = self.device.CreateRootSignature(0, batch_bytes)?;
            let batch_pso: ID3D12PipelineState = self.device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&batch_root),
                CS: D3D12_SHADER_BYTECODE {
                    pShaderBytecode: batch_bytes.as_ptr().cast(),
                    BytecodeLength: batch_bytes.len(),
                },
                ..Default::default()
            })?;
            #[cfg(feature = "diagnostics")]
            name(&pso, || crate::replay::play::COMPARE.into());
            #[cfg(feature = "diagnostics")]
            name(&batch_pso, || crate::replay::play::COMPARE_BATCH.into());
            Ok((
                CardShared {
                    root,
                    pso,
                    batch_root,
                    batch_pso,
                    jobs: (jobs, jobs_data as usize, JOBS),
                    differs: (differs, data as usize, RESULTS),
                    slots: (slots, slots_data as usize, slots_bytes),
                    capture,
                },
                CardWork {
                    sync: vec![list()?],
                    check: vec![list()?],
                    fetch: list()?,
                    fetched: None,
                    fetched_large_at: 0,
                    jobs_taken: 0,
                    taken: 0,
                    out: 0,
                    ring: CaptureRing::default(),
                    counter: 0,
                },
            ))
        }
    }

    /// Before a submission's lists run, for copies in the card's memory
    /// ([`crate::shadow::cards`]): what changed on their CPU side since
    /// the last submission goes to their card side (a list of ours, run
    /// now; the submission's lists follow it on the queue), and the ranges
    /// this submission's shaders may write get a compare to run after its
    /// lists. `None` if there is nothing to do.
    ///
    /// `flown`: the submission is sent ahead with [`relay`]. Its compare
    /// then stores the hashes it makes (see [`flagged_pieces`] and
    /// `relay`).
    /// `picked`: ranges that may be written too, and ranges to look at
    /// (`crate::picked`).
    pub(super) fn card_before(&self, declared: &[Declared], picked: &crate::picked::Ranges, flown: bool) -> Option<CardPlan> {
        if !crate::shadow::cards() {
            return None;
        }
        // With the relay: the order of the queue is held from here until
        // what is taken is on the queue, and the taking is numbered.
        let mut order = relay().then(|| QUEUE_ORDER.lock().unwrap_or_else(|e| e.into_inner()));
        let card_declared = if crate::picked::lands() && !picked.written.is_empty() {
            let owned: Vec<Declared> = declared.iter().filter(|(shadow, _)| shadow.carded()).cloned().collect();
            CardDeclared::Owned(crate::picked::with(owned, &picked.written))
        } else {
            CardDeclared::Borrowed(declared)
        };
        let looked = CardLooked::Borrowed(&picked.looked);
        let take = self.card_take_prepared(card_declared, looked, order.as_deref_mut())?;
        self.card_record(take, order, flown)
    }

    /// [`Host::card_before`]'s first half: what changed on the copies' CPU
    /// sides is taken, numbered with `order` (the order of the queue, which
    /// the caller holds), with its bytes as they are now ([`send`]); copies
    /// declared for the first time get the buffers of their hashes.
    pub(super) fn card_take(&self, declared: &[Declared], picked: &crate::picked::Ranges, order: Option<&mut u64>) -> Option<CardTake<'static>> {
        if !crate::shadow::cards() {
            return None;
        }
        // The ranges this submission's shaders may write, per copy.
        let owned: Vec<Declared> = declared.iter().filter(|(shadow, _)| shadow.carded()).cloned().collect();
        let owned = if crate::picked::lands() && !picked.written.is_empty() {
            crate::picked::with(owned, &picked.written)
        } else {
            owned
        };
        let card_declared = CardDeclared::Owned(owned);
        // (Of a copy with a declared range here, that says it.)
        let looked = if picked.looked.is_empty() {
            CardLooked::Owned(Vec::new())
        } else {
            CardLooked::Owned(
                CardLooked::Borrowed(&picked.looked).iter(&card_declared).cloned().collect(),
            )
        };
        self.card_take_prepared(card_declared, looked, order)
    }

    pub(super) fn card_take_prepared<'a>(
        &self,
        declared: CardDeclared<'a>,
        looked: CardLooked<'a>,
        order: Option<&mut u64>,
    ) -> Option<CardTake<'a>> {
        use std::sync::Arc;
        let sent_as = match order {
            Some(order) => {
                *order += 1;
                *order
            }
            None => 0,
        };
        let gathering = crate::timeline::span("copies in the card's memory: what changed");
        let (mut dirty, pages) = crate::shadow::card_dirty(sent_as);
        gathering.end();
        if declared.is_empty() && dirty.is_empty() && looked.is_empty(&declared) {
            return None;
        }
        // (Not under CARD_WORK's lock, which the thread that sends holds while
        // it records: the work is made once, before any copy is the card's.)
        if !self.card_ready() {
            return None;
        }
        // A copy whose shader writes are declared for the first time gets
        // its bytes from before, whole.
        let mut whole: Vec<Arc<crate::shadow::Shadow>> = Vec::new();
        for shadow in declared.iter().map(|d| &d.0).chain(looked.iter(&declared).map(|l| &l.0)) {
            if shadow.card_make_before(|size| {
                let bytes = crate::shadow::card_hash_bytes(size);
                // `WINBOX_PACK_SMALL`: a slot of a shared buffer, which the
                // hashing and the compare reach only as an unordered-access
                // root view at the slot's address (`crate::pack`).
                if crate::pack::on()
                    && let Some(slot) = crate::pack::BEFORE.take(self, bytes)
                {
                    return Some(crate::shadow::BeforeSide::Packed(slot));
                }
                let before = self.uav_buffer(bytes)?;
                name(&before, || "title buffer on the card, hashes of its pieces".into());
                crate::cardledger::retag(&before, crate::cardledger::Kind::BeforeTwin);
                Some(crate::shadow::BeforeSide::Own(before))
            }) {
                whole.push(shadow.clone());
                if !dirty.iter().any(|(s, _)| Arc::ptr_eq(s, shadow)) {
                    dirty.push((shadow.clone(), Arc::new(Vec::new())));
                }
            }
        }
        // The bytes as they are now, whatever later submissions put there.
        let taking = crate::timeline::span("copies in the card's memory: taken");
        let own = if send::own() { send::take(self, &dirty) } else { None };
        taking.end();
        // What the take saw of the copies' hashes ([`split2`], case 4).
        let befores = (split2::on() || split2::check()).then(|| {
            let mut had: Vec<usize> = dirty
                .iter()
                .map(|(s, _)| s)
                .chain(declared.iter().map(|d| &d.0))
                .chain(looked.iter(&declared).map(|l| &l.0))
                .filter(|s| s.card_has_before())
                .map(|s| Arc::as_ptr(s) as usize)
                .collect();
            had.sort_unstable();
            had.dedup();
            had
        });
        let (sealed, sides) = if split2::check() {
            match &own {
                Some(own) => (own.seal(), None),
                None => {
                    let mut sides = Vec::new();
                    for (i, (shadow, ranges)) in dirty.iter().enumerate() {
                        for &(a, b) in ranges.iter() {
                            let mut bytes = vec![0u8; b - a];
                            // SAFETY: the range lies inside the copy; `bytes` has room.
                            unsafe { shadow.read_side(a, bytes.as_mut_ptr(), b - a) };
                            sides.push((i, a, bytes));
                        }
                    }
                    (None, Some(sides))
                }
            }
        } else {
            (None, None)
        };
        Some(CardTake {
            declared,
            looked,
            sent_as,
            dirty,
            whole,
            own,
            pages,
            befores,
            sealed,
            sides,
        })
    }

    /// [`Host::card_before`]'s second half: the list that sends what was
    /// taken goes to the queue (`order`, if held, is let go once it is
    /// there), and the compare of the declared ranges is recorded.
    pub(super) fn card_record(&self, take: CardTake<'_>, order: Option<std::sync::MutexGuard<'_, u64>>, flown: bool) -> Option<CardPlan> {
        use std::sync::Arc;
        let CardTake {
            declared,
            looked,
            sent_as,
            dirty,
            whole,
            own,
            pages,
            befores,
            sealed,
            sides,
        } = take;
        // Whether a copy's hashes are there for this record: with mode 2 as
        // the take saw them, whatever a later take made since ([`split2`],
        // case 4); else as they are now, as before (the check counts where
        // the two differ).
        let had = |shadow: &crate::shadow::Shadow| -> bool {
            let now = shadow.card_has_before();
            let Some(befores) = &befores else {
                return now;
            };
            let then = befores.binary_search(&(std::ptr::from_ref(shadow) as usize)).is_ok();
            if now != then {
                split2::add(split2::stat::BEFORES_LATE, 1);
            }
            if split2::on() { then && now } else { now }
        };
        let shared = CARD_SHARED.get()?;
        let mut used: Vec<(bool, Prelude)> = Vec::new();
        let mut looks = None;
        let mut upload_slot = None;
        // Whether this plan is counted out yet (`take_card_jobs`).
        let mut out_counted = false;
        let mut fallback_uploads = Vec::new();
        if !dirty.is_empty() {
            let sync = CARD_WORK
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_mut()
                .and_then(|w| w.sync.pop())
                .or_else(|| self.make_prelude());
            let Some(sync) = sync else {
                fail(format_args!("no host list to bring host copies in the card's memory up to date"));
            };
            let _recording = crate::timeline::span("copies in the card's memory: the list");
            let (allocator, list) = &sync;
            // SAFETY: the list's last run finished (it ran ahead of a
            // submission that was waited for, and came back after that);
            // live buffers, and the ranges lie in them.
            let recorded = unsafe {
                (|| -> windows::core::Result<()> {
                    allocator.Reset()?;
                    list.Reset(allocator, None)?;
                    let timed = crate::cardmeter::begin(list, crate::cardmeter::Kind::Sync);
                    if upcheck::on() {
                        looks = upcheck::record(self, list, &dirty);
                    }
                    // Every copy first, then one barrier call, then every
                    // pass: a wait between each copy and its pass had the
                    // card do them one after the other.
                    let mut sent = Vec::new();
                    let mut transitioned = Vec::new();
                    if let Some(own) = &own {
                        // Only the private snapshot is immutable for the entire
                        // asynchronous transfer. Keep shared staging on DIRECT.
                        if upq::on() && looks.is_none() {
                            let (source, used) = own.source();
                            if upq::wants(used) {
                                upload_slot = upq::send(self, &self.queue, source, used);
                                if upload_slot.is_none() && used != 0 {
                                    upq::fallback();
                                }
                            }
                        }
                        own.record(self, list, &dirty, |shadow| looks.as_ref().is_some_and(|l| l.hold(shadow)),
                            upload_slot.as_ref().and_then(upq::Slot::bounce), |shadow| had(shadow));
                    }
                    for (dirty_at, (shadow, ranges)) in dirty.iter().enumerate() {
                        let Some((staging, before, _)) = shadow.card_sides() else {
                            continue;
                        };
                        let before = before.filter(|_| had(shadow));
                        if own.is_none() && !ranges.is_empty() {
                            if let Some(staging) = staging {
                                for &(a, b) in ranges.iter() {
                                    list.CopyBufferRegion(&shadow.buffer, a as u64, staging, a as u64, (b - a) as u64);
                                }
                            } else {
                                self.snapshot_private_ranges(list, &shadow.buffer, |a, to, n| {
                                    // (In this unsafe block: the range lies inside the copy; `to` has room.)
                                    shadow.read_side(a, to, n);
                                    // `WINBOX_SPLIT_CHECK`: what is read now against the take's ([`split2`], case 2).
                                    if let Some(sides) = &sides {
                                        let now = std::slice::from_raw_parts(to.cast_const(), n);
                                        split2::side_check(sides, dirty_at, shadow.span().0 as usize, a, now, sent_as);
                                    }
                                }, ranges, &mut fallback_uploads);
                            }
                        }
                        let bytes: u64 = ranges.iter().map(|&(a, b)| (b - a) as u64).sum();
                        crate::shadow::CARD_STATS[0].fetch_add(bytes, Ordering::Relaxed);
                        crate::shadow::CARD_STATS[1].fetch_add(ranges.len() as u64, Ordering::Relaxed);
                        #[cfg(feature = "diagnostics")]
                        traffic::moved(traffic::UP, shadow.span(), ranges.iter().copied());
                        if own.is_none() && before.is_some() && !ranges.is_empty() {
                            let raw = shadow.buffer.as_raw();
                            if !transitioned.contains(&raw) {
                                transitioned.push(raw);
                                sent.push(transition(
                                    &shadow.buffer,
                                    D3D12_RESOURCE_STATE_COPY_DEST,
                                    D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
                                ));
                            }
                        }
                    }
                    // `WINBOX_PAGE_BUFFERS=4`: hot tiles filled from their tiles in the PC's memory
                    // (moved whole, or what the CPU wrote since the last send). The tiles' mappings
                    // go to the queue ahead of this list (`pages_map` below).
                    for (shadow, plan) in &pages {
                        for copy in &plan.hot_copies {
                            list.CopyBufferRegion(&shadow.buffer, copy.dst, &copy.src, copy.src_offset, copy.len);
                        }
                    }
                    if !sent.is_empty() {
                        crate::barstat::rb(list, &sent);
                    }
                    let mut bound_batch: Option<bool> = None;
                    let batch_enabled = card_batch();
                    let differs_gpu = shared.differs.0.GetGPUVirtualAddress();
                    let jobs_gpu = shared.jobs.0.GetGPUVirtualAddress();
                    let jobs_cap = (shared.jobs.2 / 8) as u32;
                    for (shadow, ranges) in &dirty {
                        let (Some(before_gpu), size) = (shadow.card_before_gpu().filter(|_| had(shadow)), shadow.card_hash_size()) else {
                            continue;
                        };
                        // No twin (it cost the card the copy's size again,
                        // 399 MB in run 75): `before` holds a 128-bit hash
                        // of each 64 KiB piece. The pieces just sent up are
                        // hashed again, all of them the first time; the
                        // compare after the lists hashes the declared
                        // pieces and flags those whose hash is another.
                        let joins = rehash_runs() || own.is_some();
                        let is_whole = whole.iter().any(|s| Arc::ptr_eq(s, shadow));
                        let runs: Vec<crate::shadow::CardSpan> = if is_whole {
                            vec![shadow.card_run(0, usize::MAX)]
                        } else if joins {
                            // (The same pieces in fewer passes, `rehash_runs`: a
                            // bitset of the pieces the ranges touch.)
                            shadow.card_piece_runs(ranges)
                        } else {
                            ranges.iter().map(|&(a, b)| shadow.card_run(a, b)).collect()
                        };
                        // Pending pieces keep their hashes (`lazy`).
                        let runs = if lazy::on(shadow) && !is_whole { lazy::hold_back(shadow, runs) } else { runs };
                        if runs.is_empty() {
                            continue;
                        }
                        let total_pieces_u64: u64 = runs.iter().map(|r| u64::from(r.pieces)).sum();
                        if total_pieces_u64 == 0 {
                            continue;
                        }
                        CARD_PASSES[1].fetch_add(total_pieces_u64, Ordering::Relaxed);
                        let batch_pieces = (batch_enabled && runs.len() > 1)
                            .then(|| u32::try_from(total_pieces_u64).ok())
                            .flatten()
                            .and_then(|t| Some((t, take_card_jobs(t, jobs_cap, &mut out_counted)?)));
                        if let Some((total_pieces, first_job)) = batch_pieces {
                            if bound_batch != Some(true) {
                                list.SetComputeRootSignature(&shared.batch_root);
                                list.SetPipelineState(&shared.batch_pso);
                                list.SetComputeRootShaderResourceView(2, jobs_gpu);
                                list.SetComputeRootUnorderedAccessView(4, differs_gpu);
                                bound_batch = Some(true);
                            }
                            list.SetComputeRootShaderResourceView(1, shadow.buffer_gpu());
                            list.SetComputeRootUnorderedAccessView(3, before_gpu);
                            let mut out = (shared.jobs.1 as *mut [u32; 2]).add(first_job as usize);
                            for run in &runs {
                                for p in 0..run.pieces {
                                    out.write([run.first + p, 0]);
                                    out = out.add(1);
                                }
                            }
                            let dispatches = card_batch_pass(list, runs[0].skew, size as u32, first_job, total_pieces, 0);
                            CARD_PASSES[0].fetch_add(dispatches, Ordering::Relaxed);
                        } else {
                            if bound_batch != Some(false) {
                                list.SetComputeRootSignature(&shared.root);
                                list.SetPipelineState(&shared.pso);
                                list.SetComputeRootUnorderedAccessView(3, differs_gpu);
                                shared.bind_capture(list);
                                bound_batch = Some(false);
                            }
                            list.SetComputeRootShaderResourceView(1, shadow.buffer_gpu());
                            list.SetComputeRootUnorderedAccessView(2, before_gpu);
                            CARD_PASSES[0].fetch_add(runs.len() as u64, Ordering::Relaxed);
                            for run in runs {
                                card_pass(list, &run, size as u32, 0, 0, [0; 3]);
                            }
                        }
                    }
                    crate::cardmeter::end(list, timed);
                    list.Close()?;
                    if let Some(own) = &own {
                        own.copied();
                        // `WINBOX_SPLIT_CHECK`: the sends as the card gets them, against the take's.
                        if let Some(sealed) = &sealed {
                            split2::add(split2::stat::CHECKED, 1);
                            if let Some((at, n)) = own.changed_since(sealed, &dirty) {
                                split2::mismatch(split2::stat::MISMATCH_SENDS, || match at {
                                    Some((i, offset)) => format!(
                                        "{n} bytes sent up (take {sent_as}) changed after the take; the first to the copy at {:#x}, title address {:#x}",
                                        dirty[i].0.span().0,
                                        dirty[i].0.span().0 as usize + offset
                                    ),
                                    None => format!("{n} bytes sent up (take {sent_as}) changed after the take"),
                                });
                            }
                        }
                    }
                    before_send(&self.queue);
                    // `WINBOX_PAGE_BUFFERS`: the tiles this send writes for the first time get
                    // memory, on the queue ahead of the list that fills them whole.
                    for (shadow, plan) in &pages {
                        shadow.pages_map(&self.queue, &self.device, plan);
                    }
                    self.queue.ExecuteCommandLists(&[Some(list.cast()?)]);
                    Ok(())
                })()
            };
            if let Err(e) = recorded {
                fail(format_args!("host copies in the card's memory could not be brought up to date ({e})"));
            }
            used.push((false, sync));
        }
        drop(order);
        let mut plan = CardPlan {
            ranges: Vec::new(),
            check: None,
            _synced: dirty.into_iter().map(|(shadow, _)| shadow).collect(),
            lists: used,
            sent_as,
            looks,
            sends: own.map(send::Own::memory),
            _fallback_uploads: fallback_uploads,
            upload_slot,
            capture: None,
        };
        // Each byte once, as the copy-back joins the declared ranges. Prepare
        // the merged spans outside `CARD_WORK` so the lock is held only to
        // reserve slots in `differs` and pop a pooled compare list.
        let mut scratch = CardRecordScratchGuard::take();
        for (shadow, ranges) in declared.iter() {
            if ranges.is_empty() {
                continue;
            }
            let twin = had(shadow);
            let lazy_copy = twin && lazy::on(shadow);
            let start = shadow.span().0 as usize;
            for &(from, to) in normalized_ranges(ranges, &mut scratch.0.ranges) {
                let Some(span) = shadow.card_span(from, to) else {
                    continue;
                };
                if lazy_copy {
                    // Only what `lazy` picks; the rest is left pending.
                    for (i0, i1) in lazy::select(shadow, &span) {
                        let (lo, hi) = (shadow.card_piece(&span, i0).0, shadow.card_piece(&span, i1 - 1).1);
                        if lo >= hi {
                            continue;
                        }
                        let span = shadow.card_run(lo, hi);
                        scratch.0.prepared.push((shadow.clone(), start + lo, start + hi, span, true, false, true));
                    }
                    continue;
                }
                scratch.0.prepared.push((shadow.clone(), from, to, span, twin, false, false));
            }
        }
        // `lazy`: the pieces forced by a send and the sweep's next ones, of
        // the copies declared or sent up here.
        if lazy::min().is_some() {
            let mut copies: Vec<&Arc<crate::shadow::Shadow>> = Vec::new();
            for shadow in declared.iter().map(|d| &d.0).chain(plan._synced.iter()) {
                if lazy::on(shadow)
                    && shadow.card_sides().is_some_and(|(_, before, _)| before.is_some())
                    && had(shadow)
                    && !copies.iter().any(|s| Arc::ptr_eq(s, shadow))
                {
                    copies.push(shadow);
                }
            }
            for shadow in copies {
                let start = shadow.span().0 as usize;
                for span in lazy::sweep(shadow) {
                    let (from, to) = (start + span.from as usize, start + span.to as usize);
                    scratch.0.prepared.push((shadow.clone(), from, to, span, true, false, true));
                }
            }
        }
        for (shadow, from, len) in looked.iter(&declared) {
            let twin = had(shadow);
            if twin && let Some(span) = shadow.card_span(*from, from + len) {
                scratch.0.prepared.push((shadow.clone(), *from, from + len, span, true, true, false));
            }
        }
        let check_prelude = {
            let mut work = CARD_WORK.lock().unwrap_or_else(|e| e.into_inner());
            let work = work.as_mut()?;
            let mut at = work.taken;
            let mut any_compared = false;
            plan.ranges.reserve(scratch.0.prepared.len());
            for (shadow, from, to, span, twin, picked_range, lazy) in scratch.0.prepared.drain(..) {
                let fits = u64::from(at + span.pieces) * 4 <= shared.differs.2;
                if picked_range && !fits {
                    continue;
                }
                let compared = twin && fits;
                plan.ranges.push(CardRange {
                    shadow,
                    declared: (from, to),
                    span,
                    at,
                    compared,
                    picked: picked_range,
                    lazy,
                });
                if compared {
                    at += span.pieces;
                    any_compared = true;
                }
            }
            work.taken = at;
            // Slots for what the flown ranges' compares find differing
            // ([`land_capture`]); the counters are numbered with the plans out.
            if flown && any_compared && let Some((_, _, bytes)) = &shared.capture {
                let want: u32 = plan.ranges.iter().filter(|r| r.compared && !r.picked).map(|r| r.span.pieces).sum();
                let slots = (*bytes / CAPTURE_SLOT) as u32;
                if work.out < CAPTURE_COUNTERS
                    && let Some(run) = work.ring.take(want.min(slots / 8), slots)
                {
                    let counter = ((shared.differs.2 / 4) as u32 + work.counter) * 4;
                    work.counter = (work.counter + 1) % CAPTURE_COUNTERS;
                    // SAFETY: inside the slots buffer's mapping; the plan that
                    // had this counter last is done with (fewer are ever out).
                    unsafe { (shared.slots.1 as *mut u32).add(counter as usize / 4).write_volatile(0) };
                    plan.capture = Some((Capture { counter, base: run.0, limit: run.1 }, run));
                }
            }
            if !out_counted {
                work.out += 1;
                out_counted = true;
            }
            any_compared.then(|| work.check.pop())
        };
        if let Some(cached_check) = check_prelude {
            let Some(check) = cached_check.or_else(|| self.make_prelude()) else {
                fail(format_args!("no host list for the compare of host copies in the card's memory"));
            };
            let (allocator, list) = &check;
            // SAFETY: the list's last run finished (its submission was
            // waited for, and it came back after that); live buffers; the
            // compare's own root signature.
            let recorded = unsafe {
                (|| -> windows::core::Result<ID3D12CommandList> {
                    allocator.Reset()?;
                    list.Reset(allocator, None)?;
                    let timed = crate::cardmeter::begin(list, crate::cardmeter::Kind::Check);
                    // What the submission's shaders wrote to the compared copies,
                    // plus the compare's hash and result buffers, first.
                    let mut uav_targets: Vec<&ID3D12Resource> = Vec::new();
                    for r in &plan.ranges {
                        if !r.compared || r.span.pieces == 0 {
                            continue;
                        }
                        let Some((_, Some(before), _)) = r.shadow.card_sides() else {
                            continue;
                        };
                        uav_targets.push(&r.shadow.buffer);
                        uav_targets.push(before);
                    }
                    if !uav_targets.is_empty() {
                        uav_targets.push(&shared.differs.0);
                        let uav = scoped_uav_barriers(uav_targets);
                        crate::barstat::rb(list, &uav);
                    }
                    let differs_gpu = shared.differs.0.GetGPUVirtualAddress();
                    let capture = plan.capture.map(|(c, _)| c);
                    // (A plan with slots of the capture is compared in single
                    // passes, which capture: the batched compare does not.)
                    if card_batch() && capture.is_none() {
                        // Group compared ranges by `(buf_gpu, before_gpu, skew, size, mode)`
                        // for one batched dispatch per copy and mode.
                        let batcher = &mut scratch.0.batcher;
                        for (idx, r) in plan.ranges.iter().enumerate() {
                            if !r.compared || r.span.pieces == 0 {
                                continue;
                            }
                            let (Some(before_gpu), size) = (r.shadow.card_before_gpu(), r.shadow.card_hash_size()) else {
                                continue;
                            };
                            // (What is only looked at keeps its hashes: what
                            // changed there is the next declared range's to land.)
                            // (`lazy`'s keep what they find: a piece left out
                            // keeps its old hashes, one compared takes new ones.)
                            let mode = if r.lazy || flown && !r.picked { 2 } else { 1 };
                            let key = CardBatchKey {
                                buf_gpu: r.shadow.buffer_gpu(),
                                before_gpu,
                                skew: r.span.skew,
                                size: size as u32,
                                mode,
                            };
                            batcher.push(key, idx, u64::from(r.span.pieces));
                        }
                        let jobs_gpu = shared.jobs.0.GetGPUVirtualAddress();
                        let jobs_cap = (shared.jobs.2 / 8) as u32;
                        let mut bound_batch: Option<bool> = None;
                        let mut last_bound = (0u64, 0u64);
                        for group in batcher.groups() {
                            let key = group.key;
                            let batch_pieces = (group.count > 1)
                                .then(|| u32::try_from(group.pieces).ok())
                                .flatten()
                                .and_then(|t| Some((t, take_card_jobs(t, jobs_cap, &mut out_counted)?)));
                            if let Some((total_pieces, first_job)) = batch_pieces {
                                if bound_batch != Some(true) {
                                    list.SetComputeRootSignature(&shared.batch_root);
                                    list.SetPipelineState(&shared.batch_pso);
                                    list.SetComputeRootShaderResourceView(2, jobs_gpu);
                                    list.SetComputeRootUnorderedAccessView(4, differs_gpu);
                                    bound_batch = Some(true);
                                    last_bound = (0, 0);
                                }
                                if last_bound != (key.buf_gpu, key.before_gpu) {
                                    list.SetComputeRootShaderResourceView(1, key.buf_gpu);
                                    list.SetComputeRootUnorderedAccessView(3, key.before_gpu);
                                    last_bound = (key.buf_gpu, key.before_gpu);
                                }
                                let mut out = (shared.jobs.1 as *mut [u32; 2]).add(first_job as usize);
                                for idx in batcher.iter_group(group) {
                                    let r = &plan.ranges[idx];
                                    for p in 0..r.span.pieces {
                                        out.write([r.span.first + p, (r.at + p) * 4]);
                                        out = out.add(1);
                                    }
                                }
                                let dispatches =
                                    card_batch_pass(list, key.skew, key.size, first_job, total_pieces, key.mode);
                                CARD_PASSES[2].fetch_add(dispatches, Ordering::Relaxed);
                            } else {
                                if bound_batch != Some(false) {
                                    list.SetComputeRootSignature(&shared.root);
                                    list.SetPipelineState(&shared.pso);
                                    list.SetComputeRootUnorderedAccessView(3, differs_gpu);
                                    shared.bind_capture(list);
                                    bound_batch = Some(false);
                                    last_bound = (0, 0);
                                }
                                if last_bound != (key.buf_gpu, key.before_gpu) {
                                    list.SetComputeRootShaderResourceView(1, key.buf_gpu);
                                    list.SetComputeRootUnorderedAccessView(2, key.before_gpu);
                                    last_bound = (key.buf_gpu, key.before_gpu);
                                }
                                for idx in batcher.iter_group(group) {
                                    let r = &plan.ranges[idx];
                                    card_pass(list, &r.span, key.size, r.at, key.mode, [0; 3]);
                                    CARD_PASSES[2].fetch_add(1, Ordering::Relaxed);
                                }
                            }
                        }
                    } else {
                        list.SetComputeRootSignature(&shared.root);
                        list.SetPipelineState(&shared.pso);
                        list.SetComputeRootUnorderedAccessView(3, differs_gpu);
                        shared.bind_capture(list);
                        let mut last_bound = (0u64, 0u64);
                        for r in plan.ranges.iter().filter(|r| r.compared) {
                            let (Some(before_gpu), size) = (r.shadow.card_before_gpu(), r.shadow.card_hash_size()) else {
                                continue;
                            };
                            let buf_gpu = r.shadow.buffer_gpu();
                            if last_bound != (buf_gpu, before_gpu) {
                                list.SetComputeRootShaderResourceView(1, buf_gpu);
                                list.SetComputeRootUnorderedAccessView(2, before_gpu);
                                last_bound = (buf_gpu, before_gpu);
                            }
                            // (`lazy`'s keep what they find: a piece left out
                            // keeps its old hashes, one compared takes new ones.)
                            // A flown range's pieces found differing are also
                            // captured into the plan's slots (4), while it has any.
                            let (mode, cap) = match (flown && !r.picked, capture) {
                                (true, Some(c)) => (6, c.constants()),
                                (true, None) => (2, [0; 3]),
                                (false, _) => (if r.lazy { 2 } else { 1 }, [0; 3]),
                            };
                            card_pass(list, &r.span, size as u32, r.at, mode, cap);
                            CARD_PASSES[2].fetch_add(1, Ordering::Relaxed);
                        }
                    }
                    crate::cardmeter::end(list, timed);
                    list.Close()?;
                    list.cast()
                })()
            };
            match recorded {
                Ok(list) => plan.check = Some(list),
                Err(e) => fail(format_args!("the compare of host copies in the card's memory could not be recorded ({e})")),
            }
            plan.lists.push((true, check));
        }
        Some(plan)
    }

    /// Fallback when the packed upload cannot be allocated. Snapshot only the dirty
    /// bytes, so later CPU writes cannot change the source of an in-flight copy.
    ///
    /// # Safety
    /// The list is open, ranges are nonempty and within both buffers, and the
    /// caller keeps the destination and the returned upload alive through retirement.
    ///
    /// Refused one buffer of the whole sum for want of memory (a PC at its commit limit:
    /// 94 MB refused after an 800 MB packed upload was, and the run ended here), the
    /// snapshot goes in pieces of [`SNAPSHOT_PIECE`] at most: those are cut from the
    /// pool's blocks, memory already committed, where one can be (each piece is also
    /// asked again once the spares are freed, as every upload buffer is). A piece still
    /// refused ends the run, as before. Nothing here waits for memory to come back:
    /// the caller holds the submission lock (and with the relay `QUEUE_ORDER`, which
    /// the landing thread needs before a flight's retired uploads can go), so a wait
    /// would stall every submission and free nothing.
    pub(super) unsafe fn snapshot_private_ranges(&self, list: &ID3D12GraphicsCommandList, destination: &ID3D12Resource,
        source: impl Fn(usize, *mut u8, usize), ranges: &[(usize, usize)], uploads: &mut Vec<ID3D12Resource>) {
        let bytes = ranges.iter().map(|&(a, b)| b - a).sum::<usize>();
        if let Some((upload, mapped)) = self.upload_buffer(bytes as u64) {
            let mut offset = 0;
            for &(a, b) in ranges {
                // SAFETY: the ranges are inside the copy and the new mapping fits their sum.
                unsafe {
                    source(a, mapped.add(offset), b - a);
                    list.CopyBufferRegion(destination, a as u64, &upload, offset as u64, (b - a) as u64);
                }
                offset += b - a;
            }
            uploads.push(upload);
            return;
        }
        SNAPSHOT_PIECEWISE.fetch_add(1, Ordering::Relaxed);
        tracing::warn!(bytes, piece = SNAPSHOT_PIECE, "a snapshot refused whole for want of memory goes in pieces");
        // Ranges cut to pieces, then packed into buffers of a piece at most.
        let mut pieces: Vec<(usize, usize)> = Vec::new();
        for &(a, b) in ranges {
            let mut at = a;
            while at < b {
                let end = b.min(at + SNAPSHOT_PIECE);
                pieces.push((at, end));
                at = end;
            }
        }
        let mut i = 0;
        while i < pieces.len() {
            let mut j = i;
            let mut size = 0;
            while j < pieces.len() && size + (pieces[j].1 - pieces[j].0) <= SNAPSHOT_PIECE {
                size += pieces[j].1 - pieces[j].0;
                j += 1;
            }
            let (upload, mapped) = self.upload_buffer(size as u64).unwrap_or_else(|| {
                fail(format_args!("could not snapshot {bytes} dirty bytes from a private CPU mirror (a piece of {size} refused)"))
            });
            let mut offset = 0;
            for &(a, b) in &pieces[i..j] {
                // SAFETY: the pieces are inside the copy and the new mapping fits their sum.
                unsafe {
                    source(a, mapped.add(offset), b - a);
                    list.CopyBufferRegion(destination, a as u64, &upload, offset as u64, (b - a) as u64);
                }
                offset += b - a;
            }
            uploads.push(upload);
            i = j;
        }
    }

    /// With [`relay`]: whether the compare's result area is half taken by
    /// plans in the air. It starts from the beginning only when no plan is
    /// out, so the caller lets the flights land first.
    pub(super) fn card_results_low(&self) -> bool {
        let Some(shared) = CARD_SHARED.get() else {
            return false;
        };
        CARD_WORK
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .is_some_and(|work| u64::from(work.taken) * 8 > shared.differs.2)
    }

    /// The plan's submission has run and its results were read
    /// ([`Host::card_back`]): its lists are free for the next plan. Called
    /// when nothing of ours is on the card, so the compare's results start
    /// from the beginning again.
    pub(super) fn card_done(&self, plan: CardPlan) {
        if let Some(slot) = plan.upload_slot {
            upq::give_back(slot);
        }
        if let Some(looks) = plan.looks {
            looks.read();
        }
        if let Some(memory) = plan.sends {
            send::give_back(memory);
        }
        let mut work = CARD_WORK.lock().unwrap_or_else(|e| e.into_inner());
        let Some(work) = work.as_mut() else {
            return;
        };
        for (check, list) in plan.lists {
            if check { work.check.push(list) } else { work.sync.push(list) }
        }
        // Its captured pieces are merged (or it never ran).
        if let Some((_, run)) = plan.capture {
            work.ring.give_back(run);
        }
        work.out = work.out.saturating_sub(1);
        // With the relay other plans may be on the card, their results
        // not read yet: the area starts again only when none is out.
        if !relay() || work.out == 0 {
            work.taken = 0;
            work.jobs_taken = 0;
        }
    }

    /// With [`relay_copy`]: the card's copy queue and the list that goes to
    /// it, for the fetches of [`Host::relay_card_back`]; `None` if they could
    /// not be made (said once), and the fetches go to the drawing queue.
    /// Made once, by whoever asks first: the thread that lands flights at
    /// its first fetch, as before, or [`split_send`] before anything is
    /// published, which must know that the fetches will not be on the
    /// drawing queue. Only the thread that lands flights uses the list.
    pub(super) fn relay_copying(&self) -> Option<&(Prelude, ID3D12CommandQueue)> {
        self.relay_copying
            .get_or_init(|| {
                // SAFETY: plain object creation.
                let made = unsafe {
                    (|| -> windows::core::Result<(Prelude, ID3D12CommandQueue)> {
                        let allocator: ID3D12CommandAllocator = self.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_COPY)?;
                        let list: ID3D12GraphicsCommandList =
                            self.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_COPY, &allocator, None)?;
                        list.Close()?;
                        let queue: ID3D12CommandQueue = self.device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                            Type: D3D12_COMMAND_LIST_TYPE_COPY,
                            Priority: D3D12_COMMAND_QUEUE_PRIORITY_HIGH.0,
                            ..Default::default()
                        })?;
                        Ok(((allocator, list), queue))
                    })()
                };
                made.inspect_err(|e| {
                    tracing::warn!(error = %e, "no copy queue: what shaders wrote to the card's memory is fetched on the drawing queue");
                })
                .ok()
            })
            .as_ref()
    }

    /// The relay's own list, fence, event for [`Host::relay_card_back`].
    pub(super) fn make_relay_fetch(&self) -> Option<RelayFetch> {
        let copying = if relay_copy() { self.relay_copying() } else { None };
        let (list, queue) = match copying {
            Some((list, queue)) => (list.clone(), Some(queue.clone())),
            None => (self.make_prelude()?, None),
        };
        // SAFETY: plain objects of our own.
        unsafe {
            let fence: ID3D12Fence = self.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).ok()?;
            let event = CreateEventW(None, false, false, None).ok()?;
            Some(RelayFetch {
                list,
                queue,
                fence,
                event,
                sent: 0,
                buffer: None,
                buffer_large_at: 0,
                suspects: torn::Suspects::default(),
                had: crate::land::Had::default(),
            })
        }
    }

    /// Reuse ordinary fetch capacity; release a peak only after two seconds
    /// below that size and under memory pressure. Called between completed
    /// fetch/merge operations, never while GPU or CPU users hold the mapping.
    pub(super) fn resize_fetch(
        &self,
        buffer: &mut Option<(ID3D12Resource, usize, u64)>,
        large_at: &mut u64,
        needed: u64,
    ) {
        let now = now_ms();
        let capacity = buffer.as_ref().map_or(0, |b| b.2);
        let wanted = needed.next_multiple_of(16 << 20);
        let grow = needed > capacity;
        if wanted >= capacity {
            *large_at = now;
        }
        let shrink = idle_reclaim() && crate::residency::pressured()
            && wanted < capacity && now.saturating_sub(*large_at) >= 2_000;
        if grow || shrink {
            if wanted == 0 {
                *buffer = None;
            } else if grow {
                // The old one, too small, is let go first: its memory may be
                // what the new one needs (the last fetch on it was waited
                // for). The new one steps down when refused (`fetchmem`);
                // failed growth keeps the caller's allocation-failure path.
                *buffer = None;
                *buffer = self.fetch_buffer(needed);
            } else if let Some(replacement) = self.shared_buffer(wanted).map(|(b, p)| {
                crate::cardledger::shared_use(&b, crate::cardledger::Use::Fetch);
                (b, p as usize, wanted)
            }) {
                // Failed shrinking leaves a usable old allocation.
                *buffer = Some(replacement);
            }
            *large_at = now;
        }
    }

    /// [`land_capture`], in [`Host::relay_card_back`]: pieces the compares
    /// captured (offsets in the copy, where their bytes are, the send their
    /// flight ran behind) go into title memory as fetched pieces do, each as
    /// of its own flight's send (`Shadow::card_merge_relay`).
    pub(super) fn land_captured(&self, taken: Vec<(std::sync::Arc<crate::shadow::Shadow>, usize, usize, usize, u64)>) {
        use crate::land;
        let merging = std::time::Instant::now();
        let _merging = crate::timeline::span("landing: merging captured pieces");
        let bytes: u64 = taken.iter().map(|t| (t.2 - t.1) as u64).sum();
        CAPTURE_STATS[0].fetch_add(taken.len() as u64, Ordering::Relaxed);
        CAPTURE_STATS[1].fetch_add(bytes, Ordering::Relaxed);
        let mut written = 0;
        if land::on() {
            // In the order they are landed, each byte of a copy once.
            let keys: Vec<land::Piece> = taken.iter().map(|(s, lo, hi, _, _)| (s.id(), s.span().0 as usize + lo, hi - lo)).collect();
            let taken: Vec<(std::sync::Arc<crate::shadow::Shadow>, usize, usize, usize, u64)> = land::ordered(&keys)
                .into_iter()
                .map(|(i, title, len)| {
                    let (shadow, lo, _, at, after) = &taken[i];
                    let from = title - shadow.span().0 as usize;
                    (shadow.clone(), from, from + len, at + (from - lo), *after)
                })
                .collect();
            let titles: Vec<(usize, usize)> = taken.iter().map(|(s, lo, hi, _, _)| (s.span().0 as usize + lo, hi - lo)).collect();
            let jobs = land::jobs(&titles);
            let put = std::sync::atomic::AtomicU64::new(0);
            land::each(jobs.len(), &|j| {
                let working = std::time::Instant::now();
                let mut notes = land::Notes::default();
                for run in taken[jobs[j].clone()].chunk_by(|a, b| std::sync::Arc::ptr_eq(&a.0, &b.0) && a.4 == b.4) {
                    let addressed: Vec<(usize, usize, usize)> = run.iter().map(|(_, lo, hi, at, _)| (*lo, *hi, *at)).collect();
                    // SAFETY: the capture's mapping; the compares that wrote
                    // these slots have run (their flights are landing), and
                    // the slots are no other plan's before `card_done`.
                    let landed = unsafe { run[0].0.land_card(&addressed, run[0].4, &mut notes) };
                    put.fetch_add(landed, Ordering::Relaxed);
                }
                notes.flush();
                land::spent(land::stat::CARD_ALL, working);
            });
            land::count(land::stat::JOBS, jobs.len() as u64);
            written = put.into_inner();
        } else {
            let mut title = Vec::new();
            for (shadow, lo, hi, at, after) in &taken {
                // SAFETY: as above.
                let gpu = unsafe { std::slice::from_raw_parts(*at as *const u8, hi - lo) };
                let merged = shadow.card_merge_relay(*lo, gpu, *after, &mut title);
                shadow.walls_merged(gpu.len(), merged);
                written += merged as u64;
            }
        }
        land::spent(land::stat::CARD, merging);
        COPY_BACK[1].fetch_add(written, Ordering::Relaxed);
    }

    /// [`relay`], on the thread that lands flights: for the plans of the
    /// flights being landed (the card has run them), the pieces their
    /// compares flagged are fetched, once each, with a list and a wait of
    /// this thread's own, and what shaders wrote in them goes into title
    /// memory (`Shadow::card_merge_relay`). As [`Host::card_back`], but:
    /// no submission lock; a piece flagged under one range of a plan is
    /// fetched under all ([`flagged_pieces`]); the fetch runs behind
    /// whatever was sent meanwhile, so it may bring a later flight's
    /// bytes, which that flight's landing then finds merged already; and
    /// nothing is sent back up. `plans` come with the value signalled behind
    /// their flight. `meanwhile` is called while the fetch is on its way, if
    /// there is one.
    pub(super) fn relay_card_back(
        &self,
        plans: &[(&CardPlan, u64)],
        fetch: &mut Option<RelayFetch>,
        meanwhile: &mut dyn FnMut(),
        fetch_fence_time: Option<&mut Duration>,
    ) {
        use crate::land;
        let gathering = std::time::Instant::now();
        let shared = CARD_SHARED.get();
        let differs = shared.map(|s| (s.differs.1, (s.differs.2 / 4) as usize));
        let slots = shared.map(|s| s.slots.1);
        let capture = shared.and_then(|s| s.capture.as_ref().map(|c| (c.1, c.2)));
        let mut pieces: Vec<(std::sync::Arc<crate::shadow::Shadow>, usize, usize, u64)> = Vec::new();
        // Pieces the compares captured ([`land_capture`]): offsets in the
        // copy, where their bytes are, and the send they ran behind.
        let mut taken: Vec<(std::sync::Arc<crate::shadow::Shadow>, usize, usize, usize, u64)> = Vec::new();
        let mut total = 0u64;
        if let (Some(fetch), Some(first)) = (fetch.as_mut(), plans.iter().map(|p| p.1).min()) {
            fetch.had.landing(first);
        }
        // SAFETY: the mapping of the results. The compares of these plans
        // have run, and their dwords are given to no other plan before these
        // are done with (`card_done`).
        let differs = differs.map(|(differs, dwords)| unsafe { std::slice::from_raw_parts(differs as *const u32, dwords) });
        // SAFETY: as `differs` (the slots lie beside the results, dword for
        // dword).
        let slots = slots.zip(differs).map(|(slots, d)| unsafe { std::slice::from_raw_parts(slots as *const u32, d.len()) });
        // For each piece (copy, number) a plan of these found differing: where
        // the newest of them captured it, or `None` where it did not, and the
        // piece is fetched.
        let mut captured: std::collections::HashMap<(usize, u32), Option<(usize, u64)>> = std::collections::HashMap::new();
        if let (Some(differs), Some(slots), Some((data, bytes))) = (differs, slots, capture) {
            let at = |slot: u32| {
                let at = u64::from(slot.checked_sub(1)?) * CAPTURE_SLOT;
                (at + CAPTURE_SLOT <= bytes).then(|| data + at as usize)
            };
            for &(plan, _) in plans {
                let mut this: std::collections::HashMap<(usize, u32), Option<(usize, u64)>> = std::collections::HashMap::new();
                for r in plan.ranges.iter().filter(|r| !r.picked) {
                    for p in 0..r.span.pieces {
                        let i = (r.at + p) as usize;
                        if r.compared && !differs.get(i).is_none_or(|&d| torn::flagged(d)) {
                            continue;
                        }
                        let slot = if r.compared && plan.capture.is_some() { slots.get(i).copied().unwrap_or(0) } else { 0 };
                        let found = at(slot).map(|a| (a, plan.sent_as));
                        let key = (std::sync::Arc::as_ptr(&r.shadow) as usize, r.span.first + p);
                        // (A piece in two passes of a plan is captured by the
                        // first; the second finds it hashed already.)
                        if !matches!(this.get(&key), Some(Some(_))) {
                            this.insert(key, found);
                        }
                        if plan.capture.is_some() && r.compared && found.is_none() {
                            CAPTURE_STATS[2].fetch_add(1, Ordering::Relaxed);
                        }
                    }
                }
                captured.extend(this);
            }
        }
        if let Some(differs) = differs {
            // Pieces caught while a later flight was at them (`torn`).
            let suspects = fetch.as_ref().map(|f| &f.suspects);
            let mut seen = std::collections::HashSet::new();
            let mut fetched: Vec<(usize, u32)> = Vec::new();
            for &(plan, behind) in plans {
                plan.picked_found(differs);
                plan.lazy_found(differs);
                plan.check_gpu_ro(differs);
                fetched.clear();
                for r in plan.ranges.iter().filter(|r| !r.picked) {
                    collect_flagged_range(
                        &mut fetched,
                        FlaggedSpan {
                            copy: std::sync::Arc::as_ptr(&r.shadow) as usize,
                            id: r.shadow.id(),
                            first: r.span.first,
                            pieces: r.span.pieces,
                            at: r.at,
                            compared: r.compared,
                        },
                        differs,
                        suspects,
                    );
                }
                fetched.sort_unstable();
                fetched.dedup();
                for r in plan.ranges.iter().filter(|r| !r.picked) {
                    let copy = std::sync::Arc::as_ptr(&r.shadow) as usize;
                    if upcheck::on() {
                        upcheck::declared(r.shadow.id(), r.span.from as usize, r.span.to as usize);
                    }
                    for &(_, piece) in flagged_in_range(&fetched, copy, r.span.first, r.span.pieces) {
                        let p = piece - r.span.first;
                        let (lo, hi) = r.shadow.card_piece(&r.span, p);
                        if lo < hi && !seen.contains(&(copy, lo, hi)) {
                            let key = (r.shadow.id(), r.shadow.span().0 as usize + lo, hi - lo);
                            if fetch.as_ref().is_some_and(|f| f.had.holds(behind, key)) {
                                land::count(land::stat::HAD, 1);
                                land::count(land::stat::HAD_BYTES, (hi - lo) as u64);
                                if land::skip_on() {
                                    continue;
                                }
                            }
                            if land::leave::on() && land::leave::leaves(key.1, key.2) {
                                continue;
                            }
                            if upcheck::on() {
                                upcheck::fetched(r.shadow.id(), lo);
                            }
                            seen.insert((copy, lo, hi));
                            let piece = r.span.first + p;
                            let (from, to) = r.shadow.card_hashed(piece);
                            match captured.get(&(copy, piece)) {
                                Some(&Some((bytes, after))) if from <= lo && hi <= to => {
                                    taken.push((r.shadow.clone(), lo, hi, bytes + (lo - from), after));
                                }
                                _ => {
                                    pieces.push((r.shadow.clone(), lo, hi, total));
                                    total += (hi - lo) as u64;
                                }
                            }
                        }
                    }
                    crate::shadow::CARD_STATS[2].fetch_add(u64::from(r.span.pieces), Ordering::Relaxed);
                }
            }
        }
        if land::on() {
            // In the order they are landed, each byte of a copy once.
            let keys: Vec<land::Piece> =
                pieces.iter().map(|(shadow, lo, hi, _)| (shadow.id(), shadow.span().0 as usize + lo, hi - lo)).collect();
            total = 0;
            pieces = land::ordered(&keys)
                .into_iter()
                .map(|(i, title, len)| {
                    let shadow = &pieces[i].0;
                    let lo = title - shadow.span().0 as usize;
                    let at = total;
                    total += len as u64;
                    (shadow.clone(), lo, lo + len, at)
                })
                .collect();
        }
        land::spent(land::stat::GATHER, gathering);
        // Captured pieces go in first, with no fetch; what is fetched below is
        // what the card holds now, as new as any of them or newer.
        if !taken.is_empty() {
            self.land_captured(taken);
        }
        if fetch.is_none() {
            *fetch = self.make_relay_fetch();
        }
        // On the copy queue a later flight may be at a piece while it is
        // fetched: the pieces come down whole, to be hashed.
        let check = (torn::on() && fetch.as_ref().is_some_and(|f| f.queue.is_some()))
            .then(|| torn::Check::new(plans.iter().map(|p| p.0), differs.unwrap_or_default(), &mut pieces));
        if let Some(check) = &check {
            total = check.total;
        }
        #[cfg(feature = "diagnostics")]
        for (shadow, lo, hi, _) in &pieces {
            traffic::moved(traffic::FETCHED, shadow.span(), std::iter::once((*lo, *hi)));
        }
        // The sends these flights ran behind, all a fetch on the copy queue
        // is known to have run behind.
        let behind = plans.iter().map(|p| p.0.sent_as).max().unwrap_or(0);
        // With captures a later flight's pieces are merged as of its own
        // send (its `sent_as`), which may be older than a fetch's: notes
        // of sends after these flights' stay for those merges.
        let noted = |after: u64| if land_capture() { after.min(behind) } else { after };
        if let Some(f) = fetch.as_mut() {
            // The preceding fetch and its CPU readers finished on this same
            // relay thread before this call; none refers to the old mapping now.
            self.resize_fetch(&mut f.buffer, &mut f.buffer_large_at, total);
            #[cfg(test)]
            membench::RELAY_FETCH.store(f.buffer.as_ref().map_or(0, |b| b.2), Ordering::Relaxed);
        }
        if pieces.is_empty() {
            // Nothing to fetch: every send so far is older than the next
            // fetch, if that goes to the queue the sends went to.
            let after = match fetch.as_ref().is_some_and(|f| f.queue.is_some()) {
                true => behind,
                false => *QUEUE_ORDER.lock().unwrap_or_else(|e| e.into_inner()),
            };
            crate::shadow::relay_fetched(noted(after));
            return;
        }
        let Some(f) = fetch.as_mut() else {
            fail(format_args!("no list, fence or event to fetch what shaders wrote to the card's memory (WINBOX_RELAY=1)"));
        };
        let Some((buffer, data, _)) = f.buffer.clone() else {
            if !crate::fetchmem::on() {
                fail(format_args!("no memory to fetch what shaders wrote to the card's memory ({total} bytes, WINBOX_RELAY=1)"));
            }
            // Not fatal: the pieces stay as they
            // were in title memory until a later fetch of them, and the sends
            // so far are older than that fetch, as when there is nothing to
            // fetch.
            crate::fetchmem::skipped("relay", total, pieces.len());
            let after = match f.queue.is_some() {
                true => behind,
                false => *QUEUE_ORDER.lock().unwrap_or_else(|e| e.into_inner()),
            };
            crate::shadow::relay_fetched(noted(after));
            return;
        };
        f.sent += 1;
        let ((allocator, list), fence, event, sent) = (f.list.clone(), f.fence.clone(), f.event, f.sent);
        let copy_queue = f.queue.clone();
        let waiting = std::time::Instant::now();
        // The flights the fetch runs behind: those in the line by now have
        // been given to the queue. On the copy queue, those landed here.
        let ahead = match copy_queue {
            Some(_) => 0,
            None => line().target,
        };
        let wait_for_fetch = || {
            let waiting = fetch_fence_time.is_some().then(Instant::now);
            // SAFETY: this thread owns the event and armed it for this fetch.
            unsafe { WaitForSingleObject(event, INFINITE) };
            if let (Some(waiting), Some(elapsed)) = (waiting, fetch_fence_time) {
                *elapsed = waiting.elapsed();
            }
        };
        // SAFETY: the list's last run was waited for by this thread; live
        // buffers (the copies are held by the plans); the fence and the
        // event are this thread's.
        let ran = unsafe {
            (|| -> windows::core::Result<u64> {
                allocator.Reset()?;
                list.Reset(&allocator, None)?;
                for (shadow, lo, hi, at) in check.as_ref().map_or(&pieces, |c| &c.copies) {
                    list.CopyBufferRegion(&buffer, *at, &shadow.buffer, *lo as u64, (*hi - *lo) as u64);
                }
                list.Close()?;
                let lists = [Some(list.cast::<ID3D12CommandList>()?)];
                let _fetching = crate::timeline::span("landing: fetching pieces");
                if let Some(queue) = &copy_queue {
                    before_send(queue);
                    queue.ExecuteCommandLists(&lists);
                    queue.Signal(&fence, sent)?;
                    meanwhile();
                    fence.SetEventOnCompletion(sent, event)?;
                    #[cfg(feature = "diagnostics")]
                    let _card = crate::timeline::card_wait(None);
                    wait_for_fetch();
                    return Ok(behind);
                }
                // In the order of the queue: the sends of title bytes so
                // far are ahead of this fetch, every later one behind it.
                let order = QUEUE_ORDER.lock().unwrap_or_else(|e| e.into_inner());
                before_send(&self.queue);
                self.queue.ExecuteCommandLists(&lists);
                let after = *order;
                drop(order);
                self.card_sent();
                self.queue.Signal(&fence, sent)?;
                meanwhile();
                fence.SetEventOnCompletion(sent, event)?;
                #[cfg(feature = "diagnostics")]
                let _card = crate::timeline::card_wait(None);
                wait_for_fetch();
                Ok(after)
            })()
        };
        let after = match ran {
            Ok(after) => after,
            Err(e) => fail(format_args!("what shaders wrote to the card's memory could not be fetched ({e}, WINBOX_RELAY=1)")),
        };
        let us = waiting.elapsed().as_micros() as u64;
        RELAY_STATS[3].fetch_add(us, Ordering::Relaxed);
        {
            use crate::shadow::CARD_STATS;
            CARD_STATS[3].fetch_add(pieces.len() as u64, Ordering::Relaxed);
            CARD_STATS[4].fetch_add(total, Ordering::Relaxed);
            CARD_STATS[5].fetch_add(1, Ordering::Relaxed);
            CARD_STATS[6].fetch_add(us, Ordering::Relaxed);
        }
        let merging = std::time::Instant::now();
        let _merging = crate::timeline::span("landing: merging fetched pieces");
        let mut written = 0;
        if land::on() {
            let titles: Vec<(usize, usize)> =
                pieces.iter().map(|(shadow, lo, hi, _)| (shadow.span().0 as usize + lo, hi - lo)).collect();
            let jobs = land::jobs(&titles);
            let put = std::sync::atomic::AtomicU64::new(0);
            let job_notes: Vec<Mutex<land::Notes>> = (0..jobs.len()).map(|_| Default::default()).collect();
            land::each(jobs.len(), &|j| {
                let working = std::time::Instant::now();
                if let Some(check) = &check {
                    for i in jobs[j].clone() {
                        // SAFETY: as below.
                        unsafe { check.look(i, data) };
                    }
                }
                let mut notes = land::Notes::default();
                for run in pieces[jobs[j].clone()].chunk_by(|a, b| std::sync::Arc::ptr_eq(&a.0, &b.0)) {
                    let addressed: Vec<(usize, usize, usize)> =
                        run.iter().map(|(_, lo, hi, at)| (*lo, *hi, data + *at as usize)).collect();
                    // SAFETY: the mapping of the fetched bytes, `total` of
                    // them; the copy into it has run, and the next waits
                    // for this call.
                    put.fetch_add(unsafe { run[0].0.land_card(&addressed, after, &mut notes) }, Ordering::Relaxed);
                }
                *job_notes[j].lock().unwrap_or_else(|e| e.into_inner()) = notes;
                land::spent(land::stat::CARD_ALL, working);
            });
            let mut all_notes: Vec<land::Notes> =
                job_notes.into_iter().map(|m| m.into_inner().unwrap_or_else(|e| e.into_inner())).collect();
            land::Notes::flush_all(&mut all_notes);
            land::count(land::stat::JOBS, jobs.len() as u64);
            written = put.into_inner();
        } else {
            let mut title = Vec::new();
            for (i, (shadow, lo, hi, at)) in pieces.iter().enumerate() {
                if let Some(check) = &check {
                    // SAFETY: as below.
                    unsafe { check.look(i, data) };
                }
                // SAFETY: the mapping of the fetched bytes, `total` of them;
                // the copy into it has run.
                let gpu = unsafe { std::slice::from_raw_parts((data + *at as usize) as *const u8, hi - lo) };
                let merged = shadow.card_merge_relay(*lo, gpu, after, &mut title);
                shadow.walls_merged(gpu.len(), merged);
                written += merged as u64;
            }
        }
        land::spent(land::stat::CARD, merging);
        COPY_BACK[1].fetch_add(written, Ordering::Relaxed);
        if let Some(f) = fetch.as_mut() {
            if let Some(check) = &check {
                check.done(&mut f.suspects);
            }
            f.had.fetched(
                ahead,
                pieces.iter().map(|(shadow, lo, hi, _)| (shadow.id(), shadow.span().0 as usize + lo, hi - lo)),
            );
        }
        // Sends up to `after` are of no use to any later merge.
        crate::shadow::relay_fetched(noted(after));
    }

    /// [`relay`], on the thread that lands flights: `items` are the first
    /// things of the line, flights the card has run and what follows them.
    /// What their shaders wrote goes into title memory (copies in the
    /// card's memory first, then the others, each byte once whichever
    /// flights declared it); then every flight's ranges are done with;
    /// then, in the line's order, each flight's read-backs, its
    /// bottom-of-pipe writes and the fence signals behind it. Title memory
    /// is complete before the title is told anything.
    pub(super) fn relay_land(&self, mut items: Vec<Late>, fetch: &mut Option<RelayFetch>) {
        let landing = std::time::Instant::now();
        let trace = relay_timing();
        let mut fetch_fence_time = Duration::ZERO;
        let item_count = items.len();
        // The frame chain (`crate::chain`): the frame each thing belongs to,
        // that of the flight before it.
        let chain_frames: Vec<u64> = if crate::chain::on() {
            let mut running = crate::chain::landed_frame();
            items
                .iter()
                .map(|l| {
                    if let Late::Run(flight) = l {
                        running = crate::chain::card_done(flight.fence);
                    }
                    running
                })
                .collect()
        } else {
            Vec::new()
        };
        let mut stage = crate::timeline::span("landing: what is to be looked through");
        {
            let mut flights: Vec<&mut Flight> = items
                .iter_mut()
                .filter_map(|l| match l {
                    Late::Run(flight) => Some(flight),
                    _ => None,
                })
                .collect();
            if !flights.is_empty() {
                // SAFETY: a plain query.
                if unsafe { self.device.GetDeviceRemovedReason() }.is_err() {
                    let runs: Vec<&HostList> = flights.iter().flat_map(|f| f.order.iter().map(|&i| f.lists[i].host())).collect();
                    fail(format_args!(
                        "host GPU device removed after {} submissions sent ahead (WINBOX_RELAY=1) of {} lists{}{}",
                        flights.len(),
                        runs.len(),
                        self.removal_data(&runs),
                        last_notes(&runs)
                    ));
                }
                // relay_worker only hands over flights whose host fences
                // completed. Copy-back uses buffers owned by the flight;
                // its dynamic descriptor slots can already be reused.
                for flight in &mut flights {
                    for detached in &mut flight.lists {
                        detached.release_landed_slots();
                    }
                }
                let plans: Vec<(&CardPlan, u64)> = flights.iter().filter_map(|f| Some((f.card.as_ref()?, f.fence))).collect();
                // (Each byte once: the ranges are joined.)
                let mut back: Vec<Declared> = Vec::new();
                for flight in &flights {
                    for (shadow, ranges) in flight.back.iter().filter(|(shadow, _)| !shadow.carded()) {
                        match back.iter_mut().find(|(s, _)| std::sync::Arc::ptr_eq(s, shadow)) {
                            Some((_, all)) => all.extend_from_slice(ranges),
                            None => back.push((shadow.clone(), ranges.clone())),
                        }
                    }
                }
                let mut hand_back = relay_hand_back(&back);
                stage.next("landing: copies in the card's memory");
                self.relay_card_back(
                    &plans,
                    fetch,
                    &mut || {
                        if crate::land::on() {
                            let _looking = crate::timeline::span("landing: looking through copies, beside the fetch");
                            hand_back.look(crate::land::stat::SCAN_BESIDE);
                        }
                    },
                    trace.then_some(&mut fetch_fence_time),
                );
                stage.next("landing: copies in the PC's memory");
                hand_back.merge();
                stage.next("landing: ranges done with");
                let finishing = std::time::Instant::now();
                // Only now, and flight by flight: a range another flight
                // in the air declared too stays closed to refreshes.
                for flight in &flights {
                    for (shadow, ranges) in &flight.back {
                        shadow.copy_back_done(ranges);
                    }
                }
                crate::land::spent(crate::land::stat::DONE, finishing);
                COPY_BACK[0].fetch_add(landing.elapsed().as_micros() as u64, Ordering::Relaxed);
                RELAY_STATS[0].fetch_add(1, Ordering::Relaxed);
                RELAY_STATS[1].fetch_add(flights.len() as u64, Ordering::Relaxed);
            }
        }
        // In the order given: what tells the title the card is done.
        stage.next("landing: read-backs, telling the title");
        let mut last = 0;
        let mut landed = Vec::new();
        let mut telling = std::time::Instant::now();
        let copy_back_time = trace.then(|| telling.duration_since(landing));
        for (i, item) in items.into_iter().enumerate() {
            if matches!(item, Late::Write(..) | Late::Signal(..)) {
                crate::chain::told(chain_frames.get(i).copied().unwrap_or(0), landing.elapsed().as_micros() as u64);
            }
            telling = match item {
                Late::Run(mut flight) => {
                    last = flight.number;
                    for &i in &flight.order {
                        read_backs(flight.lists[i].host());
                    }
                    if let Some(card) = flight.card {
                        self.card_done(card);
                    }
                    if let Some(own) = flight.own {
                        own.landed();
                    }
                    for detached in &mut flight.lists {
                        detached.release_tables();
                        detached.release_scratch();
                        detached.host().recycle_read_backs();
                    }
                    landed.push((flight.lists, flight.order));
                    crate::land::spent(crate::land::stat::READ_BACKS, telling)
                }
                Late::Write(at, what, bytes) => {
                    what.write(at as *mut u8, bytes);
                    crate::land::spent(crate::land::stat::TOLD, telling)
                }
                Late::Signal(fence, value) => {
                    crate::fence::set(fence.as_this(), value);
                    crate::land::spent(crate::land::stat::TOLD, telling)
                }
            };
        }
        let retire_started = trace.then(Instant::now);
        if last > 0 {
            FINISHED.store(last, Ordering::Release);
            uav_pool::drain_retired_uavs(last);
        }
        let retire_time = retire_started.map(|start| start.elapsed());
        stage.next("landing: the rest");
        self.log_messages();
        crate::land::spent(crate::land::stat::REST, telling);
        RELAY_STATS[4].fetch_add(landing.elapsed().as_micros() as u64, Ordering::Relaxed);
        let line_started = trace.then(Instant::now);
        {
            let mut line = line();
            let Line {
                line: items,
                written,
                narrow,
                lists,
                settling,
                poke,
                landed: kept,
                in_hand,
                landing,
                landed_items,
                taking,
                ..
            } = &mut *line;
            kept.extend(landed);
            *landed_items += std::mem::take(taking);
            in_hand.clear();
            landing.clear();
            // What is still in the air, from the flights that are.
            written.clear();
            narrow.clear();
            *lists = 0;
            let mut ranges = Vec::new();
            let mut narrowed = Vec::new();
            for item in items.iter() {
                if let Late::Run(flight) = item {
                    *lists += flight.order.len().max(1);
                    ranges.extend(flight.back.iter().flat_map(|(_, r)| r.iter().copied()));
                    ranges.extend(flight.texture_back_ranges.iter().copied());
                    if lazy::narrow() {
                        narrowed.extend(flight.texture_back_ranges.iter().copied());
                        for (shadow, r) in &flight.back {
                            if lazy::on(shadow) {
                                for &(from, to) in r {
                                    lazy::hot_within(shadow, from, to, &mut narrowed);
                                }
                            } else {
                                narrowed.extend(r.iter().copied());
                            }
                        }
                    }
                }
            }
            join_ranges(written, ranges);
            join_ranges(narrow, narrowed);
            *settling = false;
            // The landed lists are reset, and what queues hold looked at,
            // by the helper thread (they take locks a waiter may hold).
            *poke = true;
        }
        LINE_MOVED.notify_all();
        LINE_LANDED.notify_all();
        if let (Some(copy_back_time), Some(retire_time), Some(line_started)) =
            (copy_back_time, retire_time, line_started)
        {
            let finished = Instant::now();
            let total = finished.duration_since(landing);
            if total >= Duration::from_millis(5) {
                tracing::info!(
                    items = item_count,
                    last_flight = last,
                    total_us = total.as_micros() as u64,
                    copy_back_cpu_us = copy_back_time.saturating_sub(fetch_fence_time).as_micros() as u64,
                    fetch_fence_us = fetch_fence_time.as_micros() as u64,
                    publish_us = total.saturating_sub(copy_back_time).as_micros() as u64,
                    retire_us = retire_time.as_micros() as u64,
                    line_update_us = finished.duration_since(line_started).as_micros() as u64,
                    "slow relay landing"
                );
            }
        }
    }

    /// After a submission ran, for copies in the card's memory: the pieces
    /// of the declared ranges that the compare found differing (all of a
    /// range it did not compare) are fetched, with one more wait for the
    /// card, and what shaders wrote in them goes into title memory.
    /// `submitted` is the last value signalled on the fence. `seen` holds
    /// the pieces fetched already since the card was last waited for
    /// (several submissions settled together name the same ones).
    pub(super) fn card_back(
        &self,
        plan: &CardPlan,
        submitted: &mut u64,
        seen: &mut std::collections::HashSet<(usize, usize, usize)>,
    ) {
        if plan.ranges.is_empty() {
            return;
        }
        let Some(shared) = CARD_SHARED.get() else {
            return;
        };
        let mut work = CARD_WORK.lock().unwrap_or_else(|e| e.into_inner());
        let Some(work) = work.as_mut() else {
            return;
        };
        // SAFETY: the mapping of the results, which the compare (it has
        // run) wrote.
        let differs = unsafe { std::slice::from_raw_parts(shared.differs.1 as *const u32, (shared.differs.2 / 4) as usize) };
        // The pieces to fetch: the range, the offsets in its copy, and
        // where the bytes come down.
        let mut pieces: Vec<(usize, usize, usize, u64)> = Vec::new();
        let mut total = 0u64;
        plan.picked_found(differs);
        plan.lazy_found(differs);
        plan.check_gpu_ro(differs);
        for (i, r) in plan.ranges.iter().enumerate().filter(|(_, r)| !r.picked) {
            for p in 0..r.span.pieces {
                if r.compared && !torn::flagged(differs[(r.at + p) as usize]) {
                    continue;
                }
                let (lo, hi) = r.shadow.card_piece(&r.span, p);
                if lo < hi && seen.insert((std::sync::Arc::as_ptr(&r.shadow) as usize, lo, hi)) {
                    pieces.push((i, lo, hi, total));
                    total += (hi - lo) as u64;
                }
            }
            crate::shadow::CARD_STATS[2].fetch_add(u64::from(r.span.pieces), Ordering::Relaxed);
        }
        let mut written = vec![0usize; plan.ranges.len()];
        // Serialized by CARD_WORK and the submission lock; the previous copy
        // fence and CPU merge were waited for before returning.
        self.resize_fetch(&mut work.fetched, &mut work.fetched_large_at, total);
        if !pieces.is_empty() {
            let Some((fetched, data, _)) = &work.fetched else {
                if !crate::fetchmem::on() {
                    fail(format_args!("no memory to fetch what shaders wrote to the card's memory ({total} bytes)"));
                }
                // Not fatal: nothing is merged, and
                // the pieces stay as they were in title memory until a later
                // fetch of them.
                crate::fetchmem::skipped("card back", total, pieces.len());
                return;
            };
            let waiting = std::time::Instant::now();
            let (allocator, list) = &work.fetch;
            // SAFETY: the list's last run was waited for; live buffers; the
            // fence and event are ours, under the submission lock.
            let ran = unsafe {
                (|| -> windows::core::Result<()> {
                    allocator.Reset()?;
                    list.Reset(allocator, None)?;
                    for &(i, lo, hi, at) in &pieces {
                        list.CopyBufferRegion(fetched, at, &plan.ranges[i].shadow.buffer, lo as u64, (hi - lo) as u64);
                    }
                    list.Close()?;
                    before_send(&self.queue);
                    self.queue.ExecuteCommandLists(&[Some(list.cast()?)]);
                    self.card_sent();
                    *submitted += 1;
                    self.queue.Signal(&self.fence, *submitted)?;
                    self.fence.SetEventOnCompletion(*submitted, self.event)?;
                    let was_working = working(false);
                    WaitForSingleObject(self.event, INFINITE);
                    stood(waiting);
                    working(was_working);
                    Ok(())
                })()
            };
            if let Err(e) = ran {
                fail(format_args!("what shaders wrote to the card's memory could not be fetched ({e})"));
            }
            {
                use crate::shadow::CARD_STATS;
                CARD_STATS[3].fetch_add(pieces.len() as u64, Ordering::Relaxed);
                CARD_STATS[4].fetch_add(total, Ordering::Relaxed);
                CARD_STATS[5].fetch_add(1, Ordering::Relaxed);
                CARD_STATS[6].fetch_add(waiting.elapsed().as_micros() as u64, Ordering::Relaxed);
            }
            if wide_merge() && pieces.len() >= 8 {
                // The pieces are apart from one another (each its own bytes
                // of its copy and of title memory): several at a time.
                let fetched = *data;
                let counts: std::sync::Arc<Vec<std::sync::atomic::AtomicUsize>> =
                    std::sync::Arc::new((0..plan.ranges.len()).map(|_| std::sync::atomic::AtomicUsize::new(0)).collect());
                let each = pieces.len().div_ceil(8);
                let jobs: Vec<Box<dyn FnOnce() + Send>> = pieces
                    .chunks(each)
                    .map(|chunk| {
                        let chunk: Vec<(std::sync::Arc<crate::shadow::Shadow>, usize, usize, usize, u64)> =
                            chunk.iter().map(|&(i, lo, hi, at)| (plan.ranges[i].shadow.clone(), i, lo, hi, at)).collect();
                        let counts = counts.clone();
                        Box::new(move || {
                            let mut title = Vec::new();
                            for (shadow, i, lo, hi, at) in chunk {
                                // SAFETY: the mapping of the fetched bytes;
                                // the copy into it has run, and the caller
                                // waits for this job.
                                let gpu = unsafe { std::slice::from_raw_parts((fetched + at as usize) as *const u8, hi - lo) };
                                let merged = shadow.card_merge(lo, gpu, &mut title);
                                shadow.walls_merged(gpu.len(), merged);
                                counts[i].fetch_add(merged, Ordering::Relaxed);
                            }
                        }) as Box<dyn FnOnce() + Send>
                    })
                    .collect();
                crate::shadow::wide_run(jobs);
                for (written, count) in written.iter_mut().zip(counts.iter()) {
                    *written += count.load(Ordering::Relaxed);
                }
            } else {
                let mut title = Vec::new();
                for &(i, lo, hi, at) in &pieces {
                    // SAFETY: the mapping of the fetched bytes, `total` of
                    // them; the copy into it has run.
                    let gpu = unsafe { std::slice::from_raw_parts((*data + at as usize) as *const u8, hi - lo) };
                    let merged = plan.ranges[i].shadow.card_merge(lo, gpu, &mut title);
                    plan.ranges[i].shadow.walls_merged(gpu.len(), merged);
                    written[i] += merged;
                }
            }
        }
        for (r, written) in plan.ranges.iter().zip(written) {
            COPY_BACK[1].fetch_add(written as u64, Ordering::Relaxed);
            let (from, to) = r.declared;
            #[cfg(feature = "diagnostics")]
            crate::copystat::compared(from, to - from, written);
            let _ = (from, to);
        }
    }

    /// Runs closed lists and waits for them, and with [`late`] for
    /// everything sent to the card before them, which is settled first.
    pub(crate) fn execute(&self, runs: &[&HostList]) {
        // Behind what the title's queues were given before it.
        crate::queue::before_sync();
        let _ = self.submit(runs, &[], false, false);
    }

    /// Runs a closed internal upload-only host list synchronously without
    /// draining title queues (`queue::before_sync`), so it is deadlock-safe
    /// when invoked from `WINBOX_THIN=1` worker threads. Settles in-flight
    /// GPU work and waits for the upload list's fence before returning.
    pub(crate) fn execute_sync_internal(&self, list: &HostList) {
        let _ = self.submit(&[list], &[], false, false);
    }

    /// Probe only (`upscaler-check --combined`, `WINBOX_CHECK_SR_ASYNC=1`):
    /// a closed list of raw barriers and SDK calls goes to the direct queue
    /// behind everything sent before it and is not waited for; `fence` is
    /// signalled with `value` once it has run. No host state tracking or
    /// settling applies: the caller keeps the list's resources alive and
    /// waits for `value` before resetting the list or releasing them. Later
    /// work on the same queue (the compositor's present) runs after it.
    pub(crate) fn execute_unwaited(&self, list: &HostList, fence: &ID3D12Fence, value: u64) -> windows::core::Result<()> {
        // One sender at a time, as for every other submission to this queue.
        let _order = self.submitted.lock().unwrap_or_else(|e| e.into_inner());
        // SAFETY: a closed list on our queue; the caller keeps it and what it names alive until `value`.
        unsafe {
            self.queue.ExecuteCommandLists(&[Some(list.list.cast()?)]);
            // Execution has already been submitted. Returning an error here
            // would let the caller release resources without a completion
            // marker. Use the host's fatal GPU path; do not unwind teardown.
            if let Err(e) = self.queue.Signal(fence, value) {
                fail(format_args!("combined SR: queue Signal({value}) failed after submission: {e}"));
            }
            Ok(())
        }
    }

    /// A queue's submission with [`late`]: the host lists `lists`, taken
    /// from the title's, go to the card in `order` and are not waited for.
    /// They join the line of flights and are settled, with the others in
    /// the air, at the next point where what they do can be observed
    /// ([`late`] lists those points); their host lists are reset and kept
    /// for reuse then, as a queue does for the lists it ran.
    pub(crate) fn execute_late(&self, lists: Vec<crate::list::Detached>, order: Vec<usize>) {
        self.execute_parts(lists, order, &[]);
    }

    /// [`Host::execute_late`] of parts of submissions in one: another begins
    /// at each place of `order` in `parts` ([`joins`]).
    pub(crate) fn execute_parts(&self, lists: Vec<crate::list::Detached>, order: Vec<usize>, parts: &[usize]) {
        if order.is_empty() {
            crate::list::recycle(lists, &order);
            return;
        }
        late_threads();
        if let Some(cut) = {
            let runs: Vec<&HostList> = order.iter().map(|&i| lists[i].host()).collect();
            card_steps::cut_for(&runs).or_else(|| free_cut(&runs)).or_else(|| cut_waiting(&runs, parts))
        } {
            match split(lists, order, cut) {
                Ok([(lists, order), (more, behind)]) => {
                    let first: Vec<usize> = parts.iter().copied().filter(|&p| p < cut).collect();
                    let second: Vec<usize> = parts.iter().filter(|&&p| p > cut).map(|p| p - cut).collect();
                    self.execute_parts(lists, order, &first);
                    self.execute_parts(more, behind, &second);
                }
                Err((lists, order)) => self.send_late(lists, order, parts),
            }
            return;
        }
        self.send_late(lists, order, parts);
    }

    pub(super) fn send_late(&self, lists: Vec<crate::list::Detached>, order: Vec<usize>, parts: &[usize]) {
        let apart = split_send();
        let sent = {
            let runs: Vec<&HostList> = order.iter().map(|&i| lists[i].host()).collect();
            self.submit(&runs, parts, true, apart)
        };
        let Some((mut submitted, sent)) = sent else {
            // (Not reached: a submission sent ahead always comes back.)
            crate::list::recycle(lists, &order);
            return;
        };
        let after = std::time::Instant::now();
        let told = !sent.writes.is_empty();
        let sizes = crate::memory::asked_sizes(order.iter().map(|&i| lists[i].host()));
        let most = {
            let mut line = line();
            line.joined(&sent.back, &sent.texture_back_ranges);
            let Line { line: items, lists: flying, target, .. } = &mut *line;
            *flying += order.len();
            *target = *submitted;
            crate::chain::flight(*target);
            items.push(Late::Run(Flight {
                number: sent.number,
                fence: *target,
                lists,
                order,
                card: sent.card,
                back: sent.back,
                own: sent.own,
                texture_back_ranges: sent.texture_back_ranges,
            }));
            items.extend(sent.writes.into_iter().map(|(at, what, bytes)| Late::Write(at, what, bytes)));
            *flying >= late_most()
        };
        // Published: in the air from here on; the sender sends it.
        if let Some(handoff) = sent.handoff {
            publish(handoff);
        }
        LATE_STATS[0].fetch_add(1, Ordering::Relaxed);
        RELAY_MOVED.notify_one();
        if told && !late_writes() {
            self.settle(&mut submitted, WHY_WRITES);
        } else if sizes {
            self.settle(&mut submitted, WHY_READ);
        } else if most && relay_exact() {
            // Until there are fewer, not until there are none.
            relay_wait(WHY_MOST, |line| line.lists < late_most());
        } else if most {
            self.settle(&mut submitted, WHY_MOST);
        } else {
            LINE_MOVED.notify_one();
        }
        drop(submitted);
        // Published or relay with `WINBOX_ASYNC_LAND` (default on): the helper
        // thread resets landed lists and buries retired objects on every landing
        // poke ([`late_helper`]), keeping ~2.3-3.8 ms/frame of command-allocator
        // resets off the submitting thread.
        if !helper_handles_landing(apart, relay(), LATE_HELPER_UP.load(Ordering::Acquire), async_land()) {
            let _landing = crate::timeline::span("landed lists reset and given back");
            land();
            bury(FINISHED.load(Ordering::Acquire));
        }
        AFTER_SEND.fetch_add(after.elapsed().as_nanos() as u64, Ordering::Relaxed);
        if apart || split2::check() || split2::lane_pairs() {
            split2::maybe_line();
        }
    }

    /// Sends `list`, a closed list of ours (the present's copy), as a
    /// flight ([`late_free_present`]): not waited for, settled with the
    /// others. The caller keeps the list and does not reset it before the
    /// submission whose number comes back has finished ([`FINISHED`]); 0 if
    /// it ran and was waited for after all.
    pub(super) fn execute_own(&self, list: &HostList) -> u64 {
        late_threads();
        let Some((submitted, sent)) = self.submit(&[list], &[], true, false) else {
            return 0;
        };
        let number = sent.number;
        {
            let mut line = line();
            line.joined(&sent.back, &sent.texture_back_ranges);
            let Line { line: items, lists: flying, target, .. } = &mut *line;
            *flying += 1;
            *target = *submitted;
            crate::chain::flight(*target);
            items.push(Late::Run(Flight {
                number,
                fence: *target,
                lists: Vec::new(),
                order: Vec::new(),
                card: sent.card,
                back: sent.back,
                own: sent.own,
                texture_back_ranges: sent.texture_back_ranges,
            }));
            items.extend(sent.writes.into_iter().map(|(at, what, bytes)| Late::Write(at, what, bytes)));
        }
        LATE_STATS[0].fetch_add(1, Ordering::Relaxed);
        LINE_MOVED.notify_one();
        RELAY_MOVED.notify_one();
        drop(submitted);
        number
    }

    /// [`sender`]: the rest of [`Host::submit`] for a published submission
    /// ([`split_send`]), without the submission lock.
    pub(super) fn send_published(&self, mut h: Handoff) {
        let began = std::time::Instant::now();
        let split = Split::begin_sending();
        let mut stage = crate::timeline::span("sending: copies in the card's memory");
        // The compare's results start from the beginning only when no plan
        // is out: until every flight ahead of this one has landed (those
        // published behind it have no plan yet, and only this thread sends
        // them). Ahead of it is every flight with a lower fence value, and
        // each has been sent by now, so the wait ends: the values are given
        // under the submission lock in the order of publishing, this thread
        // sends the published ones in that order, and one sent under the
        // lock (the present's copy, a submission from before the split was
        // switched on) was on the queue before the lock was let go, which is
        // before this one was published. Those hold plans too: left out,
        // their plans stayed out and the results never started again.
        if h.flown && self.card_results_low() {
            let waiting = std::time::Instant::now();
            sender_wait(|line| !line.settling && !line.line.iter().any(|l| matches!(l, Late::Run(f) if f.fence < h.fence)));
            SEND_STATS[2].fetch_add(waiting.elapsed().as_micros() as u64, Ordering::Relaxed);
        }
        let card = h.take.take().and_then(|take| self.card_record(take, None, h.flown));
        if let Some(check) = card.as_ref().and_then(|c| c.check.clone()) {
            h.lists.push(Some(check));
        }
        // The plan goes with its flight before the card can reach it.
        if let Some(card) = card {
            let mut line = line();
            match line.line.iter_mut().find_map(|l| match l {
                Late::Run(f) if f.number == h.number => Some(f),
                _ => None,
            }) {
                Some(flight) => flight.card = Some(card),
                None => fail(format_args!("a published submission is not in the line (WINBOX_SUBMIT_SPLIT)")),
            }
        }
        split.part(4);
        stage.next("sending: waiting for the heaps' records");
        let heaps_began = std::time::Instant::now();
        drop(h.heaps);
        if crate::heap_marks::on() {
            crate::heap_marks::heaps_waited(heaps_began.elapsed().as_nanos() as u64);
        }
        // The slots that waited for a texture's host copy, before the
        // lists that may read them run.
        crate::descriptor::make_waiting();
        // The slots its steps on the card fill, after the records.
        if let Some(slots) = h.slots.take() {
            stage.next("sending: the slots steps on the card fill");
            slots.write();
        }
        split.part(15);
        stage.next("sending: the lists");
        // When it runs on the card, for the timeline.
        #[cfg(feature = "diagnostics")]
        let stamp = stamps::take();
        #[cfg(feature = "diagnostics")]
        if let Some((ahead, behind)) = stamp.and_then(stamps::lists) {
            h.lists.insert(0, Some(ahead));
            h.lists.push(Some(behind));
            h.firsts.iter_mut().for_each(|first| *first += 1);
        }
        #[cfg(feature = "diagnostics")]
        let sending = crate::timeline::ticks();
        #[cfg(feature = "diagnostics")]
        if let Some([front, behind]) = self.span_lists(h.fence) {
            h.lists.insert(0, Some(front));
            h.lists.push(Some(behind));
            h.firsts.iter_mut().for_each(|first| *first += 1);
        }
        let cuts: Vec<usize> = h.parts.iter().filter_map(|&n| h.firsts.get(n).copied()).collect();
        // `WINBOX_SPLIT_CHECK=1`: the fills' upload memory as it was published.
        if let Some(fills) = h.fills.take() {
            for (dst, src, was) in fills {
                // SAFETY: the fill's upload memory, kept with its list until the flight lands.
                let now = unsafe { std::slice::from_raw_parts(dst as *const u8, was.len()) };
                if let Some((first, n)) = split2::differing(&was, now) {
                    split2::mismatch(split2::stat::MISMATCH_FILLS, || {
                        format!(
                            "submission {}: {n} of {} bytes of a fill (title memory {src:#x}) changed between publishing and sending, \
                             first at {:#x} of its upload memory",
                            h.number,
                            was.len(),
                            dst + first
                        )
                    });
                }
            }
        }
        // The blocks left on the card are made no-access here, the fence value
        // they wait for published before anything reads them.
        let _gpu_owned = crate::gpu_owned::arm(&h.gpu_owned, h.fence);
        // SAFETY: closed lists; the fence is ours, and its value was given
        // under the submission lock, in the order of this thread's sends.
        let signalled = unsafe {
            let mut from = 0;
            for to in cuts.into_iter().chain([h.lists.len()]) {
                self.queue.ExecuteCommandLists(&h.lists[from..to]);
                from = to;
            }
            self.queue.Signal(&self.fence, h.fence)
        };
        awake::sent(&self.device);
        #[cfg(feature = "diagnostics")]
        crate::timeline::sent(sending, h.fence, stamp, two_queues::title_kind() == Some(two_queues::COMPUTE));
        self.card_sent();
        if let Err(e) = signalled {
            fail(format_args!("a submission sent ahead could not be followed by a signal ({e})"));
        }
        split.part(5);
        SEND_STATS[0].fetch_add(1, Ordering::Relaxed);
        SEND_STATS[1].fetch_add(began.elapsed().as_micros() as u64, Ordering::Relaxed);
        split2::add(split2::stat::SENDER_US, began.elapsed().as_micros() as u64);
    }

    /// Waits for the card to run every flight in the air ([`late`]) and
    /// does what they left to do, as [`Host::execute`] does for one
    /// submission after its wait: the pieces their shaders wrote in copies
    /// in the card's memory are fetched and merged (each once), the ranges
    /// they declared in the other copies are compared and copied back
    /// (each byte once, whichever flights declared it), and then, in the
    /// order they were given: their bottom-of-pipe writes and the fence
    /// signals behind them. `submitted` is the submission lock's value;
    /// `why` one of the `WHY_` places. Nothing happens if nothing flies.
    ///
    /// Everything in the air is settled, never the first flights alone:
    /// the merge writes the copies' CPU side, which a flight still on the
    /// card may be writing too.
    pub(super) fn settle(&self, submitted: &mut u64, why: usize) {
        if !late() {
            return;
        }
        if watch_pipe::epoch_on() {
            watch_pipe::bump_settle_gen();
        }
        if relay() {
            // Nothing is settled here: the thread that lands flights does
            // it, in order, and this waits until nothing is in the air and
            // nothing is being landed. Every point that settled before
            // comes here, so each still sees title memory, fences and
            // bottom-of-pipe values as after a settle.
            relay_wait(why, |line| line.line.is_empty() && !line.settling);
            bury(FINISHED.load(Ordering::Acquire));
            return;
        }
        let was_working = working(true);
        let _settling = crate::timeline::span("settling flights");
        let mut counted = false;
        loop {
            let items = {
                let mut line = line();
                if line.line.is_empty() {
                    line.settling = false;
                    break;
                }
                line.settling = true;
                line.written.clear();
                line.narrow.clear();
                line.lists = 0;
                std::mem::take(&mut line.line)
            };
            let flights = items.iter().filter(|i| matches!(i, Late::Run(_))).count();
            if !counted {
                counted = true;
                LATE_STATS[1].fetch_add(1, Ordering::Relaxed);
                LATE_STATS[why].fetch_add(1, Ordering::Relaxed);
            }
            LATE_STATS[11].fetch_add(flights as u64, Ordering::Relaxed);
            if flights > 0 {
                submitting(2, flights);
                let waiting = std::time::Instant::now();
                // SAFETY: the fence and event are ours, under the
                // submission lock; `submitted` is the last value signalled.
                unsafe {
                    match self.fence.SetEventOnCompletion(*submitted, self.event) {
                        Ok(()) => {
                            working(false);
                            #[cfg(feature = "diagnostics")]
                            let _card = crate::timeline::card_wait(Some(*submitted));
                            WaitForSingleObject(self.event, INFINITE);
                            stood(waiting);
                            working(true);
                        }
                        Err(e) => tracing::warn!(error = %e, "submissions sent ahead not waited for"),
                    }
                }
                let gpu = waiting.elapsed();
                LATE_STATS[12].fetch_add(gpu.as_micros() as u64, Ordering::Relaxed);
                LATE_WAITED[why.min(10)].fetch_add(gpu.as_micros() as u64, Ordering::Relaxed);
                SUBMISSION_US[1].fetch_add(gpu.as_micros() as u64, Ordering::Relaxed);
                #[cfg(feature = "diagnostics")]
                crate::copystat::card_waited(gpu.as_micros() as u64, || {
                    format!("{flights} submissions sent ahead, settled together")
                });
                // SAFETY: a plain query.
                if unsafe { self.device.GetDeviceRemovedReason() }.is_err() {
                    let runs: Vec<&HostList> = items
                        .iter()
                        .filter_map(|i| match i {
                            Late::Run(f) => Some(f),
                            _ => None,
                        })
                        .flat_map(|f| f.order.iter().map(|&i| f.lists[i].host()))
                        .collect();
                    fail(format_args!(
                        "host GPU device removed after {flights} submissions sent ahead (WINBOX_LATE_WAIT=1) of {} lists{}{}",
                        runs.len(),
                        self.removal_data(&runs),
                        last_notes(&runs)
                    ));
                }
                submitting(3, flights);
                let copying = std::time::Instant::now();
                let mut seen = std::collections::HashSet::new();
                let mut back: Vec<Declared> = Vec::new();
                for item in &items {
                    let Late::Run(flight) = item else {
                        continue;
                    };
                    if let Some(card) = &flight.card {
                        self.card_back(card, submitted, &mut seen);
                    }
                    for (shadow, ranges) in &flight.back {
                        match back.iter_mut().find(|(s, _)| std::sync::Arc::ptr_eq(s, shadow)) {
                            Some((_, all)) => {
                                for range in ranges {
                                    if !all.contains(range) {
                                        all.push(*range);
                                    }
                                }
                            }
                            None => back.push((shadow.clone(), ranges.clone())),
                        }
                    }
                }
                hand_back(&back);
                COPY_BACK[0].fetch_add(copying.elapsed().as_micros() as u64, Ordering::Relaxed);
            }
            // In the order given: what tells the title the card is done.
            let mut last = 0;
            let mut landed = Vec::new();
            for item in items {
                match item {
                    Late::Run(mut flight) => {
                        last = flight.number;
                        for &i in &flight.order {
                            read_backs(flight.lists[i].host());
                        }
                        if let Some(card) = flight.card {
                            self.card_done(card);
                        }
                        for detached in &mut flight.lists {
                            detached.release_tables();
                            detached.release_scratch();
                        }
                        landed.push((flight.lists, flight.order));
                    }
                    Late::Write(at, what, bytes) => what.write(at as *mut u8, bytes),
                    Late::Signal(fence, value) => crate::fence::set(fence.as_this(), value),
                }
            }
            if last > 0 {
                FINISHED.store(last, Ordering::Release);
                bury(last);
            }
            line().landed.extend(landed);
        }
        if counted {
            self.log_messages();
            submitting(0, 0);
            // What was settled may be what a queue stands at, and the
            // caller may not be one that looks (a read-back, a present).
            if why != WHY_CARD_DONE {
                line().poke = true;
                LINE_MOVED.notify_one();
            }
        }
        working(was_working);
    }

    /// For a submission of `runs` that refreshes the ranges `stale` of host
    /// copies, which flights may be writing and the title wrote too
    /// ([`stale_under_flights`]): the flights land first. `ranges` are
    /// those of the submission's one asking, which is made again.
    ///
    /// With [`card_steps`] only the flights that declared them: a range of
    /// a copy nobody declared any more is refreshed like any other. What
    /// they landed is title memory written, so everything is asked and
    /// looked at again; what is left after three times waits as before.
    pub(super) fn settle_stale(
        &self,
        submitted: &mut u64,
        runs: &[&HostList],
        mut stale: Vec<(std::sync::Arc<crate::shadow::Shadow>, usize, usize)>,
        ranges: &[(usize, usize)],
    ) {
        if relay_exact() && card_steps::stage() > 0 {
            for _ in 0..3 {
                #[cfg(feature = "diagnostics")]
                blame_stale(&stale);
                relay_wait(WHY_STALE, |_| stale.iter().all(|(shadow, from, to)| !shadow.writes_pending_in(*from, *to)));
                if watch_pipe::epoch_on() {
                    watch_pipe::bump_settle_gen();
                }
                crate::askline::fresh(true);
                crate::watch::ask_once(ranges);
                crate::askline::fresh(false);
                stale = stale_under_flights(runs);
                if stale.is_empty() {
                    return;
                }
            }
        }
        #[cfg(feature = "diagnostics")]
        blame_stale(&stale);
        self.settle(submitted, WHY_STALE);
        crate::askline::fresh(true);
        crate::watch::ask_once(ranges);
        crate::askline::fresh(false);
    }

    /// [`Host::execute`], or with `late` the first half of
    /// [`Host::execute_late`]: the lists are prepared and sent, and what is
    /// to be done once they have run comes back with the submission lock
    /// still held.
    ///
    /// `parts`: the lists of `runs` at which another part begins
    /// ([`joins`]): those go to the queue in calls of their own, one after the
    /// other, as they would have.
    ///
    /// `publish` ([`split_send`], with `late`): the submission is prepared and
    /// published, and the thread that sends submissions sends it
    /// (`Sent::handoff`); else it is sent here, after every one published.
    pub(super) fn submit<'a>(
        &'a self,
        runs: &[&HostList],
        parts: &[usize],
        late: bool,
        publish: bool,
    ) -> Option<(std::sync::MutexGuard<'a, u64>, Sent)> {
        // With `WINBOX_COMING_AT_SUBMIT=1`, what the heap pass beside the
        // recording finds is waited for here, ahead of the submission lock,
        // and not at the list's close, where a recording thread waited for
        // it with the title's Close call held. Nothing reads a list's
        // refreshes before this (`joinable` and `will_meet` pass them over),
        // and its descriptors are only read once it runs.
        if coming_at_submit() {
            for list in runs {
                list.take_coming();
            }
        }
        let called = std::time::Instant::now();
        #[cfg(feature = "diagnostics")]
        crate::copystat::submission_begins();
        // One submission at a time from preparation to copy-back: snapshots
        // and the ranges shaders write are per host copy, not per submission.
        let mut stage = crate::timeline::span("submit: the submission lock");
        let mut sub_timing = (late && submission_timing()).then(|| SubmissionTiming::new(called, runs.len(), parts.len() + 1));
        let mut next = |name| {
            stage.next(name);
            if let Some(timing) = &mut sub_timing {
                timing.next(name);
            }
        };
        let mut submitted = self.submitted.lock().unwrap_or_else(|e| e.into_inner());
        // What goes to the queue from here goes behind what was published
        // (with `WINBOX_SUBMIT_SPLIT` unset nothing ever is, and this
        // returns at once).
        if !publish {
            wait_sent();
        }
        next("submit: upscaling bookkeeping");
        // Upscalings these lists recorded, in submission order: the next
        // present tags the latest (frame generation).
        for run in runs {
            let id = run.take_upscale();
            if crate::streamline::fsr::ml_active() {
                let camera = std::mem::take(&mut run.deferred().framegen_camera);
                crate::streamline::submitted(id, Some(camera));
            } else if id != 0 {
                crate::streamline::submitted(id, None);
            }
            let id = run.take_hudless();
            if id != 0 {
                crate::streamline::hudless_submitted(id);
            }
        }
        let was_working = working(true);
        submitting(1, runs.len());
        // The round of the heaps' records asked for when the title submitted
        // these lists, if that is known (`crate::heap_marks`, 0: not).
        let heaps_mark = if late { crate::heap_marks::needed() } else { 0 };
        // Else with [`heap_sync_first`]: the heaps' records begun now, beside
        // the planning of steps done on the card and the look at flights.
        let first_heaps = (late && heaps_mark == 0 && heap_sync_first()).then(crate::descriptor::begin_sync_heaps);
        let ahead = Split::begin();
        SPLIT[11].fetch_add(called.elapsed().as_nanos() as u64, Ordering::Relaxed);
        let mut batch = Batch::reused();
        // `WINBOX_SUBMIT_PIPE=1`: single-source `GetWriteWatch` collector
        // thread overlapped with `card_steps` / `sweep` below. Supersedes
        // `WINBOX_ASK_FIRST` when enabled so two threads never race `ask_once`.
        let pipe_early = late && watch_pipe::on() && crate::watch::once() && !upcheck::on();
        let mut early_watch = if pipe_early {
            batch.copy_spans(runs);
            let Batch { spans, ranges, .. } = &mut batch;
            ranges.clear();
            ranges.extend(spans.iter().filter(|s| s.0.asked_ahead()).map(|s| (s.1, s.2)));
            let first_ranges = ranges.clone();
            SPLIT[8].fetch_add(ahead.so_far(), Ordering::Relaxed);
            let ticket = watch_pipe::begin_ask_once(first_ranges);
            ahead.part(0);
            ticket
        } else {
            watch_pipe::WatchTicket::empty()
        };
        // `WINBOX_ASK_FIRST`: the submission's one asking begun now, on a
        // thread of its own, beside the planning and the look at flights
        // below; it is waited for where it was made before.
        let asked_first = (!pipe_early && late && crate::watch::first() && !upcheck::on()).then(|| {
            batch.copy_spans(runs);
            let Batch { spans, ranges, .. } = &mut batch;
            ranges.clear();
            ranges.extend(spans.iter().filter(|s| s.0.asked_ahead()).map(|s| (s.1, s.2)));
            let first_ranges = ranges.clone();
            SPLIT[8].fetch_add(ahead.so_far(), Ordering::Relaxed);
            let first = crate::watch::ask_first(first_ranges);
            ahead.part(0);
            first
        });
        // Whether flights were settled for the sweep meanwhile.
        let mut settled_for_sweep = false;
        next("submit: steps given to the card");
        // Flights in the air ([`late`]): a submission that is waited for
        // settles them first, one sent ahead only if preparing it reads
        // what they write.
        // Or the reads are done on the card, behind the flights.
        let mut own = if late { self.card_steps(runs, publish && off_line()) } else { None };
        // The slots left for the sender ([`off_line`]), taken now: the list of
        // the steps on the card is one of the submission's below.
        let later_slots = own.as_mut().and_then(card_steps::Taken::slots);
        ahead.part(12);
        next("submit: waiting for flights it reads from");
        let mut waited_for_flights = false;
        // Fills left to [`beside`].
        let mut put_beside: Vec<(usize, usize)> = Vec::new();
        if !late {
            self.settle(&mut submitted, WHY_SYNC);
        } else if own.is_none()
            && let Some(why) = late_blocked(runs)
        {
            waited_for_flights = true;
            #[cfg(feature = "diagnostics")]
            let seen = if fill_wait::on() { fill_wait::before(&line().written.clone(), runs) } else { Vec::new() };
            if relay_exact()
                && why == WHY_READ
                && let Some(steps) = beside::steps(&self.device, runs)
            {
                put_beside = steps;
            } else if relay_exact() && why == WHY_READ {
                // Only until the flights that may write what is read have
                // landed: their copy-back's end, not the card's other work.
                relay_wait(why, |line| {
                    blocked_by(line.blocking(), runs, false).is_none() && !card_steps::copied_read(&card_steps::copies(line), runs)
                });
                if watch_pipe::epoch_on() {
                    watch_pipe::bump_settle_gen();
                }
            } else {
                self.settle(&mut submitted, why);
            }
            #[cfg(feature = "diagnostics")]
            fill_wait::after(seen);
            card_steps::waited(true);
        } else if own.is_none() {
            card_steps::waited(false);
        }
        if waited_for_flights && early_watch.is_active() {
            early_watch.cancel();
        }
        ahead.part(13);
        // Descriptors the title copied into placed heaps directly, before
        // command lists that index those slots are submitted. (Begun first:
        // again after a wait for flights, whose landings wrote title memory,
        // as the round began here saw them; the first is not waited for.)
        // With a mark (`crate::heap_marks`): that round, unless the
        // submission waited for flights, whose landings came after it.
        let heaps_synced = match first_heaps {
            Some(first) if !waited_for_flights => {
                HEAP_SYNC_FIRST[0].fetch_add(1, Ordering::Relaxed);
                first
            }
            first => {
                if let Some(first) = first {
                    HEAP_SYNC_FIRST[1].fetch_add(1, Ordering::Relaxed);
                    std::mem::forget(first);
                }
                if heaps_mark != 0 && !waited_for_flights {
                    crate::descriptor::begin_sync_heaps_after(heaps_mark)
                } else {
                    crate::descriptor::begin_sync_heaps()
                }
            }
        };
        // That list runs first, and is one of the submission's from here on.
        let with: Vec<&HostList>;
        let runs = match &own {
            Some(own) => {
                with = std::iter::once(own.list()).chain(runs.iter().copied()).collect();
                &with[..]
            }
            None => runs,
        };
        let parts: Vec<usize> = parts.iter().map(|&n| n + usize::from(own.is_some())).collect();
        // The plan for two queues: the textures' states before the preludes
        // move them.
        let probe = two_queues::on().then(|| two_queues::probe(runs));
        next("submit: the sweep");
        let behind = late && flying();
        // Before this submission counts as started: what the sweep lets go
        // of is named by no list, and nothing runs now (behind flights the
        // sweep waits for a submission that finds none in the air: there is
        // one at every present).
        static SWEPT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        // With the present sent ahead, a moment with nothing in the air comes
        // when the title was slow to give the next submission (the frame a
        // sudden camera turn makes): a sweep there, on this thread and ahead
        // of the frame's submissions, let idle textures go for 40-75 ms
        // (`resource::let_go_idle`, asked for by the texture pass while the
        // card is full) and made that frame 107-163 ms instead of 93-95
        // (RTX 5070 Ti, turn benches of 2026-11-30). So it sweeps there only
        // when the sweep is due by its interval as well, as behind flights
        // (`WINBOX_SWEEP_AT_REST=1`: at every such moment, as before).
        let due = now_ms() > SWEPT.load(Ordering::Relaxed) + self.sweep_every_ms();
        if sweep_off_thread() {
            // Only a word to the sweep's thread, whatever is in the air, and
            // no settle for it: why that holds is said at [`sweeper`].
            let asked = std::time::Instant::now();
            sweep();
            sweeper::submit_side(asked.elapsed());
        } else if !behind && (due || !late_free_present() || sweep_at_rest()) {
            if upcheck::on() {
                upcheck::at_rest(self);
            }
            sweep();
            SWEPT.store(now_ms(), Ordering::Relaxed);
        } else if late_free_present()
            && now_ms() > SWEPT.load(Ordering::Relaxed) + self.sweep_every_ms()
            && sweep_ahead()
            && !upcheck::on()
        {
            sweep();
            SWEPT.store(now_ms(), Ordering::Relaxed);
        } else if late_free_present() && now_ms() > SWEPT.load(Ordering::Relaxed) + self.sweep_every_ms() {
            // With the present sent ahead nothing else brings a moment
            // with nothing in the air: one is made for the sweep.
            self.settle(&mut submitted, WHY_SYNC);
            settled_for_sweep = true;
            if early_watch.is_active() {
                early_watch.cancel();
            }
            if upcheck::on() {
                upcheck::at_rest(self);
            }
            sweep();
            SWEPT.store(now_ms(), Ordering::Relaxed);
        }
        let behind = late && flying();
        next("submit: gathering what to ask about");
        // The helpers awake from here to the end (`WINBOX_PASSES_HOT`,
        // `crate::shadow::passes_hot_us`): this submission's passes find
        // them so, the waking overlapping the asking below.
        let _hot = crate::shadow::hot();
        let this_submission = STARTED.fetch_add(1, Ordering::AcqRel) + 1;
        // The ranges shaders write are counted for it (with the relay).
        crate::shadow::preparing(this_submission);
        let started = std::time::Instant::now();
        if crate::bench::on() {
            let before = started.saturating_duration_since(called).as_micros() as u64;
            SUBMIT_BEFORE_PREP_US.fetch_add(before, Ordering::Relaxed);
        }
        ahead.part(14);
        #[cfg(feature = "diagnostics")]
        let lock = (started - called).as_micros() as u64;
        #[cfg(feature = "diagnostics")]
        crate::copystat::add(crate::copystat::C::Submissions, 1);
        let mut lists: Vec<Option<ID3D12CommandList>> = Vec::with_capacity(2 * runs.len());
        // Where each run's lists start in `lists`.
        let mut firsts = Vec::with_capacity(runs.len());
        let split = Split::begin();
        // The time a settle of flights takes inside this preparing: the
        // wait for the card and the copy-back have their own places on the
        // frame line (run 92 showed them twice, "preparing" 250 ms for 135).
        let mut settled = std::time::Duration::ZERO;
        // One write-watch asking for everything the submission refreshes
        // (`WINBOX_ASK_ONCE`): per copy, the span of its refreshed ranges.
        if crate::watch::once() {
            if (!pipe_early && asked_first.is_none()) || own.is_some() {
                batch.copy_spans(runs);
                let Batch { spans, ranges, .. } = &mut batch;
                ranges.clear();
                ranges.extend(spans.iter().filter(|s| s.0.asked_ahead()).map(|s| (s.1, s.2)));
            }
            SPLIT[8].fetch_add(split.so_far(), Ordering::Relaxed);
            next("submit: asking the write watch");
            if pipe_early {
                watch_pipe::finish_early_watch(early_watch, &batch.ranges, own.is_none(), waited_for_flights, settled_for_sweep);
            } else {
                match asked_first {
                    // Begun beside the first steps: waited for here. Made again,
                    // whole, if flights were waited for or settled since (what
                    // they landed is title memory written); else only what it
                    // does not hold is asked: the ranges of the list of steps
                    // done on the card, which was made after it.
                    Some(first) => {
                        first.wait();
                        ASKED_FIRST[0].fetch_add(1, Ordering::Relaxed);
                        if waited_for_flights || settled_for_sweep {
                            ASKED_FIRST[1].fetch_add(1, Ordering::Relaxed);
                            crate::watch::ask_once(&batch.ranges);
                        } else if own.is_some() && crate::watch::ask_more(&batch.ranges) {
                            ASKED_FIRST[2].fetch_add(1, Ordering::Relaxed);
                        }
                    }
                    None => {
                        // (Rule 5 of `crate::askline`: what flights landed
                        // is asked here, whole.)
                        crate::askline::fresh(waited_for_flights || settled_for_sweep);
                        crate::watch::ask_once(&batch.ranges);
                        crate::askline::fresh(false);
                    }
                }
            }
            split.part(0);
            next("submit: title bytes under flights' writes");
            // Behind flights: the title wrote memory that a flight's shaders
            // may write too, and this submission refreshes it. The flights
            // are settled, and the asking made again: the copy-back wrote
            // title memory, which other copies of it must see.
            if upcheck::on() {
                upcheck::order(runs);
                if behind {
                    upcheck::reads(runs);
                }
            }
            let stale = if behind { batch.stale_under_flights() } else { Vec::new() };
            if !stale.is_empty() {
                let settling = std::time::Instant::now();
                self.settle_stale(&mut submitted, runs, stale, &batch.ranges);
                settled += settling.elapsed();
            }
        } else if behind && !stale_under_flights(runs).is_empty() {
            let settling = std::time::Instant::now();
            self.settle(&mut submitted, WHY_STALE);
            settled += settling.elapsed();
        }
        split.part(1);
        // What flights in the air may write.
        let air = line().written.clone();
        // `WINBOX_SEND_ONEPASS`: the send memory the refreshes write what
        // they change into, as well as into the copies' CPU sides.
        send::onepass_open(self);
        next("submit: refreshes ahead of writes");
        if refresh_front() {
            batch.refresh_front(runs, &parts);
        } else if ahead_of_writes() {
            batch.refresh_ahead(runs, |list, i| own.as_ref().is_some_and(|own| own.takes(list, i)));
        }
        next("submit: the lists' steps");
        batch.forwards = place::forwards(&air, runs);
        let mut pending_preludes: Vec<(usize, PreludeJob)> = Vec::new();
        // Whether a list ahead in the submission writes title memory in
        // place from shaders ([`card_copy`]).
        let mut card_wait = false;
        for (run_idx, list) in runs.iter().enumerate() {
            let prelude_uploads = list.has_prelude_uploads.load(Ordering::Relaxed);
            if prelude_uploads {
                batch.flush_copy();
            }
            list.run_deferred(&mut batch, &air, run_idx, |i| {
                own.as_ref().is_some_and(|own| own.takes(list, i)) || beside::has(&put_beside, list, i)
            });
            if prelude_uploads {
                batch.flush_copy();
            }
            // (None unless `WINBOX_PRELUDE_UPLOADS=1`.)
            let uploads = list.prelude_uploads(&mut batch);
            if let Some(plan) = list.prepare_prelude(uploads, this_submission, card_wait) {
                pending_preludes.push((run_idx, PreludeJob { list: *list, plan }));
            }
            card_wait |= list.card_written_any();
        }
        let recorded = record_preludes(&pending_preludes);
        let mut recorded_iter = pending_preludes.into_iter().zip(recorded).peekable();
        for (run_idx, list) in runs.iter().enumerate() {
            firsts.push(lists.len());
            if let Some((_, prelude)) = recorded_iter.next_if(|((idx, _), _)| *idx == run_idx)
                && let Some(prelude) = prelude
            {
                lists.push(Some(prelude));
            }
            lists.push(list.list.cast().ok());
        }
        batch.fill();
        next("submit: the last refreshes");
        batch.flush();
        crate::watch::ask_once_end();
        split.part(2);
        next("submit: snapshots");
        // The snapshots of the ranges shaders may write, if they were left
        // for now (`crate::shadow::wide_back`): the refreshes are done, the
        // lists have not gone to the card.
        // (With `WINBOX_SNAP_BESIDE=1` on the kept threads, while this one
        // goes on to the copies in the card's memory.)
        #[cfg(feature = "diagnostics")]
        let snapshots = std::time::Instant::now();
        let mut snapping = None;
        if snap_beside() {
            snapping = Some(crate::shadow::snapshots_beside());
        } else {
            crate::shadow::take_snapshots();
        }
        #[cfg(feature = "diagnostics")]
        crate::copystat::add(crate::copystat::C::SnapshotUs, snapshots.elapsed().as_micros() as u64);
        // Waits for the snapshots; its time is counted with theirs.
        let snapped = |snapping: &mut Option<crate::shadow::Beside>| {
            if let Some(snapping) = snapping.take() {
                #[cfg(feature = "diagnostics")]
                let waiting = std::time::Instant::now();
                snapping.join();
                #[cfg(feature = "diagnostics")]
                crate::copystat::add(crate::copystat::C::SnapshotUs, waiting.elapsed().as_micros() as u64);
            }
        };
        split.part(3);
        next("submit: copies in the card's memory");
        // Copies in the card's memory: what changed on their CPU side goes
        // up ahead of the lists, and a compare of what the shaders may
        // write follows them in the same submission.
        let flown = late && relay();
        // `WINBOX_SUBMIT_SPLIT`: fills left for later and blocks left on the
        // card go with the submission only when it is sent here ([`split2`],
        // cases 1 and 3): with mode 2 such a submission is not published, and
        // is sent here behind every one published; with mode 1 the check counts
        // them.
        let put_off_fills = own.as_ref().is_some_and(|own| !own.put_off().is_empty());
        let kept = if publish {
            split2::keep_before_take(!put_beside.is_empty(), put_off_fills, !batch.gpu_owned.is_empty() && crate::gpu_owned::on())
        } else {
            None
        };
        let publish = match kept {
            Some(why) if split2::on() => {
                split2::add(split2::stat::KEPT + why as usize, 1);
                wait_sent();
                false
            }
            Some(why) => {
                if split2::check() {
                    let stat = if why == split2::Keep::GpuOwned { split2::stat::ARMED_LATE } else { split2::stat::DROPPED_FILLS };
                    split2::mismatch(stat, || match why {
                        split2::Keep::GpuOwned => format!(
                            "submission {this_submission}: {} blocks left on the card are armed by the sender, after it was published",
                            batch.gpu_owned.len()
                        ),
                        _ => format!(
                            "submission {this_submission}: its fills left for later ({why:?}) are never made: it is published, and only \
                             the sending here makes them"
                        ),
                    });
                }
                publish
            }
            None => publish,
        };
        // (Published: the thread that sends it waits, for the flights it sent.)
        if flown && !publish && self.card_results_low() {
            snapped(&mut snapping);
            let settling = std::time::Instant::now();
            self.settle(&mut submitted, WHY_MOST);
            settled += settling.elapsed();
        }
        // What shaders may write through views they pick: last, so that no
        // refresh of this submission leaves it alone.
        let picked = crate::picked::declare(runs);
        for (shadow, at, len) in &picked.written {
            shadow.writing(*at, *len);
        }
        let declared = batch.take_declared();
        // Published: what goes up is taken here, before the next
        // submission's steps and refreshes write the CPU sides ([`send`]);
        // the list that sends it is recorded by the thread that sends.
        let (mut card, mut take) = if publish {
            (None, self.card_take(&declared, &picked, Some(&mut *QUEUE_ORDER.lock().unwrap_or_else(|e| e.into_inner()))))
        } else {
            (self.card_before(&declared, &picked, flown), None)
        };
        // (Before anything writes the copies again.)
        snapped(&mut snapping);
        // `WINBOX_SEND_BESIDE=1` copies `Shadow::data` asynchronously in `card_take`;
        // join it before `placed_copy` or the next submission mutates those CPU sides.
        if let Some(own) = take.as_ref().and_then(|t| t.own.as_ref()) {
            own.copied();
        }
        // Mode 2: a take with bytes to send and no memory of its own for them is
        // recorded now, by this thread, before the next submission's refreshes
        // write the CPU sides it reads ([`split2`], case 2): behind every one
        // published (its number is above theirs), as the sender would have, and
        // the submission is sent here.
        let own_none = publish
            && split2::on()
            && take.as_ref().is_some_and(|t| t.own.is_none() && t.dirty.iter().any(|(_, r)| !r.is_empty()));
        let publish = match split2::keep_after_take(own_none) {
            Some(_) => {
                split2::add(split2::stat::KEPT + split2::Keep::OwnNone as usize, 1);
                wait_sent();
                if flown && self.card_results_low() {
                    // (As the sender: until the flights ahead have landed. This
                    // one is not in the line yet; every one there is ahead.)
                    sender_wait(|line| !line.settling && !line.line.iter().any(|l| matches!(l, Late::Run(_))));
                }
                card = take.take().and_then(|t| self.card_record(t, None, flown));
                false
            }
            _ => publish,
        };
        if let Some(probe) = probe {
            let finished = FINISHED.load(Ordering::Acquire);
            let carded = card.is_some() || take.is_some();
            two_queues::place(probe, this_submission, carded, own.is_some(), runs.len(), finished);
        }
        // The sends are taken: from here on the references hold what the
        // copies in the lists put.
        for (shadow, at, bytes) in batch.placed.drain(..) {
            shadow.placed_copy(at, &bytes);
        }
        if let Some(check) = card.as_ref().and_then(|c| c.check.clone()) {
            lists.push(Some(check));
        }
        split.part(4);
        // `WINBOX_LANE_PAIRS=1`: what this preparing read and wrote ([`split2::Touch`]).
        if late && split2::lane_pairs() {
            let mut touch = split2::Touch {
                unknown: waited_for_flights || settled_for_sweep || !settled.is_zero() || own.is_some() || !put_beside.is_empty(),
                ..Default::default()
            };
            for list in runs {
                for step in &list.deferred().copies {
                    match step {
                        Step::Refresh(shadow, ..) | Step::GpuWrite(shadow, ..) | Step::GpuOwned(shadow, ..) => {
                            touch.copies.push(std::sync::Arc::as_ptr(shadow) as usize);
                        }
                        Step::Texture(staging) => touch.copies.push(std::sync::Arc::as_ptr(staging) as usize),
                        Step::Copy(..) | Step::Run(_) | Step::Placed(_) => touch.title_writes = true,
                        Step::Fill(..) | Step::Host(..) | Step::Plane(..) => touch.title_reads = true,
                    }
                }
            }
            for (shadow, _) in &declared {
                touch.copies.push(std::sync::Arc::as_ptr(shadow) as usize);
            }
            split2::note_pair(touch.seal(), started.elapsed().as_micros() as u64);
        }
        if late {
            split2::add(split2::stat::SUBMISSIONS, 1);
            split2::add(split2::stat::PREP_US, started.elapsed().saturating_sub(settled).as_micros() as u64);
        }
        if publish {
            split2::add(split2::stat::PUBLISHED, 1);
            // `WINBOX_SPLIT_CHECK=1`: the fills made on the CPU, as published,
            // to be compared with what the card is given (up to 8 MiB).
            let fills = split2::check().then(|| {
                let mut fills = Vec::new();
                let mut total = 0usize;
                for list in runs {
                    for (i, step) in list.deferred().copies.iter().enumerate() {
                        if let &Step::Fill(dst, src, len, _) = step
                            && !own.as_ref().is_some_and(|own| own.takes(list, i))
                            && !beside::has(&put_beside, list, i)
                            && total + len <= 8 << 20
                        {
                            total += len;
                            // SAFETY: the fill's upload memory, `len` bytes, written by now.
                            fills.push((dst, src, unsafe { std::slice::from_raw_parts(dst as *const u8, len) }.to_vec()));
                        }
                    }
                }
                fills
            });
            // Its fence value now, under the lock: what is sent later, by
            // any thread, signals a higher one.
            *submitted += 1;
            let back = crate::picked::with(declared, &picked.written);
            let mut texture_back_ranges = Vec::new();
            for list in runs {
                texture_back_ranges.extend(list.deferred().texture_backs.iter().map(crate::texback::Back::range));
            }
            let writes = runs.iter().flat_map(|l| l.deferred().writes.clone()).collect();
            SUBMISSION_US[0].fetch_add(started.elapsed().saturating_sub(settled).as_micros() as u64, Ordering::Relaxed);
            submitting(0, 0);
            #[cfg(feature = "diagnostics")]
            crate::copystat::submission_ends(lock);
            let handoff = Handoff {
                number: this_submission,
                fence: *submitted,
                lists,
                firsts,
                parts,
                take,
                flown,
                gpu_owned: std::mem::take(&mut batch.gpu_owned),
                heaps: heaps_synced,
                slots: later_slots,
                fills,
            };
            let sent = Sent {
                number: this_submission,
                card: None,
                back,
                own,
                texture_back_ranges,
                writes,
                handoff: Some(Box::new(handoff)),
            };
            batch.give_back();
            working(was_working);
            return Some((submitted, sent));
        }
        next("submit: waiting for the heaps' records");
        let heaps_began = std::time::Instant::now();
        drop(heaps_synced);
        if crate::heap_marks::on() {
            crate::heap_marks::heaps_waited(heaps_began.elapsed().as_nanos() as u64);
        }
        // The slots that waited for a texture's host copy, before the
        // lists that may read them run.
        crate::descriptor::make_waiting();
        // The slots its steps on the card fill, if they were left for the
        // sender and the submission was kept here after all ([`split2`]):
        // after the records, as the sender writes them.
        if let Some(slots) = later_slots {
            slots.write();
        }
        split.part(15);
        let prepared = std::time::Instant::now();
        next("submit: sending");
        // When it runs on the card, for the timeline.
        #[cfg(feature = "diagnostics")]
        let stamp = stamps::take();
        #[cfg(feature = "diagnostics")]
        if let Some((ahead, behind)) = stamp.and_then(stamps::lists) {
            lists.insert(0, Some(ahead));
            lists.push(Some(behind));
            firsts.iter_mut().for_each(|first| *first += 1);
        }
        #[cfg(feature = "diagnostics")]
        let sending = crate::timeline::ticks();
        if late {
            *submitted += 1;
            #[cfg(feature = "diagnostics")]
            if let Some([front, behind]) = self.span_lists(*submitted) {
                lists.insert(0, Some(front));
                lists.push(Some(behind));
                firsts.iter_mut().for_each(|first| *first += 1);
            }
            let cuts: Vec<usize> = parts.iter().filter_map(|&n| firsts.get(n).copied()).collect();
            // Fills on learned pages, done when the card gets here
            // ([`card_steps::put_off`]).
            if let Some(fills) = own.as_ref().map(|own| own.put_off()).filter(|fills| !fills.is_empty())
                && let Some((fence, value)) = card_steps::put_off::send(&self.device, &self.fence, *submitted - 1, fills)
            {
                // SAFETY: a live fence its thread always signals.
                let _ = unsafe { self.queue.Wait(&fence, value) };
            }
            if !put_beside.is_empty() {
                beside::send(&self.device, &self.queue, runs, &put_beside);
            }
            // SAFETY: closed lists; the fence is ours.
            let signalled = unsafe {
                // Before the first list runs: the blocks are no-access, and
                // the fence value they wait for is `*submitted`.
                let _gpu_owned = crate::gpu_owned::arm(&batch.gpu_owned, *submitted);
                let mut from = 0;
                for to in cuts.into_iter().chain([lists.len()]) {
                    before_send(&self.queue);
                    self.queue.ExecuteCommandLists(&lists[from..to]);
                    from = to;
                }
                self.queue.Signal(&self.fence, *submitted)
            };
            awake::sent(&self.device);
            #[cfg(feature = "diagnostics")]
            crate::timeline::sent(sending, *submitted, stamp, two_queues::title_kind() == Some(two_queues::COMPUTE));
            self.card_sent();
            next("submit: noting what is in the air");
            if let Err(e) = signalled {
                fail(format_args!("a submission sent ahead could not be followed by a signal ({e})"));
            }
            split.part(5);
            let back = crate::picked::with(declared, &picked.written);
            let mut texture_back_ranges = Vec::new();
            for list in runs {
                texture_back_ranges.extend(list.deferred().texture_backs.iter().map(crate::texback::Back::range));
            }
            let writes = runs.iter().flat_map(|l| l.deferred().writes.clone()).collect();
            SUBMISSION_US[0].fetch_add((prepared - started).saturating_sub(settled).as_micros() as u64, Ordering::Relaxed);
            submitting(0, 0);
            #[cfg(feature = "diagnostics")]
            crate::copystat::submission_ends(lock);
            let sent = Sent {
                number: this_submission,
                card,
                back,
                own,
                texture_back_ranges,
                writes,
                handoff: None,
            };
            batch.give_back();
            working(was_working);
            return Some((submitted, sent));
        }
        // Diagnostics: each list on its own, timed (`WINBOX_GPU_TIMING`).
        #[cfg(feature = "diagnostics")]
        let groups: Vec<&[Option<ID3D12CommandList>]> = if self::timing() {
            firsts
                .iter()
                .zip(firsts.iter().skip(1).chain([&lists.len()]))
                .map(|(&a, &b)| &lists[a..b])
                .collect()
        } else {
            vec![&lists[..]]
        };
        #[cfg(not(feature = "diagnostics"))]
        let groups = [&lists[..]];
        submitting(2, runs.len());
        // The blocks are made no-access before the first group runs; their
        // readbacks wait for the last group's fence value, which this
        // submission is about to signal.
        let _gpu_owned = crate::gpu_owned::arm(&batch.gpu_owned, *submitted + groups.len() as u64);
        for (i, group) in groups.iter().enumerate() {
            *submitted += 1;
            let started = std::time::Instant::now();
            // SAFETY: closed lists; the fence and event are ours.
            unsafe {
                before_send(&self.queue);
                self.queue.ExecuteCommandLists(group);
                self.card_sent();
                if let Err(e) = self.queue.Signal(&self.fence, *submitted) {
                    fail(format_args!("host submission could not be followed by a fence signal ({e})"));
                }
                #[cfg(feature = "diagnostics")]
                crate::timeline::sent(sending, *submitted, stamp, two_queues::title_kind() == Some(two_queues::COMPUTE));
                working(false);
                {
                    #[cfg(feature = "diagnostics")]
                    let _card = crate::timeline::card_wait(Some(*submitted));
                    wait_host_fence(&self.fence, *submitted, self.event, "host submission");
                }
                stood(started);
                working(true);
            }
            // With timing on each group is one of `runs` (and the compare
            // of copies in the card's memory, with the last): every
            // command's time on the card goes to the sums by pipeline.
            #[cfg(feature = "diagnostics")]
            if self::timing() {
                // SAFETY: a plain query.
                let frequency = unsafe { self.queue.GetTimestampFrequency() }.unwrap_or(1);
                for (ms, op) in runs[i].slowest(frequency, usize::MAX) {
                    crate::copystat::command_took(&op, ms);
                }
            }
            // A submission of one list was never named here (`groups.len()
            // > 1` was the test): the two 50 ms lists of the gameplay
            // frame, each a submission of its own, printed nothing.
            #[cfg(feature = "diagnostics")]
            if self::timing() && started.elapsed() > std::time::Duration::from_millis(50) {
                // SAFETY: a plain query.
                let frequency = unsafe { self.queue.GetTimestampFrequency() }.unwrap_or(1);
                let commands = runs[i].notes.lock().unwrap_or_else(|e| e.into_inner()).len();
                tracing::warn!(ms = started.elapsed().as_millis(), commands, "slow host list");
                for (ms, op) in runs[i].slowest(frequency, 6) {
                    tracing::warn!("slow list command, {ms:.1} ms: {op}");
                }
            }
            let _ = (i, started);
        }
        let _ = &firsts;
        let gpu = prepared.elapsed();
        SUBMISSION_US[0].fetch_add((prepared - started).as_micros() as u64, Ordering::Relaxed);
        SUBMISSION_US[1].fetch_add(gpu.as_micros() as u64, Ordering::Relaxed);
        #[cfg(feature = "diagnostics")]
        crate::copystat::card_waited(gpu.as_micros() as u64, || {
            let pipelines: std::collections::BTreeSet<String> = runs
                .iter()
                .flat_map(|l| l.pipelines.lock().unwrap_or_else(|e| e.into_inner()).clone())
                .collect();
            let text = format!("{} lists, pipelines {pipelines:?}", runs.len());
            text.chars().take(1200).collect()
        });
        // The host resets a device whose submission runs for about 2 s.
        if gpu > std::time::Duration::from_millis(250) {
            let pipelines: std::collections::BTreeSet<String> = runs
                .iter()
                .flat_map(|l| l.pipelines.lock().unwrap_or_else(|e| e.into_inner()).clone())
                .collect();
            tracing::warn!(ms = gpu.as_millis(), lists = runs.len(), ?pipelines, "slow host submission");
        }
        // SAFETY: a plain query.
        if unsafe { self.device.GetDeviceRemovedReason() }.is_err() {
            fail(format_args!(
                "host GPU device removed after a submission of {} lists{}{}",
                runs.len(),
                self.removal_data(runs),
                last_notes(runs)
            ));
        }
        FINISHED.store(this_submission, Ordering::Release);
        bury(this_submission);
        submitting(3, runs.len());
        next("submit: copying back");
        // What shaders wrote goes back before the bottom-of-pipe writes,
        // which tell the title the GPU is done; each range once per
        // submission, however many dispatches declared it (the world's
        // passes declare the same big ranges dozens of times).
        let copying = std::time::Instant::now();
        // For copies in the card's memory the compare has run there: the
        // pieces that differ are fetched and merged.
        if let Some(card) = &card {
            self.card_back(card, &mut submitted, &mut std::collections::HashSet::new());
        }
        let back = crate::picked::with(declared, &picked.written);
        hand_back(&back);
        if let Some(card) = card {
            self.card_done(card);
        }
        #[cfg(feature = "diagnostics")]
        if !back.is_empty() {
            crate::copystat::add(crate::copystat::C::BackSubmissions, 1);
        }
        // Nothing of this submission goes back to the title: no range of
        // shader writes, no value written when it is done. The wait for
        // such a one is only for order and for what the card still holds.
        #[cfg(feature = "diagnostics")]
        if back.is_empty() && runs.iter().all(|l| l.deferred().writes.is_empty()) {
            use crate::copystat::{C, add};
            add(C::NothingBack, 1);
            add(C::NothingBackUs, gpu.as_micros() as u64);
        }
        COPY_BACK[0].fetch_add(copying.elapsed().as_micros() as u64, Ordering::Relaxed);
        for list in runs {
            // Read backs first: a value written at the bottom of the pipe
            // may be what tells the title that they are there.
            read_backs(list);
            for &(at, what, bytes) in &list.deferred().writes {
                what.write(at as *mut u8, bytes);
            }
        }
        self.log_messages();
        submitting(0, 0);
        #[cfg(feature = "diagnostics")]
        crate::copystat::submission_ends(lock);
        // With the relay: nothing is in the air now, so no fetch still to
        // be merged is older than the sends to card copies so far, and
        // their notes can go.
        if relay() {
            crate::shadow::relay_fetched(*QUEUE_ORDER.lock().unwrap_or_else(|e| e.into_inner()));
        }
        batch.give_back();
        working(was_working);
        None
    }

    /// With `WINBOX_D3D12_DRED`: the faulting address and the allocations
    /// it lies in (by the names we give them) or the title memory copy just
    /// below it; for each list that did not finish, the command it stopped
    /// at and what the draws and dispatches in flight there run (or, in
    /// lists that never started, the pipelines they bind).
    pub(super) fn removal_data(&self, runs: &[&HostList]) -> String {
        let Ok(dred) = self.device.cast::<ID3D12DeviceRemovedExtendedData1>() else {
            return String::new();
        };
        let mut text = String::new();
        let mut fault_va = None;
        // SAFETY: the outputs are the runtime's, valid while the device
        // lives; nodes are walked as linked, histories have their counts.
        unsafe {
            if let Ok(fault) = dred.GetPageFaultAllocationOutput1()
                && fault.PageFaultVA != 0
            {
                let va = fault.PageFaultVA;
                fault_va = Some(va);
                text.push_str(&format!("; page fault at {va:#x}"));
                for (what, head) in [
                    ("inside", fault.pHeadExistingAllocationNode),
                    ("inside freed", fault.pHeadRecentFreedAllocationNode),
                ] {
                    let mut names = Vec::new();
                    let mut node = head;
                    while let Some(n) = node.as_ref()
                        && names.len() < 8
                    {
                        let name = if n.ObjectNameW.is_null() {
                            "unnamed".to_owned()
                        } else {
                            n.ObjectNameW.to_string().unwrap_or_default()
                        };
                        names.push(format!("{name} (type {})", n.AllocationType.0));
                        node = n.pNext;
                    }
                    if !names.is_empty() {
                        text.push_str(&format!("; {what} {names:?}"));
                    }
                }
                text.push_str(&crate::shadow::near(va));
                text.push_str(&crate::descriptor::host::near_heaps(va));
                #[cfg(feature = "diagnostics")]
                text.push_str(&crate::book::at_loss(va));
            }
            // The plain output: the extended one (with marker texts) came
            // back without stopped lists on this host.
            if dred_faults() {
                return text;
            }
            let crumbs = match dred.GetAutoBreadcrumbsOutput() {
                Ok(crumbs) => crumbs,
                Err(e) => {
                    text.push_str(&format!("; no breadcrumbs ({e})"));
                    return text;
                }
            };
            // Every list's progress (done/count), in the runtime's order.
            let mut progress = Vec::new();
            let mut node = crumbs.pHeadAutoBreadcrumbNode;
            while let Some(p) = node.as_ref() {
                let done = p.pLastBreadcrumbValue.as_ref().copied().unwrap_or(0);
                let ours = p.pCommandList.as_ref().map(|l| l.as_raw());
                let index = runs.iter().position(|r| Some(r.list.as_raw()) == ours);
                progress.push(format!("{done}/{} {index:?}", p.BreadcrumbCount));
                node = p.pNext;
            }
            text.push_str(&format!("; breadcrumbs (done/count, list) {progress:?}"));
            let mut plain = crumbs.pHeadAutoBreadcrumbNode;
            while let Some(p) = plain.as_ref() {
                let done = p.pLastBreadcrumbValue.as_ref().copied().unwrap_or(0);
                if done < p.BreadcrumbCount && !p.pCommandHistory.is_null() {
                    let history =
                        std::slice::from_raw_parts(p.pCommandHistory, p.BreadcrumbCount as usize);
                    text.push_str(&format!(
                        "; a list stopped at command {done} of {} (op {})",
                        p.BreadcrumbCount, history[done as usize].0
                    ));
                    let list = p.pCommandList.as_ref().map(|l| l.as_raw());
                    let run = runs.iter().find(|r| Some(r.list.as_raw()) == list);
                    let named = [
                        (!p.pCommandListDebugNameW.is_null()).then(|| p.pCommandListDebugNameW.to_string().unwrap_or_default()),
                        (!p.pCommandListDebugNameA.is_null()).then(|| {
                            std::ffi::CStr::from_ptr(p.pCommandListDebugNameA.cast()).to_string_lossy().into_owned()
                        }),
                    ]
                    .into_iter()
                    .flatten()
                    .next()
                    .unwrap_or_default();
                    text.push_str(&format!(" of \"{named}\""));
                    // Not one of the caller's: by the name.
                    #[cfg(feature = "diagnostics")]
                    let by_name = list_number(&named).and_then(|n| {
                        let all = LIST_NOTES.lock().unwrap_or_else(|e| e.into_inner());
                        all.get(&n).map(|(notes, pipelines, _)| (notes.upgrade(), pipelines.upgrade()))
                    });
                    #[cfg(feature = "diagnostics")]
                    let indirects = run.map(|r| r.indirects.clone()).or_else(|| {
                        let n = list_number(&named)?;
                        LIST_NOTES.lock().unwrap_or_else(|e| e.into_inner()).get(&n)?.2.upgrade()
                    });
                    #[cfg(not(feature = "diagnostics"))]
                    #[allow(clippy::type_complexity)]
                    let by_name: Option<(Option<()>, Option<std::sync::Arc<Mutex<std::collections::BTreeSet<String>>>>)> = None;
                    #[cfg(feature = "diagnostics")]
                    let noted = run.map(|r| r.notes.clone()).or_else(|| by_name.as_ref().and_then(|b| b.0.clone()));
                    let bound = run.map(|r| r.pipelines.clone()).or_else(|| by_name.as_ref().and_then(|b| b.1.clone()));
                    // The k-th marker command is the k-th note.
                    #[cfg(feature = "diagnostics")]
                    let markers: Vec<(u32, String)> = noted.map_or_else(Vec::new, |notes| {
                        let notes = notes.lock().unwrap_or_else(|e| e.into_inner());
                        history
                            .iter()
                            .enumerate()
                            .filter(|(_, op)| **op == D3D12_AUTO_BREADCRUMB_OP_SETMARKER)
                            .zip(notes.iter())
                            .map(|((at, _), (note, range))| {
                                let place = fault_va.zip(*range).map(|(va, r)| fault_in(va, r));
                                (at as u32, format!("{note}{}", place.unwrap_or_default()))
                            })
                            .collect()
                    });
                    #[cfg(not(feature = "diagnostics"))]
                    let markers: Vec<(u32, String)> = Vec::new();
                    #[cfg(not(feature = "diagnostics"))]
                    let _ = fault_va;
                    if done > 0 {
                        text.push_str(&in_flight(history, &markers, done as usize));
                    }
                    #[cfg(feature = "diagnostics")]
                    if let Some(indirects) = indirects {
                        text.push_str(&indirects_around(history, done as usize, &indirects));
                    }
                    // (Without markers a list that stopped midway says what
                    // it may have been at only by what it binds.)
                    if (done == 0 || markers.is_empty())
                        && let Some(bound) = bound
                    {
                        let pipelines = bound.lock().unwrap_or_else(|e| e.into_inner());
                        text.push_str(&format!(", its pipelines {pipelines:?}"));
                    }
                }
                plain = p.pNext;
            }
        }
        text
    }

    /// Ticks a second of the queue's timestamps; 0 if it has none
    /// (`crate::cardmeter`).
    pub(crate) fn timestamp_frequency(&self) -> u64 {
        // SAFETY: a plain query.
        unsafe { self.queue.GetTimestampFrequency() }.unwrap_or(0)
    }

    /// Moves the debug layer's messages into our log; returns the first
    /// error among them.
    pub(crate) fn log_messages(&self) -> Option<String> {
        let Some(queue) = &self.messages else {
            return None;
        };
        let mut first_error = None;
        // SAFETY: each message is read into a buffer of the size the queue
        // reports, then the queue is emptied.
        unsafe {
            for i in 0..queue.GetNumStoredMessages() {
                let mut size = 0;
                if queue.GetMessage(i, None, &mut size).is_err() || size == 0 {
                    continue;
                }
                let mut buffer = vec![0u64; size.div_ceil(8)];
                let message = buffer.as_mut_ptr().cast::<D3D12_MESSAGE>();
                if queue.GetMessage(i, Some(message), &mut size).is_ok() {
                    let m = &*message;
                    let text = std::slice::from_raw_parts(m.pDescription, m.DescriptionByteLength);
                    let text = String::from_utf8_lossy(text);
                    let text = text.trim_end_matches('\0');
                    tracing::warn!(id = m.ID.0, severity = m.Severity.0, "D3D12: {text}");
                    if m.Severity.0 <= D3D12_MESSAGE_SEVERITY_ERROR.0 && first_error.is_none() {
                        first_error = Some(text.to_owned());
                    }
                }
            }
            queue.ClearStoredMessages();
        }
        first_error
    }

    /// A host render target view of `resource`, valid until it is recorded.
    pub(crate) fn rtv(
        &self,
        resource: Option<&ID3D12Resource>,
        desc: Option<&D3D12_RENDER_TARGET_VIEW_DESC>,
    ) -> D3D12_CPU_DESCRIPTOR_HANDLE {
        let slot = self.next_rtv.fetch_add(1, Ordering::Relaxed) % RTV_RING;
        if let (Some(r), Some(d)) = (resource, desc) {
            // SAFETY: a live resource.
            let own = unsafe { r.GetDesc() }.Format.0 as u32;
            crate::resource::note_cast("render target", own, d.Format.0 as u32);
        }
        // SAFETY: a slot of our heap and a live resource, or none with a
        // description (a typed null view).
        unsafe {
            let handle = D3D12_CPU_DESCRIPTOR_HANDLE {
                ptr: self.rtv_start + (slot * self.rtv_size) as usize,
            };
            self.device
                .CreateRenderTargetView(resource, desc.map(|d| d as *const _), handle);
            handle
        }
    }

    /// A host depth view of `resource`, valid until it is recorded.
    pub(crate) fn dsv(
        &self,
        resource: &ID3D12Resource,
        desc: Option<&D3D12_DEPTH_STENCIL_VIEW_DESC>,
    ) -> D3D12_CPU_DESCRIPTOR_HANDLE {
        let slot = self.next_dsv.fetch_add(1, Ordering::Relaxed) % RTV_RING;
        // SAFETY: a slot of our heap and a live resource.
        unsafe {
            let handle = D3D12_CPU_DESCRIPTOR_HANDLE {
                ptr: self.dsv_start + (slot * self.dsv_size) as usize,
            };
            self.device
                .CreateDepthStencilView(resource, desc.map(|d| d as *const _), handle);
            handle
        }
    }

    /// 1-descriptor shader-visible CBV/SRV/UAV fallback heap for directly-indexed root signatures.
    pub(crate) fn fallback_view_heap(&self) -> Option<&ID3D12DescriptorHeap> {
        self.fallback_view
            .get_or_init(|| {
                // SAFETY: plain 1-descriptor shader-visible heap + null SRV initialization.
                unsafe {
                    let heap: ID3D12DescriptorHeap = self
                        .device
                        .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                            Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                            NumDescriptors: 1,
                            Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                            NodeMask: 0,
                        })
                        .ok()?;
                    let desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
                        Format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R32_UINT,
                        ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
                        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                        Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                            Buffer: D3D12_BUFFER_SRV::default(),
                        },
                    };
                    self.device.CreateShaderResourceView(
                        None,
                        Some(&desc),
                        heap.GetCPUDescriptorHandleForHeapStart(),
                    );
                    Some(heap)
                }
            })
            .as_ref()
    }

    /// 1-descriptor shader-visible Sampler fallback heap for directly-indexed root signatures.
    pub(crate) fn fallback_sampler_heap(&self) -> Option<&ID3D12DescriptorHeap> {
        self.fallback_sampler
            .get_or_init(|| {
                // SAFETY: plain 1-descriptor shader-visible sampler heap initialization.
                unsafe {
                    let heap: ID3D12DescriptorHeap = self
                        .device
                        .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                            Type: D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER,
                            NumDescriptors: 1,
                            Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                            NodeMask: 0,
                        })
                        .ok()?;
                    let desc = D3D12_SAMPLER_DESC {
                        Filter: D3D12_FILTER_MIN_MAG_MIP_POINT,
                        AddressU: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
                        AddressV: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
                        AddressW: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
                        MaxLOD: f32::MAX,
                        ..Default::default()
                    };
                    self.device
                        .CreateSampler(&desc, heap.GetCPUDescriptorHandleForHeapStart());
                    Some(heap)
                }
            })
            .as_ref()
    }
}
