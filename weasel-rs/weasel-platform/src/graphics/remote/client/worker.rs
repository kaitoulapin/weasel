//! Background rendering connection callback and transport loop.
use super::connection::{authenticate, expected_renderer, open_renderer_pipe, renderer_has_exited};
use super::*;

pub(super) struct Context {
    pub(super) module: usize,
    pub(super) hwnd: isize,
    pub(super) stream: StreamId,
    pub(super) mode: u8,
    pub(super) byte_capacity: u64,
    pub(super) extent: Option<SurfaceExtent>,
    pub(super) rx: watch::Receiver<Option<RenderSnapshot>>,
    pub(super) presented: watch::Receiver<Option<PresentationReport>>,
    pub(super) result: FrameSlot,
    pub(super) external_mailbox: Arc<Mutex<external::Mailbox>>,
    pub(super) failed: Arc<AtomicBool>,
    pub(super) renderer_exited: Arc<AtomicBool>,
    #[cfg(test)]
    pub(super) expected: Option<std::path::PathBuf>,
    #[cfg(test)]
    pub(super) endpoint: Option<String>,
}
pub(super) unsafe extern "system" fn run_callback(
    instance: PTP_CALLBACK_INSTANCE,
    raw: *mut c_void,
) {
    // SAFETY: one successful submission owns this unique allocation and module ref.
    let context = unsafe { Box::from_raw(raw.cast::<Context>()) };
    // SAFETY: callback instance is live and owns the module reference.
    unsafe {
        FreeLibraryWhenCallbackReturns(instance, context.module as HMODULE);
        // This connection drives its own Tokio runtime for seconds. Let the
        // host's default threadpool compensate instead of treating it as a
        // short callback that would delay other work.
        CallbackMayRunLong(instance);
    }
    let hwnd = context.hwnd;
    let failed = context.failed.clone();
    let renderer_exited = context.renderer_exited.clone();
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            failed.store(true, Ordering::Release);
            // SAFETY: value-only notification to the owning window.
            unsafe {
                PostMessageW(hwnd as *mut _, WM_APP + 2, 0, 0);
            }
            return;
        };
        let mode = context.mode;
        let mut peer = None;
        #[cfg(test)]
        let fixture = context.endpoint.is_some();
        #[cfg(test)]
        let result = runtime.block_on(run(*context, &mut peer));
        #[cfg(not(test))]
        let result = runtime.block_on(async {
            let task = run(*context, &mut peer);
            tokio::pin!(task);
            let mut flush = tokio::time::interval(Duration::from_millis(500));
            flush.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    result = &mut task => break result,
                    _ = flush.tick(), if !cfg!(test) => crate::logging::flush_client_events(),
                }
            }
        });
        if let Err(error) = result
            && error != "idle"
            && error != "closed"
        {
            // The authenticated peer may have been deliberately stopped by
            // the supervisor. Do not poison surface capability for a process
            // lifetime change. A real in-process renderer failure remains
            // eligible for the existing fallback policy.
            if peer.as_ref().is_some_and(renderer_has_exited) {
                renderer_exited.store(true, Ordering::Release);
            }
            failed.store(true, Ordering::Release);
            // SAFETY: notification is value-only; obsolete HWNDs cannot access this connection.
            unsafe {
                PostMessageW(hwnd as *mut _, WM_APP + 2, 0, 0);
            }
            #[cfg(test)]
            if fixture {
                eprintln!("fixture render client: {error}");
                return;
            }
            client_trace(mode, &error);
        }
        if !cfg!(test) {
            crate::logging::flush_client_events();
        }
    }));
}

