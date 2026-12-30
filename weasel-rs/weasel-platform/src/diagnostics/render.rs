//! Read-only diagnostics for the last candidate frame presented by the server.
//! Bounded role snapshots are separate from logs and input IPC. The writer
//! coalesces state transitions off the input thread; a named presence guard
//! proves the recorded process is still alive.
use crate::process::NamedMutex;
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

const RECORD_LIMIT: u64 = 8192;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderStatusKind {
    Pending,
    Direct2d,
    Direct2dFallback,
    Direct2dIndependent,
    Direct2dIndependentComposition,
    VelloDx12Composition,
    VelloDx12Readback,
    VelloVulkanReadback,
    VelloVulkanComposition,
    Failed,
}

impl RenderStatusKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Direct2d => "d2d",
            Self::Direct2dFallback => "d2d-fallback",
            Self::Direct2dIndependentComposition => "d2d-independent-composition",
            Self::Direct2dIndependent => "d2d-independent",
            Self::VelloDx12Composition => "vello-dx12-composition",
            Self::VelloDx12Readback => "vello-dx12-readback",
            Self::VelloVulkanReadback => "vello-vulkan-readback",
            Self::VelloVulkanComposition => "vello-vulkan-composition",
            Self::Failed => "failed",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        [
            Self::Pending,
            Self::Direct2d,
            Self::Direct2dFallback,
            Self::Direct2dIndependent,
            Self::Direct2dIndependentComposition,
            Self::VelloDx12Composition,
            Self::VelloDx12Readback,
            Self::VelloVulkanReadback,
            Self::VelloVulkanComposition,
            Self::Failed,
        ]
        .into_iter()
        .find(|kind| kind.as_str() == value)
    }
}

