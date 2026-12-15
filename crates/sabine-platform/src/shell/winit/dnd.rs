use ::winit::data_transfer::{
    DataTransferId, DataTransferSend, DataTransferSendBuilder, SendData, TypeHint, TypedData,
};

use crate::shell::{DragData, DragId, DragKind, OutgoingDrag};

pub(super) fn drag_id(id: DataTransferId) -> DragId {
    DragId(id.into_raw())
}

pub(super) fn transfer_id(id: DragId) -> DataTransferId {
    DataTransferId::from_raw(id.0)
}

pub(super) fn hint(kind: DragKind) -> TypeHint {
    match kind {
        DragKind::Uris => TypeHint::UriList,
        DragKind::Text => TypeHint::Plaintext,
        DragKind::Html => TypeHint::Html,
    }
}

pub(super) fn drag_data(value: &dyn TypedData) -> Option<DragData> {
    Some(match value.type_().hint()? {
        TypeHint::UriList => DragData::Uris(value.try_as_uris().unwrap_or_default()),
        TypeHint::Plaintext => DragData::Text(value.try_as_string().unwrap_or_default()),
        TypeHint::Html => DragData::Html(
            value
                .try_as_bytes()
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                .unwrap_or_default(),
        ),
        _ => return None,
    })
}

pub(super) fn transfer(drag: OutgoingDrag) -> Box<dyn DataTransferSend> {
    let mut transfer = DataTransferSendBuilder::new(());
    #[cfg(target_os = "linux")]
    for (mime, make) in drag.mime_types {
        transfer.add_type(
            ::winit::platform::wayland::MimeType::new(&mime),
            move |_, _| make().map(SendData::Bytes),
        );
    }
    if !drag.uris.is_empty() {
        let uris = drag.uris;
        transfer.add_type(TypeHint::UriList, move |_, _| {
            Some(SendData::Uris(uris.clone()))
        });
    }
    if let Some(text) = drag.text {
        transfer.add_type(TypeHint::Plaintext, move |_, _| Some(text.clone()));
    }
    if let Some(html) = drag.html {
        transfer.add_type(TypeHint::Html, move |_, _| Some(html.clone()));
    }
    transfer.build()
}