pub(super) async fn flush_report<W: AsyncWrite + Unpin>(
    reports: &mut watch::Receiver<Option<PresentationReport>>,
    last: &mut Option<PresentationReport>,
    writer: &mut Writer<W>,
) -> Result<(), String> {
    // borrow_and_update retains the last value even after the UI drops its
    // sender; has_changed would report Closed and lose a final visible frame.
    let report = *reports.borrow_and_update();
    if let Some(report) = report
        && Some(report) != *last
    {
        writer
            .send(&Envelope::new(report.payload()), CONNECT_TIMEOUT)
            .await
            .map_err(|e| format!("{e:?}"))?;
        *last = Some(report);
    }
    Ok(())
}
async fn run(mut context: Context, peer_slot: &mut Option<OwnedHandle>) -> Result<(), String> {
    #[cfg(test)]
    let expected = context
        .expected
        .clone()
        .map_or_else(expected_renderer, Ok)
        .map_err(|e| e.to_string())?;
    #[cfg(not(test))]
    let expected = expected_renderer().map_err(|e| e.to_string())?;
    #[cfg(test)]
    let name = context
        .endpoint
        .clone()
        .map_or_else(identity::endpoint_name, Ok)
        .map_err(|e| e.to_string())?;
    #[cfg(not(test))]
    let name = identity::endpoint_name().map_err(|e| e.to_string())?;
    let pipe = open_renderer_pipe(&name, &context.rx).await?;
    let (peer, can_pull) = authenticate(&pipe, &expected).map_err(|e| e.to_string())?;
    let peer = peer_slot.insert(peer);
    let (read, write) = split(pipe);
    let (mut reader, mut writer) = (Reader::new(read), Writer::new(write));
    let gpu = match context.mode {
        3 => GpuApi::Dx12,
        4 => GpuApi::Vulkan,
        _ => GpuApi::Auto,
    };
    if context.byte_capacity == 0 && context.extent.is_none() {
        return external::run(context, reader, writer, gpu).await;
    }
    let direct = context.extent.is_some();
    let connect = Connect {
        extent: context.extent,
        stream: Some(context.stream),
        transport: if direct {
            TransportKind::PersistentSurface
        } else {
            TransportKind::SharedBgra
        } as i32,
        gpu: gpu as i32,
        byte_capacity: if direct { 0 } else { context.byte_capacity },
        d2d_cpu_first: context.mode == 9,
        allow_pull_handles: can_pull,
        renderer: if matches!(context.mode, 1 | 9) {
            weasel_ipc::render::wire::RendererKind::Direct2d
        } else {
            weasel_ipc::render::wire::RendererKind::Vello
        } as i32,
    };
    writer
        .send(&Envelope::new(Payload::Connect(connect)), CONNECT_TIMEOUT)
        .await
        .map_err(|e| format!("{e:?}"))?;
    let Some(Payload::Offer(offer)) = reader
        .receive(CONNECT_TIMEOUT)
        .await
        .map_err(|e| format!("{e:?}"))?
        .payload
    else {
        return Err("missing authenticated offer".into());
    };
    if !offer.valid()
        || offer.stream != Some(context.stream)
        || offer.kind != connect.transport
        || offer.extent != connect.extent
    {
        return Err("unexpected authenticated offer".into());
    }
    let pull = offer.uses_source_handles();
    if pull && !can_pull {
        return Err("unexpected source handle offer".into());
    }
    let mut handles = Vec::new();
    for slot in &offer.slots {
        let handle = if pull {
            let source = usize::try_from(slot.source_handle).map_err(|_| "source handle width")?;
            if source == 0 || source > isize::MAX as usize {
                return Err("invalid source handle".into());
            }
            let mut local = null_mut();
            let access = if direct {
                COMPOSITIONOBJECT_READ as u32
            } else {
                FILE_MAP_READ
            };
            // SAFETY: retain the authenticated process handle for this transfer;
            // the sender owns a live read-only export pending acknowledgement.
            // Duplicate only read access into this process, never close its handle.
            if unsafe {
                DuplicateHandle(
                    peer.as_raw_handle(),
                    source as _,
                    GetCurrentProcess(),
                    &mut local,
                    access,
                    0,
                    0,
                )
            } == 0
            {
                return Err(format!(
                    "pull render handle: {}",
                    io::Error::last_os_error()
                ));
            }
            // SAFETY: a successful duplication created a new owned local handle.
            unsafe { OwnedHandle::from_raw_handle(local) }
        } else {
            let value = usize::try_from(slot.recipient_handle).map_err(|_| "handle width")?;
            // SAFETY: authenticated renderer pushed an owned read-only handle;
            // wire validation guarantees nonzero distinct values.
            unsafe { OwnedHandle::from_raw_handle(value as *mut c_void) }
        };
        handles.push(Arc::new(handle));
    }
    if pull {
        writer
            .send(
                &Envelope::new(Payload::HandlesAcquired(context.stream)),
                CONNECT_TIMEOUT,
            )
            .await
            .map_err(|e| format!("{e:?}"))?;
        let confirmed = reader
            .receive(CONNECT_TIMEOUT)
            .await
            .map_err(|e| format!("{e:?}"))?;
        if confirmed.payload != Some(Payload::HandlesConfirmed(context.stream)) {
            return Err("source handle offer not confirmed".into());
        }
    }
    let mut closed = context.rx.clone();
    let mut last_report = None;
    loop {
        let snapshot = loop {
            flush_report(&mut context.presented, &mut last_report, &mut writer).await?;
            match context.rx.has_changed() {
                Ok(true) => {
                    if let Some(snapshot) = context.rx.borrow_and_update().clone() {
                        break snapshot;
                    }
                }
                Ok(false) => {}
                Err(_) => return Ok(()),
            }
            tokio::select! {
                changed = context.rx.changed() => {
                    if changed.is_err() {
                        flush_report(&mut context.presented, &mut last_report, &mut writer).await?;
                        return Ok(());
                    }
                    if let Some(snapshot) = context.rx.borrow_and_update().clone() { break snapshot; }
                }
                changed = context.presented.changed() => {
                    flush_report(&mut context.presented, &mut last_report, &mut writer).await?;
                    if changed.is_err() { return Ok(()); }
                }
                _ = tokio::time::sleep(IDLE_TIMEOUT) => {
                    if !direct { return Err("idle".into()); }
                    writer.send(&Envelope::new(Payload::SurfaceHeartbeat(context.stream)), CONNECT_TIMEOUT)
                        .await.map_err(|e|format!("{e:?}"))?;
                },
            }
        };
        writer
            .send(
                &Envelope::new(Payload::Snapshot(Box::new(snapshot.clone()))),
                CONNECT_TIMEOUT,
            )
            .await
            .map_err(|e| format!("{e:?}"))?;
        let received = tokio::select! {
            result = reader.receive(Duration::from_secs(15)) => result.map_err(|e| format!("{e:?}"))?,
            _ = closed.wait_for(|_| false) => {
                flush_report(&mut context.presented, &mut last_report, &mut writer).await?;
                return Ok(());
            },
        };
        let Some(Payload::Ready(ready)) = received.payload else {
            return Err("expected rendered frame".into());
        };
        if !offer.supports_frame(&ready)
            || ready.lease.and_then(|l| l.id) != snapshot.id
            || ready.stride != if direct { 0 } else { ready.width * 4 }
            || ready.actual_renderer != connect.renderer
            || (gpu != GpuApi::Auto && ready.actual_gpu != gpu as i32)
        {
            return Err("invalid frame".into());
        }
        let lease = ready.lease.ok_or("missing lease")?;
        let data = if direct {
            ImageData::Surface(handles[0].clone())
        } else {
            let bytes = ready.stride as usize * ready.height as usize;
            // SAFETY: mapping handle is received from authenticated peer and extent
            // is bounded by slot capacity. Copy before releasing; no borrowed pixels
            // enter the UI, no compositor ever reads or attaches this mapping.
            let view = unsafe {
                MapViewOfFile(
                    handles[lease.slot as usize].as_raw_handle(),
                    FILE_MAP_READ,
                    0,
                    0,
                    bytes,
                )
            };
            if view.Value.is_null() {
                return Err(io::Error::last_os_error().to_string());
            }
            // SAFETY: successful mapping covers bytes; read is exclusive until release.
            let pixels =
                unsafe { std::slice::from_raw_parts(view.Value.cast::<u8>(), bytes).to_vec() };
            // SAFETY: this exact view is owned and no references remain.
            unsafe {
                UnmapViewOfFile(view);
            }
            writer
                .send(
                    &Envelope::new(Payload::Release(FrameRelease {
                        lease: Some(lease),
                        kind: ReleaseKind::Discarded as i32,
                    })),
                    CONNECT_TIMEOUT,
                )
                .await
                .map_err(|e| format!("{e:?}"))?;
            ImageData::Bgra(pixels)
        };
        // Superseded frames never enter the owner thread's presentation cache.
        if context.rx.borrow().as_ref().and_then(|s| s.id) == snapshot.id {
            if let Ok(mut slot) = context.result.lock() {
                *slot = Some(Image { ready, data });
            }
            // SAFETY: no pointer, ownership or callback crosses this asynchronous
            // notification. A destroyed/reused HWND cannot access our state.
            unsafe {
                PostMessageW(context.hwnd as *mut _, WM_APP + 2, 0, 0);
            }
        }
    }
}