/// Actual drawing device, independent of the presentation transport.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawingDevice {
    Warp,
    Hardware,
    Software,
}
impl DrawingDevice {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Warp => "warp",
            Self::Hardware => "hardware",
            Self::Software => "software",
        }
    }
    fn parse(value: &str) -> Option<Self> {
        match value {
            "warp" => Some(Self::Warp),
            "hardware" => Some(Self::Hardware),
            "software" => Some(Self::Software),
            _ => None,
        }
    }
    #[cfg(feature = "vello-base")]
    pub(crate) fn from_vello(kind: weasel_render::vello_backend::wgpu::DeviceType) -> Option<Self> {
        use weasel_render::vello_backend::wgpu::DeviceType;
        match kind {
            DeviceType::Cpu => Some(Self::Software),
            DeviceType::IntegratedGpu | DeviceType::DiscreteGpu => Some(Self::Hardware),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenderStatus {
    pub kind: RenderStatusKind,
    pub drawing_device: Option<DrawingDevice>,
    pub detail: String,
    /// Queried from the live independent renderer, not a configured preference.
    pub process_priority: Option<String>,
}

fn journal(directory: &Path, session: u32) -> PathBuf {
    directory.join(format!("renderer-{session}.log"))
}

fn state_path(directory: &Path, session: u32, independent: bool) -> PathBuf {
    let role = if independent { "renderer" } else { "server" };
    directory
        .join("rabbit-logs")
        .join(format!("{role}-{session}.state"))
}

fn marker_name(session: u32, token: &str) -> Vec<u16> {
    format!(r"Local\Weasel.RenderStatus.{session}.{token}")
        .encode_utf16()
        .collect()
}

fn decode(line: &str) -> Option<(&str, bool, RenderStatus)> {
    let mut fields = line.splitn(5, '\t');
    let independent = match fields.next()? {
        "v1" => false,
        "v2-renderer" => true,
        _ => return None,
    };
    let token = fields.next()?;
    if token.is_empty()
        || token.len() > 80
        || !token.bytes().all(|b| b.is_ascii_digit() || b == b'-')
    {
        return None;
    }
    fields.next()?.parse::<u64>().ok()?;
    let kind = RenderStatusKind::parse(fields.next()?)?;
    let raw_detail = fields.next()?;
    // An optional prefix in the original detail field keeps v1/v2 records
    // readable by both old and new clients; no IPC or journal version changes.
    let (drawing_device, detail) = raw_detail
        .strip_prefix("drawing_device=")
        .and_then(|rest| rest.split_once("; "))
        .and_then(|(device, detail)| {
            DrawingDevice::parse(device).map(|device| (Some(device), detail))
        })
        .unwrap_or((None, raw_detail));
    Some((
        token,
        independent,
        RenderStatus {
            kind,
            drawing_device,
            detail: detail.to_owned(),
            process_priority: None,
        },
    ))
}

/// Read both role snapshots; a live renderer's priority is independent of
/// which role most recently published a frame. Keep a read-only fallback for
/// older builds that have no snapshots yet.
pub fn read(directory: &Path, session: u32) -> io::Result<Option<RenderStatus>> {
    let server = read_snapshot(directory, session, false)?;
    let renderer = read_snapshot(directory, session, true)?;
    let latest = [&server, &renderer]
        .into_iter()
        .filter_map(Option::as_ref)
        .max_by_key(|record| record.time);
    let Some(latest) = latest else {
        return read_legacy(directory, session);
    };
    if !NamedMutex::exists(&marker_name(session, &latest.token))? {
        return Ok(None);
    }
    let mut status = latest.status.clone();
    if let Some(renderer) = renderer {
        let marker = marker_name(session, &renderer.token);
        if NamedMutex::exists(&marker)? {
            let pid = renderer
                .token
                .split_once('-')
                .and_then(|(pid, _)| pid.parse().ok());
            let priority = pid.and_then(crate::process::priority_class_name);
            if NamedMutex::exists(&marker)? {
                status.process_priority = priority.map(str::to_owned);
            }
        }
    }
    Ok(Some(status))
}

struct Snapshot {
    token: String,
    time: u64,
    status: RenderStatus,
}

fn read_snapshot(
    directory: &Path,
    session: u32,
    independent: bool,
) -> io::Result<Option<Snapshot>> {
    let file = match File::open(state_path(directory, session, independent)) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut data = Vec::new();
    file.take(RECORD_LIMIT + 1).read_to_end(&mut data)?;
    if data.len() as u64 > RECORD_LIMIT {
        return Ok(None);
    }
    let Some(line) = std::str::from_utf8(&data)
        .ok()
        .and_then(|s| s.strip_suffix('\n'))
    else {
        return Ok(None);
    };
    if line.contains('\n') {
        return Ok(None);
    }
    let Some((token, role, status)) = decode(line) else {
        return Ok(None);
    };
    if role != independent {
        return Ok(None);
    }
    let Some(time) = line.split('\t').nth(2).and_then(|value| value.parse().ok()) else {
        return Ok(None);
    };
    Ok(Some(Snapshot {
        token: token.to_owned(),
        time,
        status,
    }))
}

fn read_legacy(directory: &Path, session: u32) -> io::Result<Option<RenderStatus>> {
    let mut file = match File::open(journal(directory, session)) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let end = file.metadata()?.len();
    let offset = end.saturating_sub(RECORD_LIMIT);
    file.seek(SeekFrom::Start(offset))?;
    let mut bytes = Vec::new();
    file.take(end - offset).read_to_end(&mut bytes)?;
    // Ignore a partially written record and any partial line at the beginning.
    let Some(last_end) = bytes.iter().rposition(|&byte| byte == b'\n') else {
        return Ok(None);
    };
    let previous = bytes[..last_end].iter().rposition(|&byte| byte == b'\n');
    if offset != 0 && previous.is_none() {
        return Ok(None);
    }
    let line = &bytes[previous.map_or(0, |i| i + 1)..last_end];
    let Ok(line) = std::str::from_utf8(line) else {
        return Ok(None);
    };
    let Some((token, _, mut status)) = decode(line) else {
        return Ok(None);
    };
    if !NamedMutex::exists(&marker_name(session, token))? {
        return Ok(None);
    }
    // A server may publish a more recent frame while the renderer is still
    // alive. Find its latest role-tagged record independently of frame state.
    for line in bytes[..last_end].rsplit(|&byte| byte == b'\n') {
        let Some((token, true, _)) = std::str::from_utf8(line).ok().and_then(decode) else {
            continue;
        };
        let marker = marker_name(session, token);
        if !NamedMutex::exists(&marker)? {
            continue;
        }
        let pid = token.split_once('-').and_then(|(pid, _)| pid.parse().ok());
        let priority = pid.and_then(crate::process::priority_class_name);
        if NamedMutex::exists(&marker)? {
            status.process_priority = priority.map(str::to_owned);
            break;
        }
    }
    Ok(Some(status))
}

#[cfg(any(feature = "vello-base", test))]
mod producer;

#[cfg(feature = "vello-base")]
pub use producer::start;
#[cfg(feature = "independent-renderer")]
pub use producer::start_renderer;
#[cfg(feature = "vello-base")]
pub(crate) use producer::{direct2d, failed, presented, request, vello_failed};
#[cfg(feature = "independent-renderer")]
pub(crate) use producer::{produced, remote_requested};

#[cfg(test)]
mod tests;
