use super::Result;
use pipewire::{
    spa::{
        buffer::meta::MetaHeader,
        param::{
            ParamType,
            format::{FormatProperties as Key, MediaSubtype, MediaType},
            video::{VideoFlags, VideoFormat as Format, VideoInfoRaw},
        },
        pod::{self, Object, Pod, Property, PropertyFlags, Value, serialize::PodSerializer},
        sys,
        utils::{Id, SpaTypes},
    },
    stream::Stream,
};
use std::io::Cursor;

fn encode(object: Object) -> Result<Vec<u8>> {
    Ok(
        PodSerializer::serialize(Cursor::new(Vec::new()), &Value::Object(object))
            .map_err(|_| "invalid SPA parameters")?
            .0
            .into_inner(),
    )
}

pub(super) fn pod(bytes: &[u8]) -> Result<&Pod> {
    Pod::from_bytes(bytes).ok_or("invalid SPA pod".into())
}

pub(super) fn format(dma: bool) -> Result<Vec<u8>> {
    let mut format = pod::object!(
        SpaTypes::ObjectParamFormat,
        ParamType::EnumFormat,
        pod::property!(Key::MediaType, Id, MediaType::Video),
        pod::property!(Key::MediaSubtype, Id, MediaSubtype::Raw),
        pod::property!(
            Key::VideoFormat,
            Choice,
            Enum,
            Id,
            Format::BGRx,
            Format::BGRx,
            Format::BGRA
        ),
    );
    if dma {
        // Only DRM_FORMAT_MOD_LINEAR is safe for CPU row copies.
        format.properties.push(Property {
            key: Key::VideoModifier.as_raw(),
            flags: PropertyFlags::MANDATORY,
            value: Value::Long(0),
        });
    }
    encode(format)
}

pub(super) fn configure(stream: &Stream, pod_in: &Pod, allow_dma: bool) -> Result<VideoInfoRaw> {
    let mut info = VideoInfoRaw::default();
    info.parse(pod_in)?;
    if !matches!(info.format(), Format::BGRx | Format::BGRA) {
        return Err("unsupported pixel format".into());
    }
    let types = if info.flags().contains(VideoFlags::MODIFIER) {
        if !allow_dma || info.modifier() != 0 {
            return Err("unsupported modifier".into());
        }
        1 << sys::SPA_DATA_DmaBuf
    } else {
        (1 << sys::SPA_DATA_MemFd) | (1 << sys::SPA_DATA_MemPtr)
    };
    let buffers = encode(pod::object!(
        SpaTypes::ObjectParamBuffers,
        ParamType::Buffers,
        Property::new(sys::SPA_PARAM_BUFFERS_dataType, Value::Int(types)),
    ))?;
    let header = encode(pod::object!(
        SpaTypes::ObjectParamMeta,
        ParamType::Meta,
        Property::new(
            sys::SPA_PARAM_META_type,
            Value::Id(Id(sys::SPA_META_Header))
        ),
        Property::new(
            sys::SPA_PARAM_META_size,
            Value::Int(size_of::<MetaHeader>() as i32)
        ),
    ))?;
    stream.update_params(&mut [pod(&buffers)?, pod(&header)?])?;
    Ok(info)
}
